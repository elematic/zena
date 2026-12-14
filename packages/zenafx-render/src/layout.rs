//! `zenafx:host/layout`: flexbox, solved by [`taffy`], with text measured
//! from inside the solve.
//!
//! Flexbox needs the intrinsic size of a text run, and that size depends on
//! the width the run is given — the same string is one line at 600px and
//! three at 200px. So measurement cannot be an input computed beforehand:
//! `solve` hands taffy a closure that calls the text engine at whatever width
//! it discovers mid-solve. "Layout with measurement inside the solve" in
//! `docs/design/zenafx-ui.md`.

use std::collections::HashMap;

use taffy::{
    AlignItems, AlignSelf, AvailableSpace, Dimension, Display, FlexDirection,
    FlexWrap as TaffyFlexWrap, JustifyContent, LengthPercentage, LengthPercentageAuto, NodeId,
    Position as TaffyPosition, Style, TaffyTree, compute_leaf_layout,
};

use super::text::TextEngine;
use super::types::{
    Align, Available, Axis, Content, Flex, FlexWrap, Justify, Length, Measured, MeasureRequest,
    Node, Overflow, OwnBox, Position, Rect, Size,
};

/// Solve one tree. The result is parallel to `nodes`, and each rect is in the
/// root's coordinate space.
///
/// `nodes` is in pre-order: index 0 is the root, and a node's children are
/// the `child_count` entries starting at `first_child`. Nodes carrying a run
/// id are leaves whose size comes from `text`.
pub fn solve(nodes: &[Node], available: Size, text: &mut TextEngine) -> Vec<Rect> {
    solve_with(nodes, available, |content, query| match content {
        Content::Text(run) => measure_text(text, *run, query),
        // Nothing else is measurable without a component registry; a
        // caller that embeds children uses `solve_with` and supplies one.
        _ => Measured {
            width: 0.0,
            height: 0.0,
            baseline: 0.0,
        },
    })
}

/// Measure a text run against one query.
///
/// A width the parent fixed wins. Otherwise the answer depends on which
/// question was asked: the two intrinsic widths are different numbers, and
/// answering `MinContent` with the unconstrained width would tell the solve
/// the text cannot wrap.
pub fn measure_text(text: &mut TextEngine, run: u32, query: MeasureRequest) -> Measured {
    let width = match (query.known_width, query.available_width) {
        (Some(w), _) => Some(w),
        (None, Available::Definite(w)) => Some(w),
        (None, Available::MaxContent) => None,
        (None, Available::MinContent) => text.content_widths(run).map(|(min, _)| min),
    };
    let mut measured = text.measure_run(run, width);
    // Ceil the width handed to Taffy so integer pixel rounding and flex
    // distribution cannot round a text leaf narrower than Parley's fractional
    // line advance and spuriously wrap single-line text during horizontal
    // window resizes.
    measured.width = measured.width.ceil();
    measured
}

/// Where a solve put one node, and how far its content runs past it.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Placed {
    /// The node's box, in the root's coordinate space, with nothing scrolled.
    pub rect: Rect,
    /// How far the content can be scrolled on each axis before its far edge
    /// reaches the box's: zero when the content fits.
    pub reach: Size,
}

/// [`solve`] with measurement supplied by the caller.
///
/// `measure` is given a leaf's content and one [`MeasureRequest`], and is
/// called several times per leaf — see `taffy_queries_a_text_leaf_repeatedly`
/// below for what a real tree produces. Everything that is not a plain box
/// goes through it, so this is where a child component is asked for its size
/// and where a slot resolves to whatever fills it.
pub fn solve_with(
    nodes: &[Node],
    available: Size,
    measure: impl FnMut(&Content, MeasureRequest) -> Measured,
) -> Vec<Rect> {
    place_with(nodes, available, measure)
        .into_iter()
        .map(|placed| placed.rect)
        .collect()
}

/// [`solve_with`], also saying how far each node's content overflows it,
/// which is what a caller that scrolls needs to know.
pub fn place_with(
    nodes: &[Node],
    available: Size,
    mut measure: impl FnMut(&Content, MeasureRequest) -> Measured,
) -> Vec<Placed> {
    if nodes.is_empty() {
        return Vec::new();
    }

    let mut tree: TaffyTree<Content> = TaffyTree::with_capacity(nodes.len());
    let mut ids: Vec<Option<NodeId>> = vec![None; nodes.len()];

    // A child always follows its parent in pre-order, so building from the
    // end means every child exists by the time its parent is created.
    for i in (0..nodes.len()).rev() {
        let node = &nodes[i];
        let flex = match &node.content {
            Content::Box(flex) => Some(flex),
            Content::Text(_) | Content::Intrinsic(_) => None,
        };
        let style = taffy_style(&node.own_box, flex);
        let children: Vec<NodeId> = (node.first_child as usize
            ..node.first_child as usize + node.child_count as usize)
            .filter_map(|c| ids.get(c).copied().flatten())
            .collect();
        let id = if children.is_empty() {
            tree.new_leaf_with_context(style, node.content.clone())
                .expect("taffy rejected a leaf")
        } else {
            tree.new_with_children(style, &children)
                .expect("taffy rejected a container")
        };
        ids[i] = Some(id);
    }

    let root = ids[0].expect("the root is always created");
    tree.compute_layout_with_measure(
        root,
        taffy::Size {
            width: AvailableSpace::Definite(available.width),
            height: AvailableSpace::Definite(available.height),
        },
        |inputs, _node_id, context, style| {
            // `context` is None for a container; only leaves are measured.
            let content = context.map(|c| c.clone());
            compute_leaf_layout(inputs, style, |_, _| 0.0, |known, space| {
                match &content {
                    Some(content @ Content::Text(_)) => {
                        let m = measure(
                            content,
                            MeasureRequest {
                                known_width: known.width,
                                known_height: known.height,
                                available_width: available_of(space.width),
                                available_height: available_of(space.height),
                            },
                        );
                        taffy::Size {
                            width: known.width.unwrap_or(m.width),
                            height: known.height.unwrap_or(m.height),
                        }
                    }
                    Some(Content::Intrinsic(sz)) => taffy::Size {
                        width: known.width.unwrap_or(sz.width),
                        height: known.height.unwrap_or(sz.height),
                    },
                    _ => taffy::Size::ZERO,
                }
            })
        },
    )
    .expect("taffy failed to compute a layout");

    // taffy reports each node's location relative to its parent's border box;
    // the scene wants window coordinates.
    let nowhere = Placed {
        rect: Rect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        },
        reach: Size {
            width: 0.0,
            height: 0.0,
        },
    };
    let mut out = vec![nowhere; nodes.len()];
    absolutize(&tree, nodes, &ids, 0, 0.0, 0.0, &mut out);
    out
}

fn available_of(space: AvailableSpace) -> Available {
    match space {
        AvailableSpace::Definite(v) => Available::Definite(v),
        AvailableSpace::MinContent => Available::MinContent,
        AvailableSpace::MaxContent => Available::MaxContent,
    }
}

fn absolutize(
    tree: &TaffyTree<Content>,
    nodes: &[Node],
    ids: &[Option<NodeId>],
    index: usize,
    parent_x: f32,
    parent_y: f32,
    out: &mut [Placed],
) {
    let Some(id) = ids[index] else { return };
    let l = tree.layout(id).expect("taffy has no layout for a node it built");
    let x = parent_x + l.location.x;
    let y = parent_y + l.location.y;
    out[index] = Placed {
        rect: Rect {
            x,
            y,
            width: l.size.width,
            height: l.size.height,
        },
        reach: Size {
            width: l.scroll_width(),
            height: l.scroll_height(),
        },
    };
    let node = &nodes[index];
    for c in node.first_child as usize..node.first_child as usize + node.child_count as usize {
        if c < nodes.len() {
            absolutize(tree, nodes, ids, c, x, y, out);
        }
    }
}

/// Persistent `TaffyTree` retaining `NodeId`s across frames so mutations only
/// re-layout dirty nodes and affected ancestors instead of rebuilding the whole tree.
pub struct RetainedLayout {
    tree: TaffyTree<Content>,
    nodes: HashMap<u32, NodeId>,
    overlays: HashMap<u32, NodeId>,
    last_scale: f32,
}

// SAFETY: `RetainedLayout` exclusively owns its `TaffyTree<Content>` without
// thread-local state or `calc()` heap pointers; `taffy`'s `CompactLengthInner`
// only packs tagged scalar values as `*const ()`.
unsafe impl Send for RetainedLayout {}

impl Default for RetainedLayout {
    fn default() -> Self {
        Self {
            tree: TaffyTree::new(),
            nodes: HashMap::new(),
            overlays: HashMap::new(),
            last_scale: 0.0,
        }
    }
}

impl RetainedLayout {
    pub fn new() -> Self {
        Self::default()
    }

    /// Create or update the style and context for render node `id`.
    pub fn upsert(&mut self, id: u32, own_box: &OwnBox, content: Content) {
        let flex = match &content {
            Content::Box(flex) => Some(flex),
            Content::Text(_) | Content::Intrinsic(_) => None,
        };
        let style = taffy_style(own_box, flex);
        if let Some(&nid) = self.nodes.get(&id) {
            if self.tree.style(nid).ok() != Some(&style) {
                let _ = self.tree.set_style(nid, style);
            }
            if self.tree.get_node_context(nid) != Some(&content) {
                let _ = self.tree.set_node_context(nid, Some(content));
                let _ = self.tree.mark_dirty(nid);
            }
        } else {
            let nid = self
                .tree
                .new_leaf_with_context(style, content)
                .expect("taffy rejected a leaf");
            self.nodes.insert(id, nid);
        }
    }

    /// Explicitly mark `id` dirty in Taffy (e.g. when a `Text` run's content or spans changed).
    pub fn mark_dirty(&mut self, id: u32) {
        if let Some(&nid) = self.nodes.get(&id) {
            let _ = self.tree.mark_dirty(nid);
        }
    }

    /// Update the child list of container `parent` when it actually changed.
    pub fn set_children(&mut self, parent: u32, children: &[u32]) {
        let Some(&parent_nid) = self.nodes.get(&parent) else {
            return;
        };
        let next: Vec<NodeId> = children
            .iter()
            .filter_map(|c| self.nodes.get(c).copied())
            .collect();
        if self
            .tree
            .children(parent_nid)
            .is_ok_and(|existing| existing == next)
        {
            return;
        }
        let _ = self.tree.set_children(parent_nid, &next);
    }

    /// Remove `id` (and any overlay viewport wrapper) from the retained tree.
    pub fn remove(&mut self, id: u32) {
        if let Some(nid) = self.nodes.remove(&id) {
            let _ = self.tree.remove(nid);
        }
        if let Some(ov_nid) = self.overlays.remove(&id) {
            let _ = self.tree.remove(ov_nid);
        }
    }

    fn sync_scale(&mut self, scale: f32) {
        if (self.last_scale - scale).abs() > f32::EPSILON {
            self.last_scale = scale;
            for &nid in self.nodes.values() {
                if matches!(self.tree.get_node_context(nid), Some(Content::Text(_))) {
                    let _ = self.tree.mark_dirty(nid);
                }
            }
        }
    }

    /// Compute layout for the retained root subtree `root_id` and return `Placed`
    /// coordinates parallel to `order`.
    pub fn solve_root(
        &mut self,
        root_id: u32,
        order: &[u32],
        children_of: &[Vec<u32>],
        position_of: &HashMap<u32, u32>,
        available: Size,
        scale: f32,
        mut measure: impl FnMut(&Content, MeasureRequest) -> Measured,
    ) -> Vec<Placed> {
        let Some(&root_nid) = self.nodes.get(&root_id) else {
            return Vec::new();
        };
        self.sync_scale(scale);
        Self::compute(&mut self.tree, root_nid, available, &mut measure);
        self.collect_placed(order, children_of, position_of)
    }

    /// Compute layout for overlay root `ov_id` inside an `available`-sized viewport wrapper.
    pub fn solve_overlay(
        &mut self,
        ov_id: u32,
        order: &[u32],
        children_of: &[Vec<u32>],
        position_of: &HashMap<u32, u32>,
        available: Size,
        scale: f32,
        mut measure: impl FnMut(&Content, MeasureRequest) -> Measured,
    ) -> Vec<Placed> {
        let Some(&ov_nid) = self.nodes.get(&ov_id) else {
            return Vec::new();
        };
        self.sync_scale(scale);
        let wrapper_style = taffy_style(
            &OwnBox {
                width: Length::Px(available.width),
                height: Length::Px(available.height),
                ..OwnBox::default()
            },
            Some(&Flex::default()),
        );
        let wrapper_nid = if let Some(&wid) = self.overlays.get(&ov_id) {
            if self.tree.style(wid).ok() != Some(&wrapper_style) {
                let _ = self.tree.set_style(wid, wrapper_style);
            }
            if self
                .tree
                .children(wid)
                .is_ok_and(|c| c.as_slice() != [ov_nid])
            {
                let _ = self.tree.set_children(wid, &[ov_nid]);
            }
            wid
        } else {
            let wid = self
                .tree
                .new_with_children(wrapper_style, &[ov_nid])
                .expect("taffy rejected overlay wrapper");
            self.overlays.insert(ov_id, wid);
            wid
        };
        Self::compute(&mut self.tree, wrapper_nid, available, &mut measure);
        self.collect_placed(order, children_of, position_of)
    }

    fn compute(
        tree: &mut TaffyTree<Content>,
        root_nid: NodeId,
        available: Size,
        measure: &mut impl FnMut(&Content, MeasureRequest) -> Measured,
    ) {
        tree.compute_layout_with_measure(
            root_nid,
            taffy::Size {
                width: AvailableSpace::Definite(available.width),
                height: AvailableSpace::Definite(available.height),
            },
            |inputs, _node_id, context, style| {
                let content = context.cloned();
                compute_leaf_layout(inputs, style, |_, _| 0.0, |known, space| match &content {
                    Some(content @ Content::Text(_)) => {
                        let m = measure(
                            content,
                            MeasureRequest {
                                known_width: known.width,
                                known_height: known.height,
                                available_width: available_of(space.width),
                                available_height: available_of(space.height),
                            },
                        );
                        taffy::Size {
                            width: known.width.unwrap_or(m.width),
                            height: known.height.unwrap_or(m.height),
                        }
                    }
                    Some(Content::Intrinsic(sz)) => taffy::Size {
                        width: known.width.unwrap_or(sz.width),
                        height: known.height.unwrap_or(sz.height),
                    },
                    _ => taffy::Size::ZERO,
                })
            },
        )
        .expect("taffy failed to compute retained layout");
    }

    fn collect_placed(
        &self,
        order: &[u32],
        children_of: &[Vec<u32>],
        position_of: &HashMap<u32, u32>,
    ) -> Vec<Placed> {
        let nowhere = Placed {
            rect: Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            reach: Size {
                width: 0.0,
                height: 0.0,
            },
        };
        let mut out = vec![nowhere; order.len()];
        if !order.is_empty() {
            self.absolutize_order(order, children_of, position_of, 0, 0.0, 0.0, &mut out);
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn absolutize_order(
        &self,
        order: &[u32],
        children_of: &[Vec<u32>],
        position_of: &HashMap<u32, u32>,
        idx: usize,
        parent_x: f32,
        parent_y: f32,
        out: &mut [Placed],
    ) {
        let id = order[idx];
        let Some(&nid) = self.nodes.get(&id) else {
            return;
        };
        let Ok(l) = self.tree.layout(nid) else {
            return;
        };
        let x = parent_x + l.location.x;
        let y = parent_y + l.location.y;
        out[idx] = Placed {
            rect: Rect {
                x,
                y,
                width: l.size.width,
                height: l.size.height,
            },
            reach: Size {
                width: l.scroll_width(),
                height: l.scroll_height(),
            },
        };
        for child in &children_of[idx] {
            if let Some(&c_idx) = position_of.get(child) {
                self.absolutize_order(order, children_of, position_of, c_idx as usize, x, y, out);
            }
        }
    }
}

/// A node's own box as a taffy style, with how it arranges its children
/// when it has any. A text leaf has no `flex`, and nothing for one to
/// arrange.
fn taffy_style(own_box: &OwnBox, flex: Option<&Flex>) -> Style {
    let style = Style {
        display: Display::Flex,
        position: match own_box.position {
            Position::Relative => TaffyPosition::Relative,
            Position::Absolute => TaffyPosition::Absolute,
        },
        inset: taffy::Rect {
            top: length_auto(own_box.inset.top),
            right: length_auto(own_box.inset.right),
            bottom: length_auto(own_box.inset.bottom),
            left: length_auto(own_box.inset.left),
        },
        padding: taffy::Rect {
            top: LengthPercentage::length(own_box.padding.top),
            right: LengthPercentage::length(own_box.padding.right),
            bottom: LengthPercentage::length(own_box.padding.bottom),
            left: LengthPercentage::length(own_box.padding.left),
        },
        margin: taffy::Rect {
            top: LengthPercentageAuto::length(own_box.margin.top),
            right: LengthPercentageAuto::length(own_box.margin.right),
            bottom: LengthPercentageAuto::length(own_box.margin.bottom),
            left: LengthPercentageAuto::length(own_box.margin.left),
        },
        size: taffy::Size {
            width: dimension(own_box.width),
            height: dimension(own_box.height),
        },
        min_size: taffy::Size {
            width: length_auto(own_box.min_width),
            height: length_auto(own_box.min_height),
        },
        max_size: taffy::Size {
            width: length_auto(own_box.max_width),
            height: length_auto(own_box.max_height),
        },
        aspect_ratio: own_box.aspect_ratio,
        flex_grow: own_box.grow,
        flex_shrink: own_box.shrink,
        align_self: own_box.align_self.map(align_self),
        overflow: taffy::Point {
            x: overflow(own_box.overflow_x),
            y: overflow(own_box.overflow_y),
        },
        ..Style::DEFAULT
    };
    let Some(flex) = flex else { return style };
    Style {
        flex_direction: match flex.axis {
            Axis::Row => FlexDirection::Row,
            Axis::Column => FlexDirection::Column,
        },
        flex_wrap: match flex.wrap {
            FlexWrap::NoWrap => TaffyFlexWrap::NoWrap,
            FlexWrap::Wrap => TaffyFlexWrap::Wrap,
            FlexWrap::WrapReverse => TaffyFlexWrap::WrapReverse,
        },
        justify_content: Some(match flex.justify_content {
            Justify::Start => JustifyContent::FLEX_START,
            Justify::Center => JustifyContent::CENTER,
            Justify::End => JustifyContent::FLEX_END,
            Justify::SpaceBetween => JustifyContent::SPACE_BETWEEN,
            Justify::SpaceAround => JustifyContent::SPACE_AROUND,
            Justify::SpaceEvenly => JustifyContent::SPACE_EVENLY,
        }),
        align_items: Some(match flex.align_items {
            Align::Start => AlignItems::FLEX_START,
            Align::Center => AlignItems::CENTER,
            Align::End => AlignItems::FLEX_END,
            Align::Stretch => AlignItems::STRETCH,
        }),
        gap: taffy::Size {
            width: LengthPercentage::length(flex.gap),
            height: LengthPercentage::length(flex.gap),
        },
        ..style
    }
}

fn align_self(align: Align) -> AlignSelf {
    match align {
        Align::Start => AlignSelf::FLEX_START,
        Align::Center => AlignSelf::CENTER,
        Align::End => AlignSelf::FLEX_END,
        Align::Stretch => AlignSelf::STRETCH,
    }
}

fn length_auto(length: Length) -> LengthPercentageAuto {
    match length {
        Length::Auto => LengthPercentageAuto::auto(),
        Length::Px(v) => LengthPercentageAuto::length(v),
        Length::Percent(v) => LengthPercentageAuto::percent(v / 100.0),
    }
}

/// The three values are CSS's and taffy's, with their meanings.
///
/// `Clip` keeps a flex item's automatic minimum size, so the box is not laid
/// out smaller than its content, and what sticks out of it does not add to
/// how far a box above it scrolls. `Hidden` may be laid out smaller than its
/// content. `Scroll` is `Hidden` with room kept for a scrollbar, and the
/// scrollbar's width is left at zero.
///
/// CSS and taffy also have `Visible`, which draws what does not fit outside
/// the box. ZenaFX leaves it out: see "Drawing outside a box" in
/// `docs/design/zenafx-ui.md`.
fn overflow(overflow: Overflow) -> taffy::Overflow {
    match overflow {
        Overflow::Clip => taffy::Overflow::Clip,
        Overflow::Hidden => taffy::Overflow::Hidden,
        Overflow::Scroll => taffy::Overflow::Scroll,
    }
}

fn dimension(length: Length) -> Dimension {
    match length {
        Length::Auto => Dimension::auto(),
        Length::Px(v) => Dimension::length(v),
        // `length.percent` is a CSS percentage, 0..100; taffy wants a
        // fraction.
        Length::Percent(v) => Dimension::percent(v / 100.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Edges, TextStyle};

    /// A column with its items at the start, as a node is when nothing
    /// says otherwise.
    fn boxed(own_box: OwnBox, first_child: u32, child_count: u32) -> Node {
        arranged(own_box, Flex::default(), first_child, child_count)
    }

    fn arranged(own_box: OwnBox, flex: Flex, first_child: u32, child_count: u32) -> Node {
        Node {
            own_box,
            content: Content::Box(flex),
            first_child,
            child_count,
        }
    }

    fn leaf(run: u32) -> Node {
        Node {
            own_box: OwnBox::default(),
            content: Content::Text(run),
            first_child: 0,
            child_count: 0,
        }
    }

    /// The milestone-1 shape: one text run centred in the window by a flex
    /// container that fills it.
    #[test]
    fn text_is_centred_in_a_filling_container() {
        let mut text = TextEngine::new();
        let run = text.register_run("Hello, world", &TextStyle::default());
        let nodes = vec![
            arranged(
                OwnBox {
                    width: Length::Percent(100.0),
                    height: Length::Percent(100.0),
                    ..OwnBox::default()
                },
                Flex {
                    justify_content: Justify::Center,
                    align_items: Align::Center,
                    ..Flex::default()
                },
                1,
                1,
            ),
            leaf(run),
        ];
        let available = Size {
            width: 800.0,
            height: 600.0,
        };
        let rects = solve(&nodes, available, &mut text);

        assert_eq!(rects.len(), 2);
        assert_eq!(rects[0].width, 800.0);
        assert_eq!(rects[0].height, 600.0);

        let label = rects[1];
        assert!(label.width > 0.0 && label.height > 0.0, "{label:?}");
        let cx = label.x + label.width / 2.0;
        let cy = label.y + label.height / 2.0;
        assert!((cx - 400.0).abs() < 1.0, "centre x was {cx}, {label:?}");
        assert!((cy - 300.0).abs() < 1.0, "centre y was {cy}, {label:?}");
    }

    /// The reason the measure closure is inside the solve: a container
    /// narrower than the text makes the text wrap, which makes it taller,
    /// which changes where centring puts it.
    #[test]
    fn a_narrow_container_wraps_the_text_and_the_solve_sees_it() {
        let mut text = TextEngine::new();
        let run = text.register_run(
            "The quick brown fox jumps over the lazy dog",
            &TextStyle::default(),
        );
        let nodes = vec![
            arranged(
                OwnBox {
                    width: Length::Percent(100.0),
                    height: Length::Percent(100.0),
                    ..OwnBox::default()
                },
                Flex {
                    align_items: Align::Stretch,
                    ..Flex::default()
                },
                1,
                1,
            ),
            leaf(run),
        ];

        let wide = solve(
            &nodes,
            Size {
                width: 2000.0,
                height: 600.0,
            },
            &mut text,
        );
        let narrow = solve(
            &nodes,
            Size {
                width: 120.0,
                height: 600.0,
            },
            &mut text,
        );
        assert!(
            narrow[1].height > wide[1].height,
            "wide {:?} narrow {:?}",
            wide[1],
            narrow[1]
        );
    }

    #[test]
    fn a_row_lays_children_out_left_to_right_with_a_gap() {
        let mut text = TextEngine::new();
        let nodes = vec![
            arranged(
                OwnBox {
                    width: Length::Px(300.0),
                    height: Length::Px(100.0),
                    ..OwnBox::default()
                },
                Flex {
                    axis: Axis::Row,
                    gap: 10.0,
                    ..Flex::default()
                },
                1,
                2,
            ),
            boxed(
                OwnBox {
                    width: Length::Px(40.0),
                    height: Length::Px(20.0),
                    ..OwnBox::default()
                },
                0,
                0,
            ),
            boxed(
                OwnBox {
                    width: Length::Px(60.0),
                    height: Length::Px(20.0),
                    ..OwnBox::default()
                },
                0,
                0,
            ),
        ];
        let rects = solve(
            &nodes,
            Size {
                width: 300.0,
                height: 100.0,
            },
            &mut text,
        );
        assert_eq!(rects[1].x, 0.0);
        assert_eq!(rects[1].width, 40.0);
        assert_eq!(rects[2].x, 50.0, "40 wide plus a 10 gap");
        assert_eq!(rects[2].width, 60.0);
    }

    #[test]
    fn padding_insets_the_children_and_rects_are_absolute() {
        let mut text = TextEngine::new();
        let nodes = vec![
            boxed(
                OwnBox {
                    padding: Edges::all(16.0),
                    width: Length::Px(200.0),
                    height: Length::Px(200.0),
                    ..OwnBox::default()
                },
                1,
                1,
            ),
            boxed(
                OwnBox {
                    padding: Edges::all(8.0),
                    width: Length::Px(100.0),
                    height: Length::Px(100.0),
                    ..OwnBox::default()
                },
                2,
                1,
            ),
            boxed(
                OwnBox {
                    width: Length::Px(10.0),
                    height: Length::Px(10.0),
                    ..OwnBox::default()
                },
                0,
                0,
            ),
        ];
        let rects = solve(
            &nodes,
            Size {
                width: 200.0,
                height: 200.0,
            },
            &mut text,
        );
        assert_eq!((rects[1].x, rects[1].y), (16.0, 16.0));
        // The grandchild's rect is in the root's space, not its parent's.
        assert_eq!((rects[2].x, rects[2].y), (24.0, 24.0));
    }

    /// What a solve actually asks a leaf, and in what order.
    ///
    /// Layout is not one pass down and one pass up: a leaf is queried
    /// repeatedly, and which queries it gets depends on the styles above it.
    /// Two trees are printed here rather than asserted line by line, because
    /// the exact sequence is taffy's business. What is asserted is the part
    /// the ZenaFX design rests on — that one leaf is asked more than once in
    /// a single solve.
    #[test]
    fn taffy_queries_a_text_leaf_repeatedly() {
        let long = "The quick brown fox jumps over the lazy dog";

        // A fixed-width parent: the child's width is imposed.
        let mut text = TextEngine::new();
        let run = text.register_run(long, &TextStyle::default());
        let fixed = vec![
            boxed(
                OwnBox {
                    width: Length::Px(160.0),
                    height: Length::Percent(100.0),
                    ..OwnBox::default()
                },
                1,
                1,
            ),
            leaf(run),
        ];
        let mut imposed = Vec::new();
        solve_with(
            &fixed,
            Size {
                width: 160.0,
                height: 600.0,
            },
            |c, q| {
                imposed.push(q);
                let Content::Text(r) = c else { unreachable!() };
                measure_text(&mut text, *r, q)
            },
        );

        // A shrink-to-fit parent: the child's width is its own to choose, so
        // the solve has to discover it.
        let mut text = TextEngine::new();
        let run = text.register_run(long, &TextStyle::default());
        let hugging = vec![
            arranged(
                OwnBox::default(),
                Flex {
                    axis: Axis::Row,
                    ..Flex::default()
                },
                1,
                1,
            ),
            leaf(run),
        ];
        let mut discovered = Vec::new();
        solve_with(
            &hugging,
            Size {
                width: 1000.0,
                height: 600.0,
            },
            |c, q| {
                discovered.push(q);
                let Content::Text(r) = c else { unreachable!() };
                measure_text(&mut text, *r, q)
            },
        );

        println!("imposed width:   {} queries", imposed.len());
        for q in &imposed {
            println!("  known {:?} available {:?}", q.known_width, q.available_width);
        }
        println!("shrink to fit:   {} queries", discovered.len());
        for q in &discovered {
            println!("  known {:?} available {:?}", q.known_width, q.available_width);
        }

        assert!(imposed.len() > 1, "{imposed:?}");
        assert!(discovered.len() > 1, "{discovered:?}");
    }

    /// A column 100 tall holding a box whose own content is 300 tall. A
    /// `clip` box is never laid out smaller than its content, so it stays
    /// 300 and sticks out of the column, which cuts it off. A `hidden` or a
    /// `scroll` box gives up the room: it is laid out at 100, with 200
    /// further for its content to scroll.
    #[test]
    fn a_hidden_or_scrolling_box_can_be_smaller_than_its_content() {
        let tree = |overflow_y| {
            vec![
                boxed(
                    OwnBox {
                        height: Length::Px(100.0),
                        ..OwnBox::default()
                    },
                    1,
                    1,
                ),
                boxed(
                    OwnBox {
                        overflow_y,
                        ..OwnBox::default()
                    },
                    2,
                    1,
                ),
                boxed(
                    OwnBox {
                        width: Length::Px(50.0),
                        height: Length::Px(300.0),
                        shrink: 0.0,
                        ..OwnBox::default()
                    },
                    0,
                    0,
                ),
            ]
        };
        let window = Size {
            width: 800.0,
            height: 600.0,
        };
        let place = |overflow_y| {
            place_with(&tree(overflow_y), window, |_, _| unreachable!("no text"))[1]
        };

        let kept = place(Overflow::Clip);
        assert_eq!((kept.rect.height, kept.reach.height), (300.0, 0.0));
        for gives in [Overflow::Hidden, Overflow::Scroll] {
            let given = place(gives);
            assert_eq!(
                (given.rect.height, given.reach.height),
                (100.0, 200.0),
                "{gives:?}"
            );
        }
    }

    /// A scrolling box 100 tall holds a box 50 tall, whose own content is
    /// 300 tall and sticks out of it. The inner box cuts that content off,
    /// so there is nothing more for the outer box to scroll to.
    #[test]
    fn what_a_box_cuts_off_does_not_scroll_the_box_above() {
        let tree = vec![
            boxed(
                OwnBox {
                    height: Length::Px(100.0),
                    overflow_y: Overflow::Scroll,
                    ..OwnBox::default()
                },
                1,
                1,
            ),
            boxed(
                OwnBox {
                    height: Length::Px(50.0),
                    shrink: 0.0,
                    ..OwnBox::default()
                },
                2,
                1,
            ),
            boxed(
                OwnBox {
                    width: Length::Px(50.0),
                    height: Length::Px(300.0),
                    shrink: 0.0,
                    ..OwnBox::default()
                },
                0,
                0,
            ),
        ];
        let window = Size {
            width: 800.0,
            height: 600.0,
        };
        let placed = place_with(&tree, window, |_, _| unreachable!("no text"));

        assert_eq!(placed[0].reach.height, 0.0, "the scrolling box");
        assert_eq!(placed[1].rect.height, 50.0);
        assert_eq!(placed[2].rect.height, 300.0, "which sticks out of it");
    }

    #[test]
    fn an_empty_tree_solves_to_nothing() {
        let mut text = TextEngine::new();
        assert!(
            solve(
                &[],
                Size {
                    width: 10.0,
                    height: 10.0
                },
                &mut text
            )
            .is_empty()
        );
    }

    #[test]
    fn margin_min_max_aspect_ratio_wrap_align_self_justify_and_absolute_inset() {
        let mut text = TextEngine::new();
        // Margin + min/max + aspect ratio + align_self + SpaceEvenly + Absolute inset
        let nodes = vec![
            arranged(
                OwnBox {
                    width: Length::Px(300.0),
                    height: Length::Px(200.0),
                    ..OwnBox::default()
                },
                Flex {
                    axis: Axis::Row,
                    justify_content: Justify::SpaceEvenly,
                    align_items: Align::Start,
                    wrap: FlexWrap::NoWrap,
                    gap: 0.0,
                },
                1,
                3,
            ),
            // Child 1: min_width=60 overrides width=20, margin left=10, aspect_ratio=2.0 -> height=30
            boxed(
                OwnBox {
                    width: Length::Px(20.0),
                    min_width: Length::Px(60.0),
                    aspect_ratio: Some(2.0),
                    margin: Edges {
                        top: 5.0,
                        right: 0.0,
                        bottom: 0.0,
                        left: 10.0,
                    },
                    ..OwnBox::default()
                },
                0,
                0,
            ),
            // Child 2: max_width=50 clamps width=100, align_self=End -> y = 200 - 40 = 160
            boxed(
                OwnBox {
                    width: Length::Px(100.0),
                    max_width: Length::Px(50.0),
                    height: Length::Px(40.0),
                    align_self: Some(Align::End),
                    ..OwnBox::default()
                },
                0,
                0,
            ),
            // Child 3: absolute positioned at right=12, bottom=8
            boxed(
                OwnBox {
                    width: Length::Px(30.0),
                    height: Length::Px(20.0),
                    position: Position::Absolute,
                    inset: crate::types::Inset {
                        top: Length::Auto,
                        right: Length::Px(12.0),
                        bottom: Length::Px(8.0),
                        left: Length::Auto,
                    },
                    ..OwnBox::default()
                },
                0,
                0,
            ),
        ];
        let rects = solve(
            &nodes,
            Size {
                width: 300.0,
                height: 200.0,
            },
            &mut text,
        );
        assert_eq!(rects[1].width, 60.0);
        assert_eq!(rects[1].height, 30.0);
        assert_eq!(rects[1].y, 5.0);
        assert_eq!(rects[2].width, 50.0);
        assert_eq!(rects[2].y, 160.0);
        // SpaceEvenly: leftover = 300 - (60 + 10) - 50 = 180 -> 3 gaps of 60
        assert!((rects[1].x - 70.0).abs() < 1.0, "got {:?}", rects[1]);
        assert!((rects[2].x - 190.0).abs() < 1.0, "got {:?}", rects[2]);
        // Absolute child at right=12, bottom=8
        assert_eq!(rects[3].x, 300.0 - 12.0 - 30.0);
        assert_eq!(rects[3].y, 200.0 - 8.0 - 20.0);

        // FlexWrap::Wrap wraps second item onto next line
        let wrap_nodes = vec![
            arranged(
                OwnBox {
                    width: Length::Px(100.0),
                    height: Length::Px(100.0),
                    ..OwnBox::default()
                },
                Flex {
                    axis: Axis::Row,
                    wrap: FlexWrap::Wrap,
                    ..Flex::default()
                },
                1,
                2,
            ),
            boxed(
                OwnBox {
                    width: Length::Px(60.0),
                    height: Length::Px(20.0),
                    shrink: 0.0,
                    ..OwnBox::default()
                },
                0,
                0,
            ),
            boxed(
                OwnBox {
                    width: Length::Px(60.0),
                    height: Length::Px(20.0),
                    shrink: 0.0,
                    ..OwnBox::default()
                },
                0,
                0,
            ),
        ];
        let wrects = solve(
            &wrap_nodes,
            Size {
                width: 100.0,
                height: 100.0,
            },
            &mut text,
        );
        assert_eq!(wrects[1].y, 0.0);
        assert!(wrects[2].y >= 20.0, "wrapped item should move to next line: {:?}", wrects);
    }

    #[test]
    fn retained_layout_skips_clean_sibling_subtrees_and_matches_full_solve() {
        let mut retained = RetainedLayout::new();
        let vp = Size {
            width: 300.0,
            height: 200.0,
        };
        // Root (1) -> ContainerA (2 -> TextLeaf 4), ContainerB (3 -> TextLeaf 5)
        let fixed_box = OwnBox {
            width: Length::Px(100.0),
            height: Length::Px(50.0),
            ..OwnBox::default()
        };
        retained.upsert(
            1,
            &OwnBox {
                width: Length::Px(300.0),
                height: Length::Px(200.0),
                ..OwnBox::default()
            },
            Content::Box(Flex::default()),
        );
        retained.upsert(2, &fixed_box, Content::Box(Flex::default()));
        retained.upsert(3, &fixed_box, Content::Box(Flex::default()));
        retained.upsert(4, &OwnBox::default(), Content::Text(10));
        retained.upsert(5, &OwnBox::default(), Content::Text(20));
        retained.set_children(2, &[4]);
        retained.set_children(3, &[5]);
        retained.set_children(1, &[2, 3]);

        let order = vec![1, 2, 3, 4, 5];
        let children_of = vec![vec![2, 3], vec![4], vec![5], vec![], vec![]];
        let position_of: HashMap<u32, u32> = order
            .iter()
            .enumerate()
            .map(|(i, &id)| (id, i as u32))
            .collect();

        let mut measured_10 = 0;
        let mut measured_20 = 0;
        let p1 = retained.solve_root(1, &order, &children_of, &position_of, vp, 1.0, |c, _| {
            match c {
                Content::Text(10) => {
                    measured_10 += 1;
                    Measured {
                        width: 40.0,
                        height: 16.0,
                        baseline: 12.0,
                    }
                }
                Content::Text(20) => {
                    measured_20 += 1;
                    Measured {
                        width: 50.0,
                        height: 16.0,
                        baseline: 12.0,
                    }
                }
                _ => Measured {
                    width: 0.0,
                    height: 0.0,
                    baseline: 0.0,
                },
            }
        });
        assert!(measured_10 > 0 && measured_20 > 0);
        assert_eq!(p1[3].rect.width, 40.0);
        assert_eq!(p1[4].rect.width, 50.0);

        // Mutate ONLY node 5 (inside fixed-size ContainerB 3); clean sibling 4 must not re-measure!
        measured_10 = 0;
        measured_20 = 0;
        retained.mark_dirty(5);
        let p2 = retained.solve_root(1, &order, &children_of, &position_of, vp, 1.0, |c, _| {
            match c {
                Content::Text(10) => {
                    measured_10 += 1;
                    Measured {
                        width: 40.0,
                        height: 16.0,
                        baseline: 12.0,
                    }
                }
                Content::Text(20) => {
                    measured_20 += 1;
                    Measured {
                        width: 75.0,
                        height: 16.0,
                        baseline: 12.0,
                    }
                }
                _ => Measured {
                    width: 0.0,
                    height: 0.0,
                    baseline: 0.0,
                },
            }
        });
        assert_eq!(measured_10, 0, "clean sibling inside fixed container must use cached layout");
        assert!(measured_20 > 0);
        assert_eq!(p2[3].rect, p1[3].rect);
        assert_eq!(p2[4].rect.width, 75.0);
    }

    #[test]
    fn horizontal_resize_never_spuriously_wraps_single_line_text_in_flex_row() {
        let mut text = TextEngine::new();
        let run = text.register_run(
            "Lattice Workspace",
            &TextStyle {
                size: 14.0,
                weight: 700,
                ..TextStyle::default()
            },
        );
        let one_line_h = text.measure_run(run, None).height;
        assert!(one_line_h > 0.0);

        for width in 700..760 {
            let nodes = vec![
                // 0: Toolbar row
                Node {
                    own_box: OwnBox {
                        width: Length::Px(width as f32),
                        height: Length::Px(44.0),
                        ..OwnBox::default()
                    },
                    content: Content::Box(Flex {
                        axis: Axis::Row,
                        align_items: Align::Center,
                        gap: 8.0,
                        ..Flex::default()
                    }),
                    first_child: 1,
                    child_count: 3,
                },
                // 1: Leading icon box
                Node {
                    own_box: OwnBox {
                        width: Length::Px(24.0),
                        height: Length::Px(24.0),
                        shrink: 0.0,
                        ..OwnBox::default()
                    },
                    content: Content::Box(Flex::default()),
                    first_child: 0,
                    child_count: 0,
                },
                // 2: Brand title with default WhiteSpace::Normal and shrink: 0.0
                Node {
                    own_box: OwnBox {
                        shrink: 0.0,
                        ..OwnBox::default()
                    },
                    content: Content::Text(run),
                    first_child: 0,
                    child_count: 0,
                },
                // 3: Spacer absorbing remaining horizontal width
                Node {
                    own_box: OwnBox {
                        grow: 1.0,
                        ..OwnBox::default()
                    },
                    content: Content::Box(Flex::default()),
                    first_child: 0,
                    child_count: 0,
                },
            ];

            let rects = solve(
                &nodes,
                Size {
                    width: width as f32,
                    height: 44.0,
                },
                &mut text,
            );
            assert!(
                rects[2].height <= one_line_h + 1.0,
                "single-line text wrapped at viewport width {width}: rect={:?}, one_line_h={one_line_h}",
                rects[2]
            );
        }
    }
}
