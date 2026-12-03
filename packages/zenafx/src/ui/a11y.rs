//! Native accessibility bridge for ZenaFX via AccessKit.
//!
//! Converts [`RenderCore`] semantic snapshots (`RenderNodeInspect` + focused
//! node) into incremental [`accesskit::TreeUpdate`]s and dispatches
//! [`accesskit::ActionRequest`]s (`Click`, `Focus`, `Blur`, `SetValue`,
//! `ScrollIntoView`) back into `PlatformRuntime` / `RenderCore`.

use std::collections::{HashMap, HashSet};

use accesskit::{
    Action, ActionData, ActionRequest, Live, Node, NodeId, Rect as AkRect, Role as AkRole,
    ScrollHint, Toggled, TreeId, TreeInfo, TreeUpdate,
};
use zenafx_render::core::{RenderCore, RenderNodeInspect};
use zenafx_render::types::{A11yStates, LiveRegion, Overflow, Rect, Role, Semantics, Size};

/// Synthetic root `NodeId` representing the host OS window.
///
/// Using `u64::MAX` avoids colliding with any `u32` render-node ID while
/// guaranteeing AccessKit always has a single connected root even when a
/// component has not installed a tree yet or displays multiple overlays.
pub const WINDOW_ROOT_ID: NodeId = NodeId(u64::MAX);

/// Map a `RenderCore` node ID to an AccessKit `NodeId`.
#[inline]
pub const fn node_id(render_id: u32) -> NodeId {
    NodeId(render_id as u64)
}

/// Recover a `RenderCore` node ID from an AccessKit `NodeId`, returning
/// `None` for [`WINDOW_ROOT_ID`] or out-of-range IDs.
#[inline]
pub const fn render_id_from_node(id: NodeId) -> Option<u32> {
    if id.0 <= u32::MAX as u64 {
        Some(id.0 as u32)
    } else {
        None
    }
}

/// Semantic and layout data for one render node in an [`A11ySnapshot`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct A11yNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub kind: &'static str,
    pub bounds: Option<Rect>,
    pub text: Option<String>,
    pub focusable: bool,
    pub editable: bool,
    pub focused: bool,
    pub scroll: (f32, f32),
    pub reach: Option<Size>,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    pub semantics: Option<Semantics>,
    pub states: A11yStates,
    pub labelled_by: Vec<u32>,
    pub described_by: Vec<u32>,
    pub controls: Vec<u32>,
    pub active_descendant: Option<u32>,
}

impl A11yNode {
    /// Build an [`A11yNode`] from a [`RenderNodeInspect`] snapshot.
    pub fn from_inspect(n: &RenderNodeInspect) -> Self {
        Self {
            id: n.id,
            parent: n.parent,
            children: n.children.clone(),
            kind: n.kind,
            bounds: n.bounds,
            text: n.text.clone(),
            focusable: n.focusable,
            editable: n.editable,
            focused: n.focused,
            scroll: n.scroll,
            reach: n.reach,
            overflow_x: n.overflow_x,
            overflow_y: n.overflow_y,
            semantics: n.semantics.clone(),
            states: n.states,
            labelled_by: Vec::new(),
            described_by: Vec::new(),
            controls: Vec::new(),
            active_descendant: None,
        }
    }
}

/// Snapshot of the accessibility-relevant state for one frame.
#[derive(Clone, Debug, Default)]
pub struct A11ySnapshot {
    pub title: String,
    pub focused: Option<u32>,
    pub nodes: Vec<A11yNode>,
}

impl A11ySnapshot {
    /// Create an empty snapshot containing only the host window root.
    pub fn empty(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            focused: None,
            nodes: Vec::new(),
        }
    }

    /// Build a snapshot directly from [`RenderCore`].
    pub fn from_core(core: &RenderCore, title: impl Into<String>) -> Self {
        let raw = core.inspect_tree();
        Self::from_inspect(&raw, core.focused(), title)
    }

    /// Build a snapshot from pre-inspected nodes and the focused render ID.
    pub fn from_inspect(
        nodes: &[RenderNodeInspect],
        focused: Option<u32>,
        title: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            focused,
            nodes: nodes.iter().map(A11yNode::from_inspect).collect(),
        }
    }
}

/// Map a ZenaFX semantic [`Role`] to its [`accesskit::Role`].
pub const fn map_role(role: Role) -> AkRole {
    match role {
        Role::None | Role::Generic => AkRole::GenericContainer,
        Role::Group => AkRole::Group,
        Role::Region => AkRole::Region,
        Role::Button => AkRole::Button,
        Role::Link => AkRole::Link,
        Role::Checkbox => AkRole::CheckBox,
        Role::Radio => AkRole::RadioButton,
        Role::RadioGroup => AkRole::RadioGroup,
        Role::Switch => AkRole::Switch,
        Role::Slider => AkRole::Slider,
        Role::ProgressBar => AkRole::ProgressIndicator,
        Role::Meter => AkRole::Meter,
        Role::TextInput => AkRole::TextInput,
        Role::SearchBox => AkRole::SearchInput,
        Role::SpinButton => AkRole::SpinButton,
        Role::ComboBox => AkRole::ComboBox,
        Role::ListBox => AkRole::ListBox,
        Role::ListOption => AkRole::ListBoxOption,
        Role::Menu => AkRole::Menu,
        Role::MenuBar => AkRole::MenuBar,
        Role::MenuItem => AkRole::MenuItem,
        Role::MenuItemCheckbox => AkRole::MenuItemCheckBox,
        Role::MenuItemRadio => AkRole::MenuItemRadio,
        Role::TabList => AkRole::TabList,
        Role::Tab => AkRole::Tab,
        Role::TabPanel => AkRole::TabPanel,
        Role::Dialog => AkRole::Dialog,
        Role::AlertDialog => AkRole::AlertDialog,
        Role::Alert => AkRole::Alert,
        Role::Status => AkRole::Status,
        Role::Tooltip => AkRole::Tooltip,
        Role::Toolbar => AkRole::Toolbar,
        Role::Separator => AkRole::Splitter,
        Role::Heading => AkRole::Heading,
        Role::Label => AkRole::Label,
        Role::ItemList => AkRole::List,
        Role::ListItem => AkRole::ListItem,
        Role::Tree => AkRole::Tree,
        Role::TreeItem => AkRole::TreeItem,
        Role::Table => AkRole::Table,
        Role::Row => AkRole::Row,
        Role::Cell => AkRole::Cell,
        Role::ColumnHeader => AkRole::ColumnHeader,
        Role::Grid => AkRole::Grid,
        Role::GridCell => AkRole::GridCell,
        Role::Image => AkRole::Image,
        Role::ScrollBar => AkRole::ScrollBar,
        Role::Navigation => AkRole::Navigation,
        Role::Main => AkRole::Main,
        Role::Complementary => AkRole::Complementary,
        Role::Banner => AkRole::Banner,
        Role::ContentInfo => AkRole::ContentInfo,
    }
}

fn is_checkable_role(role: Role) -> bool {
    matches!(
        role,
        Role::Checkbox
            | Role::Switch
            | Role::Radio
            | Role::MenuItemCheckbox
            | Role::MenuItemRadio
    )
}

fn is_clickable_role(role: Role) -> bool {
    matches!(
        role,
        Role::Button
            | Role::Link
            | Role::Checkbox
            | Role::Radio
            | Role::Switch
            | Role::Tab
            | Role::MenuItem
            | Role::MenuItemCheckbox
            | Role::MenuItemRadio
            | Role::ListOption
            | Role::TreeItem
    )
}

fn is_value_editable_role(role: Role) -> bool {
    matches!(
        role,
        Role::TextInput | Role::SearchBox | Role::SpinButton | Role::ComboBox | Role::Slider
    )
}

fn infer_role(n: &A11yNode) -> (AkRole, Option<Role>) {
    if let Some(sem) = &n.semantics {
        if sem.role != Role::None {
            return (map_role(sem.role), Some(sem.role));
        }
        return (AkRole::GenericContainer, Some(Role::None));
    }
    if n.editable {
        return (AkRole::TextInput, Some(Role::TextInput));
    }
    if n.kind == "text" && n.text.is_some() {
        return (AkRole::Label, Some(Role::Label));
    }
    if n.kind == "image" {
        return (AkRole::Image, Some(Role::Image));
    }
    (AkRole::GenericContainer, None)
}

fn build_accesskit_node(
    n: &A11yNode,
    live_ids: &HashSet<u32>,
    node_map: &HashMap<u32, &A11yNode>,
    children_override: Option<Vec<NodeId>>,
) -> Node {
    let (ak_role, semantic_role) = infer_role(n);
    let mut node = Node::new(ak_role);

    if let Some(sem) = &n.semantics {
        if let Some(name) = &sem.name {
            node.set_label(name.clone());
        }
        if let Some(desc) = &sem.description {
            node.set_description(desc.clone());
        }
        if let Some(level) = sem.level {
            // `Semantics.level` follows ARIA's 1-based convention; AccessKit
            // expects 0-based levels.
            node.set_level(usize::from(level.saturating_sub(1)));
        }
        match sem.live {
            LiveRegion::Off => {}
            LiveRegion::Polite => node.set_live(Live::Polite),
            LiveRegion::Assertive => node.set_live(Live::Assertive),
        }
        if let Some(v) = sem.value_now
            && v.is_finite()
        {
            node.set_numeric_value(f64::from(v));
        }
        if let Some(v) = sem.value_min
            && v.is_finite()
        {
            node.set_min_numeric_value(f64::from(v));
        }
        if let Some(v) = sem.value_max
            && v.is_finite()
        {
            node.set_max_numeric_value(f64::from(v));
        }
        if let Some(v) = &sem.value_text {
            node.set_value(v.clone());
        }
    }

    if node.value().is_none() {
        if let Some(text) = &n.text {
            if matches!(
                ak_role,
                AkRole::Label | AkRole::TextInput | AkRole::SearchInput | AkRole::Heading
            ) {
                node.set_value(text.clone());
            }
        } else if matches!(ak_role, AkRole::TextInput | AkRole::SearchInput) {
            // Compound inputs (such as `TextInput` in `zenafx-ui`) keep the
            // editable text leaf as a child of the focusable input box.
            for &cid in &n.children {
                if let Some(child) = node_map.get(&cid)
                    && child.editable
                    && let Some(text) = &child.text
                {
                    node.set_value(text.clone());
                    break;
                }
            }
        }
    }

    if n.states.contains(A11yStates::MIXED) {
        node.set_toggled(Toggled::Mixed);
    } else if n.states.contains(A11yStates::CHECKED) {
        node.set_toggled(Toggled::True);
    } else if semantic_role.is_some_and(is_checkable_role) {
        node.set_toggled(Toggled::False);
    }

    if n.states.contains(A11yStates::SELECTED) {
        node.set_selected(true);
    }
    if n.states.contains(A11yStates::EXPANDED) {
        node.set_expanded(true);
    }
    if n.states.contains(A11yStates::DISABLED) {
        node.set_disabled();
    }
    if n.states.contains(A11yStates::INVALID) {
        node.set_invalid(accesskit::Invalid::True);
    }
    if n.states.contains(A11yStates::READONLY) {
        node.set_read_only();
    }
    if n.states.contains(A11yStates::MODAL) {
        node.set_modal();
    }
    if n.states.contains(A11yStates::BUSY) {
        node.set_busy();
    }

    let filter_live = |ids: &[u32]| -> Vec<NodeId> {
        ids.iter()
            .copied()
            .filter(|id| live_ids.contains(id))
            .map(node_id)
            .collect()
    };

    let labelled_by = filter_live(&n.labelled_by);
    if !labelled_by.is_empty() {
        node.set_labelled_by(labelled_by);
    }
    let described_by = filter_live(&n.described_by);
    if !described_by.is_empty() {
        node.set_described_by(described_by);
    }
    let controls = filter_live(&n.controls);
    if !controls.is_empty() {
        node.set_controls(controls);
    }
    if let Some(ad) = n.active_descendant
        && live_ids.contains(&ad)
    {
        node.set_active_descendant(node_id(ad));
    }

    if let Some(b) = n.bounds
        && b.x.is_finite()
        && b.y.is_finite()
        && b.width.is_finite()
        && b.height.is_finite()
    {
        node.set_bounds(AkRect::from_origin_size(
            (f64::from(b.x), f64::from(b.y)),
            (f64::from(b.width.max(0.0)), f64::from(b.height.max(0.0))),
        ));
    }

    if let Some(reach) = n.reach {
        if n.overflow_x != Overflow::Clip && reach.width.is_finite() && reach.width > 0.0 {
            let sx = if n.scroll.0.is_finite() {
                f64::from(n.scroll.0.max(0.0))
            } else {
                0.0
            };
            node.set_scroll_x(sx);
            node.set_scroll_x_min(0.0);
            node.set_scroll_x_max(f64::from(reach.width));
        }
        if n.overflow_y != Overflow::Clip && reach.height.is_finite() && reach.height > 0.0 {
            let sy = if n.scroll.1.is_finite() {
                f64::from(n.scroll.1.max(0.0))
            } else {
                0.0
            };
            node.set_scroll_y(sy);
            node.set_scroll_y_min(0.0);
            node.set_scroll_y_max(f64::from(reach.height));
        }
    }

    if !n.states.contains(A11yStates::DISABLED) {
        if n.focusable {
            node.add_action(Action::Focus);
            if n.focused {
                node.add_action(Action::Blur);
            }
        }
        if n.focusable || semantic_role.is_some_and(is_clickable_role) {
            node.add_action(Action::Click);
        }
        if n.editable || semantic_role.is_some_and(is_value_editable_role) {
            node.add_action(Action::SetValue);
        }
    }
    if n.bounds.is_some() {
        node.add_action(Action::ScrollIntoView);
    }

    if let Some(children) = children_override {
        if !children.is_empty() {
            node.set_children(children);
        }
    } else {
        let children = filter_live(&n.children);
        if !children.is_empty() {
            node.set_children(children);
        }
    }

    node
}

fn build_tree_map(snapshot: &A11ySnapshot) -> (HashMap<NodeId, Node>, NodeId) {
    let mut node_map: HashMap<u32, &A11yNode> = HashMap::with_capacity(snapshot.nodes.len());
    let mut live_ids: HashSet<u32> = HashSet::with_capacity(snapshot.nodes.len());
    for n in &snapshot.nodes {
        if live_ids.insert(n.id) {
            node_map.insert(n.id, n);
        }
    }

    // Collect top-level roots (nodes with no live parent, such as the primary
    // root and any detached overlays) while ensuring every node has exactly one
    // parent in the emitted AccessKit tree.
    let mut root_children_u32: Vec<u32> = Vec::new();
    let mut seen_roots: HashSet<u32> = HashSet::new();
    for n in &snapshot.nodes {
        let has_live_parent = n.parent.is_some_and(|p| live_ids.contains(&p));
        if !has_live_parent && seen_roots.insert(n.id) {
            root_children_u32.push(n.id);
        }
    }

    // Deduplicate child references across the whole tree so AccessKit never
    // sees a node claimed by two parents or in a cycle.
    let mut visited: HashSet<u32> = HashSet::with_capacity(live_ids.len());
    let mut queue: Vec<u32> = Vec::with_capacity(live_ids.len());
    let mut clean_root_children: Vec<NodeId> = Vec::with_capacity(root_children_u32.len());
    for rid in root_children_u32 {
        if visited.insert(rid) {
            clean_root_children.push(node_id(rid));
            queue.push(rid);
        }
    }

    let mut clean_children: HashMap<u32, Vec<NodeId>> = HashMap::with_capacity(live_ids.len());
    let mut idx = 0;
    while idx < queue.len() {
        let id = queue[idx];
        idx += 1;
        if let Some(n) = node_map.get(&id) {
            let mut kids = Vec::new();
            for &cid in &n.children {
                if live_ids.contains(&cid) && visited.insert(cid) {
                    kids.push(node_id(cid));
                    queue.push(cid);
                }
            }
            clean_children.insert(id, kids);
        }
    }

    let mut nodes: HashMap<NodeId, Node> = HashMap::with_capacity(visited.len() + 1);
    let mut root_node = Node::new(AkRole::Window);
    if !snapshot.title.is_empty() {
        root_node.set_label(snapshot.title.clone());
    }
    if !clean_root_children.is_empty() {
        root_node.set_children(clean_root_children);
    }
    nodes.insert(WINDOW_ROOT_ID, root_node);

    for id in &visited {
        let n = node_map[id];
        let kids = clean_children.remove(id).unwrap_or_default();
        let ak_node = build_accesskit_node(n, &visited, &node_map, Some(kids));
        nodes.insert(node_id(*id), ak_node);
    }

    let focus = snapshot
        .focused
        .filter(|id| visited.contains(id))
        .map(node_id)
        .unwrap_or(WINDOW_ROOT_ID);

    (nodes, focus)
}

/// Maintains the last-sent AccessKit tree and emits full or incremental
/// [`TreeUpdate`]s from [`A11ySnapshot`]s.
#[derive(Debug, Default)]
pub struct AccessKitBridge {
    active: bool,
    initialized: bool,
    prev_nodes: HashMap<NodeId, Node>,
    prev_focus: Option<NodeId>,
}

impl AccessKitBridge {
    /// Create an inactive bridge. It emits updates once [`Self::activate`]
    /// is called (typically when AccessKit receives `InitialTreeRequested`).
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether an assistive-technology client has requested the tree and has
    /// not deactivated it.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Mark the bridge active and reset cached state so the next update sends
    /// a full tree.
    pub fn activate(&mut self) {
        self.active = true;
        self.initialized = false;
        self.prev_nodes.clear();
        self.prev_focus = None;
    }

    /// Mark the bridge inactive and release cached node copies.
    pub fn deactivate(&mut self) {
        self.active = false;
        self.initialized = false;
        self.prev_nodes.clear();
        self.prev_focus = None;
    }

    /// Build a full [`TreeUpdate`] (with `TreeInfo`) for `snapshot` and record
    /// it as the baseline for future incremental updates.
    pub fn build_full_update(&mut self, snapshot: &A11ySnapshot) -> TreeUpdate {
        let (next_nodes, focus) = build_tree_map(snapshot);
        let mut nodes: Vec<(NodeId, Node)> = Vec::with_capacity(next_nodes.len());
        // Emit WINDOW_ROOT_ID first, then deterministic NodeId order.
        if let Some(root) = next_nodes.get(&WINDOW_ROOT_ID) {
            nodes.push((WINDOW_ROOT_ID, root.clone()));
        }
        let mut rest: Vec<(NodeId, Node)> = next_nodes
            .iter()
            .filter(|(id, _)| **id != WINDOW_ROOT_ID)
            .map(|(id, node)| (*id, node.clone()))
            .collect();
        rest.sort_by_key(|(id, _)| id.0);
        nodes.extend(rest);

        self.active = true;
        self.initialized = true;
        self.prev_nodes = next_nodes;
        self.prev_focus = Some(focus);

        TreeUpdate {
            nodes,
            tree: Some(TreeInfo {
                root: WINDOW_ROOT_ID,
                toolkit_name: Some("ZenaFX".to_owned()),
                toolkit_version: Some(env!("CARGO_PKG_VERSION").to_owned()),
            }),
            tree_id: TreeId::ROOT,
            focus,
        }
    }

    /// Build an incremental [`TreeUpdate`] containing only nodes that were added
    /// or changed since the previous update, or `None` if neither nodes nor
    /// focus changed.
    pub fn build_incremental_update(&mut self, snapshot: &A11ySnapshot) -> Option<TreeUpdate> {
        if !self.initialized {
            return Some(self.build_full_update(snapshot));
        }
        let (next_nodes, focus) = build_tree_map(snapshot);
        let mut changed: Vec<(NodeId, Node)> = Vec::new();
        for (id, node) in &next_nodes {
            if self.prev_nodes.get(id) != Some(node) {
                changed.push((*id, node.clone()));
            }
        }
        changed.sort_by_key(|(id, _)| id.0);

        if changed.is_empty() && self.prev_focus == Some(focus) {
            return None;
        }

        self.prev_nodes = next_nodes;
        self.prev_focus = Some(focus);

        Some(TreeUpdate {
            nodes: changed,
            tree: None,
            tree_id: TreeId::ROOT,
            focus,
        })
    }
}

/// Target surface/runtime capable of executing accessibility actions.
pub trait A11yActionTarget {
    fn inspect_tree(&self) -> Vec<RenderNodeInspect>;
    fn hit_test(&self, x: f32, y: f32) -> Option<u32>;
    fn click_at(&mut self, x: f32, y: f32) -> bool;
    fn click_node(&mut self, id: u32) -> bool;
    fn focus_node(&mut self, id: Option<u32>) -> bool;
    fn set_scroll(&mut self, id: u32, x: f32, y: f32) -> bool;
    fn set_text_value(&mut self, id: u32, value: &str) -> bool;
    fn set_numeric_value(&mut self, id: u32, value: f64) -> bool;
}

fn minimal_scroll(scroll: f32, near: f32, far: f32, start: f32, extent: f32) -> f32 {
    let end = start + extent;
    if far - scroll > end {
        far - end
    } else if near - scroll < start {
        near - start
    } else {
        scroll
    }
}

fn hinted_scroll_axis(
    scroll: f32,
    near: f32,
    far: f32,
    start: f32,
    extent: f32,
    align_start: Option<bool>,
) -> f32 {
    match align_start {
        Some(true) => near - start,
        Some(false) => far - (start + extent),
        None => minimal_scroll(scroll, near, far, start, extent),
    }
}

/// Compute `(ancestor_id, scroll_x, scroll_y)` updates required to bring
/// `target_id` into view within all scrollable ancestors.
pub fn compute_scroll_into_view(
    nodes: &[RenderNodeInspect],
    target_id: u32,
    hint: Option<ScrollHint>,
) -> Vec<(u32, f32, f32)> {
    let by_id: HashMap<u32, &RenderNodeInspect> = nodes.iter().map(|n| (n.id, n)).collect();
    let Some(target) = by_id.get(&target_id) else {
        return Vec::new();
    };
    let Some(mut rect) = target.bounds else {
        return Vec::new();
    };

    let (align_x, align_y) = match hint {
        Some(ScrollHint::TopLeft) => (Some(true), Some(true)),
        Some(ScrollHint::BottomRight) => (Some(false), Some(false)),
        Some(ScrollHint::TopEdge) => (None, Some(true)),
        Some(ScrollHint::BottomEdge) => (None, Some(false)),
        Some(ScrollHint::LeftEdge) => (Some(true), None),
        Some(ScrollHint::RightEdge) => (Some(false), None),
        None => (None, None),
    };

    let mut updates = Vec::new();
    let mut cur_parent = target.parent;
    while let Some(pid) = cur_parent {
        let Some(outer) = by_id.get(&pid) else {
            break;
        };
        cur_parent = outer.parent;
        let (Some(frame), Some(reach)) = (outer.bounds, outer.reach) else {
            continue;
        };

        let (old_sx, old_sy) = outer.scroll;
        let mut nx = old_sx;
        let mut ny = old_sy;
        let pad = outer.padding;

        if outer.overflow_x != Overflow::Clip && reach.width > 0.0 {
            let start = frame.x + pad.left;
            let extent = (frame.width - pad.left - pad.right).max(0.0);
            let near = rect.x + old_sx;
            let far = rect.x + rect.width + old_sx;
            let desired = hinted_scroll_axis(old_sx, near, far, start, extent, align_x);
            nx = desired.clamp(0.0, reach.width.max(0.0));
        }

        if outer.overflow_y != Overflow::Clip && reach.height > 0.0 {
            let start = frame.y + pad.top;
            let extent = (frame.height - pad.top - pad.bottom).max(0.0);
            let near = rect.y + old_sy;
            let far = rect.y + rect.height + old_sy;
            let desired = hinted_scroll_axis(old_sy, near, far, start, extent, align_y);
            ny = desired.clamp(0.0, reach.height.max(0.0));
        }

        if (nx - old_sx).abs() > f32::EPSILON || (ny - old_sy).abs() > f32::EPSILON {
            updates.push((pid, nx, ny));
            // Shift the target rect by the scroll delta we just applied so
            // outer scroll containers see the updated position.
            rect.x += old_sx - nx;
            rect.y += old_sy - ny;
        }
    }

    updates
}

fn nearest_focusable_id(by_id: &HashMap<u32, &RenderNodeInspect>, start: u32) -> Option<u32> {
    let mut cur = Some(start);
    while let Some(id) = cur {
        let node = by_id.get(&id)?;
        if node.focusable {
            return Some(id);
        }
        cur = node.parent;
    }
    None
}

fn is_descendant_or_self(
    by_id: &HashMap<u32, &RenderNodeInspect>,
    candidate: u32,
    ancestor: u32,
) -> bool {
    let mut cur = Some(candidate);
    while let Some(id) = cur {
        if id == ancestor {
            return true;
        }
        cur = by_id.get(&id).and_then(|n| n.parent);
    }
    false
}

/// Dispatch an AccessKit [`ActionRequest`] into `target`. Returns `true` if the
/// action changed state and a redraw should be requested.
pub fn dispatch_action(target: &mut impl A11yActionTarget, request: &ActionRequest) -> bool {
    let Some(id) = render_id_from_node(request.target_node) else {
        if matches!(request.action, Action::Blur) {
            return target.focus_node(None);
        }
        return false;
    };

    let nodes = target.inspect_tree();
    let by_id: HashMap<u32, &RenderNodeInspect> = nodes.iter().map(|n| (n.id, n)).collect();
    let Some(node) = by_id.get(&id).copied() else {
        return false;
    };

    if node.states.contains(A11yStates::DISABLED)
        && !matches!(request.action, Action::ScrollIntoView)
    {
        return false;
    }

    match request.action {
        Action::Focus => {
            let focus_id = nearest_focusable_id(&by_id, id);
            if let Some(fid) = focus_id {
                target.focus_node(Some(fid))
            } else {
                false
            }
        }
        Action::Blur => target.focus_node(None),
        Action::Click => {
            if let Some(b) = node.bounds
                && b.width > 0.0
                && b.height > 0.0
            {
                let cx = b.x + b.width * 0.5;
                let cy = b.y + b.height * 0.5;
                if let Some(hit) = target.hit_test(cx, cy)
                    && is_descendant_or_self(&by_id, hit, id)
                {
                    return target.click_at(cx, cy);
                }
            }
            target.click_node(id)
        }
        Action::SetValue => match &request.data {
            Some(ActionData::Value(text)) => {
                let focus_id = nearest_focusable_id(&by_id, id).unwrap_or(id);
                target.set_text_value(focus_id, text)
            }
            Some(ActionData::NumericValue(val)) => target.set_numeric_value(id, *val),
            _ => false,
        },
        Action::ScrollIntoView => {
            let hint = match request.data {
                Some(ActionData::ScrollHint(h)) => Some(h),
                _ => None,
            };
            let updates = compute_scroll_into_view(&nodes, id, hint);
            let mut changed = false;
            for (anc_id, sx, sy) in updates {
                changed |= target.set_scroll(anc_id, sx, sy);
            }
            changed
        }
        Action::SetScrollOffset => match request.data {
            Some(ActionData::SetScrollOffset(pt)) => target.set_scroll(id, pt.x as f32, pt.y as f32),
            _ => false,
        },
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use accesskit::ActionData;

    fn make_node(id: u32, parent: Option<u32>, children: Vec<u32>) -> A11yNode {
        A11yNode {
            id,
            parent,
            children,
            kind: "box",
            ..A11yNode::default()
        }
    }

    #[test]
    fn incremental_tree_update_maps_semantics_relations_states_and_diffs() {
        let mut root = make_node(1, None, vec![2, 3]);
        root.semantics = Some(Semantics {
            role: Role::Region,
            name: Some("Form".to_owned()),
            live: LiveRegion::Polite,
            ..Semantics::default()
        });

        let mut heading = make_node(2, Some(1), vec![]);
        heading.semantics = Some(Semantics {
            role: Role::Heading,
            name: Some("Profile".to_owned()),
            level: Some(2),
            ..Semantics::default()
        });
        heading.bounds = Some(Rect {
            x: 10.0,
            y: 12.0,
            width: 200.0,
            height: 24.0,
        });

        let mut slider = make_node(3, Some(1), vec![]);
        slider.focusable = true;
        slider.focused = true;
        slider.semantics = Some(Semantics {
            role: Role::Slider,
            name: Some("Volume".to_owned()),
            description: Some("Output level".to_owned()),
            value_now: Some(50.0),
            value_min: Some(0.0),
            value_max: Some(100.0),
            value_text: Some("50%".to_owned()),
            ..Semantics::default()
        });
        slider.states = A11yStates::DISABLED | A11yStates::INVALID;
        slider.labelled_by = vec![2];
        slider.described_by = vec![2];
        slider.controls = vec![1];
        slider.active_descendant = Some(2);

        let snap = A11ySnapshot {
            title: "Test Window".to_owned(),
            focused: Some(3),
            nodes: vec![root, heading, slider],
        };

        let mut bridge = AccessKitBridge::new();
        let initial = bridge.build_full_update(&snap);
        assert!(initial.tree.is_some());
        assert_eq!(initial.focus, node_id(3));
        assert_eq!(initial.nodes.len(), 4);

        let slider_ak = &initial
            .nodes
            .iter()
            .find(|(id, _)| *id == node_id(3))
            .unwrap()
            .1;
        assert_eq!(slider_ak.role(), AkRole::Slider);
        assert_eq!(slider_ak.label(), Some("Volume"));
        assert_eq!(slider_ak.description(), Some("Output level"));
        assert_eq!(slider_ak.numeric_value(), Some(50.0));
        assert_eq!(slider_ak.min_numeric_value(), Some(0.0));
        assert_eq!(slider_ak.max_numeric_value(), Some(100.0));
        assert_eq!(slider_ak.value(), Some("50%"));
        assert!(slider_ak.is_disabled());
        assert_eq!(slider_ak.invalid(), Some(accesskit::Invalid::True));
        assert_eq!(slider_ak.labelled_by(), &[node_id(2)]);
        assert_eq!(slider_ak.described_by(), &[node_id(2)]);
        assert_eq!(slider_ak.controls(), &[node_id(1)]);
        assert_eq!(slider_ak.active_descendant(), Some(node_id(2)));

        let heading_ak = &initial
            .nodes
            .iter()
            .find(|(id, _)| *id == node_id(2))
            .unwrap()
            .1;
        assert_eq!(heading_ak.role(), AkRole::Heading);
        assert_eq!(heading_ak.level(), Some(1));
        assert_eq!(
            heading_ak.bounds(),
            Some(AkRect::from_origin_size((10.0, 12.0), (200.0, 24.0)))
        );

        // Unchanged snapshot yields no incremental update.
        assert!(bridge.build_incremental_update(&snap).is_none());

        // Update only slider value_now -> only slider node emitted.
        let mut updated = snap.clone();
        updated.nodes[2]
            .semantics
            .as_mut()
            .unwrap()
            .value_now = Some(75.0);
        let inc = bridge.build_incremental_update(&updated).expect("delta");
        assert!(inc.tree.is_none());
        assert_eq!(inc.nodes.len(), 1);
        assert_eq!(inc.nodes[0].0, node_id(3));
        assert_eq!(inc.nodes[0].1.numeric_value(), Some(75.0));
    }

    #[derive(Default)]
    struct MockTarget {
        nodes: Vec<RenderNodeInspect>,
        hit: Option<u32>,
        clicked_at: Vec<(f32, f32)>,
        clicked_nodes: Vec<u32>,
        focused: Vec<Option<u32>>,
        scrolls: Vec<(u32, f32, f32)>,
        text_values: Vec<(u32, String)>,
        numeric_values: Vec<(u32, f64)>,
    }

    impl A11yActionTarget for MockTarget {
        fn inspect_tree(&self) -> Vec<RenderNodeInspect> {
            self.nodes.clone()
        }
        fn hit_test(&self, _x: f32, _y: f32) -> Option<u32> {
            self.hit
        }
        fn click_at(&mut self, x: f32, y: f32) -> bool {
            self.clicked_at.push((x, y));
            true
        }
        fn click_node(&mut self, id: u32) -> bool {
            self.clicked_nodes.push(id);
            true
        }
        fn focus_node(&mut self, id: Option<u32>) -> bool {
            self.focused.push(id);
            true
        }
        fn set_scroll(&mut self, id: u32, x: f32, y: f32) -> bool {
            self.scrolls.push((id, x, y));
            true
        }
        fn set_text_value(&mut self, id: u32, value: &str) -> bool {
            self.text_values.push((id, value.to_owned()));
            true
        }
        fn set_numeric_value(&mut self, id: u32, value: f64) -> bool {
            self.numeric_values.push((id, value));
            true
        }
    }

    fn inspect_stub(id: u32, parent: Option<u32>, children: Vec<u32>) -> RenderNodeInspect {
        RenderNodeInspect {
            id,
            parent,
            children,
            kind: "box",
            bounds: Some(Rect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 40.0,
            }),
            clip: None,
            padding: zenafx_render::types::Edges::default(),
            margin: zenafx_render::types::Edges::default(),
            scroll: (0.0, 0.0),
            reach: None,
            overflow_x: Overflow::Clip,
            overflow_y: Overflow::Clip,
            style: zenafx_render::scene::NodeStyle::Nothing,
            text: None,
            cursor: zenafx_render::scene::Cursor::Default,
            focusable: false,
            editable: false,
            unselectable: false,
            hovered: false,
            pressed: false,
            focused: false,
            spilled: false,
            semantics: None,
            states: A11yStates::empty(),
        }
    }

    #[test]
    fn action_dispatch_routes_click_focus_set_value_and_scroll_into_view() {
        let mut scroller = inspect_stub(1, None, vec![2, 3]);
        scroller.bounds = Some(Rect {
            x: 0.0,
            y: 0.0,
            width: 200.0,
            height: 100.0,
        });
        scroller.overflow_y = Overflow::Scroll;
        scroller.reach = Some(Size {
            width: 0.0,
            height: 200.0,
        });

        let mut btn = inspect_stub(2, Some(1), vec![]);
        btn.focusable = true;
        btn.bounds = Some(Rect {
            x: 10.0,
            y: 20.0,
            width: 80.0,
            height: 30.0,
        });

        let mut item = inspect_stub(3, Some(1), vec![]);
        item.focusable = true;
        item.bounds = Some(Rect {
            x: 0.0,
            y: 200.0,
            width: 200.0,
            height: 40.0,
        });

        let mut target = MockTarget {
            nodes: vec![scroller, btn, item],
            hit: Some(2),
            ..MockTarget::default()
        };

        assert!(dispatch_action(
            &mut target,
            &ActionRequest {
                action: Action::Click,
                target_tree: TreeId::ROOT,
                target_node: node_id(2),
                data: None,
            }
        ));
        assert_eq!(target.clicked_at, vec![(50.0, 35.0)]);

        assert!(dispatch_action(
            &mut target,
            &ActionRequest {
                action: Action::Focus,
                target_tree: TreeId::ROOT,
                target_node: node_id(3),
                data: None,
            }
        ));
        assert_eq!(target.focused, vec![Some(3)]);

        assert!(dispatch_action(
            &mut target,
            &ActionRequest {
                action: Action::SetValue,
                target_tree: TreeId::ROOT,
                target_node: node_id(2),
                data: Some(ActionData::Value("hello".into())),
            }
        ));
        assert_eq!(target.text_values, vec![(2, "hello".to_owned())]);

        assert!(dispatch_action(
            &mut target,
            &ActionRequest {
                action: Action::ScrollIntoView,
                target_tree: TreeId::ROOT,
                target_node: node_id(3),
                data: None,
            }
        ));
        assert_eq!(target.scrolls, vec![(1, 0.0, 140.0)]);
    }
}
