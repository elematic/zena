//! Flat native render core (`zenafx:core/render@0.1.0`).
//!
//! `RenderCore` is the Rust bottom layer of the three-layer ZenaFX stack
//! (`docs/design/zenafx-platform-core.md`). It holds a flat retained render
//! tree of boxes and text runs with already-resolved built-in layout and paint
//! properties, and owns layout (`taffy`), text shaping (`parley`), raster
//! command generation, hit testing, scrolling, focus order, and text
//! selection.
//!
//! It knows nothing about slots, templates, holes, custom properties,
//! inheritance, stylesheets, or style rules — those live in the WebAssembly
//! platform component above it, which drives `RenderCore` through batched
//! [`RenderOp`]s and receives [`CoreEvent`] notifications only for nodes whose
//! [`WatchFlags`] request them.

use std::collections::HashMap;
use std::sync::Arc;

use vello_cpu::Pixmap;
use vello_cpu::color::PremulRgba8;
use vello_cpu::kurbo::BezPath;
#[cfg(feature = "wasmtime")]
use wasmtime::component::{ComponentType, Lift, Lower};

use super::events::{KeyEvent, Modifiers, PointerInput};
use super::layout::{Placed, RetainedLayout, measure_text};
use super::paint::ScrollBlit;
use super::scene::{Cursor, NodeStyle, TextSelection};
use super::text::TextEngine;
use super::types::{
    A11yStates, Axis, CaretStyle, ClipRect, Color, Command, Content, Corners, DecorationCmd,
    DecorationLayer, Edges, Flex, Glyphs, HostEnv, ImageCmd, Layout, Measured, Overflow,
    OverlayAnchor, OverlayDismiss, OverlayDismissReason, OverlaySpec, OwnBox, PaintedVectorLayer,
    PathCmd, PathData, Placement, Quad, RangeDecoration, Rect, RenderNodeMetrics, ScaleTransform,
    Semantics, Size, TextCaret, TextMetrics, TextRange, TextSpan, TextStyle, VectorCmd,
};

/// Scrollbar thumb geometry and colours, matching `scene.rs`.
const THUMB_WIDTH: f32 = 6.0;
const THUMB_ACTIVE_WIDTH: f32 = 8.0;
const THUMB_INSET: f32 = 3.0;
const THUMB_HIT_WIDTH: f32 = 12.0;
const THUMB_DARK: Color = Color {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 0.28,
};
const THUMB_LIGHT: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.34,
};
const CARET_WIDTH: f32 = 1.5;
const SELECTION: Color = Color {
    r: 0.25,
    g: 0.52,
    b: 0.96,
    a: 0.28,
};
const PRESS_AGAIN_WITHIN_MS: f64 = 500.0;
const PRESS_AGAIN_NEAR: f32 = 4.0;

const INSPECT_MARGIN: Color = Color {
    r: 0.96,
    g: 0.62,
    b: 0.04,
    a: 0.24,
};
const INSPECT_CONTENT: Color = Color {
    r: 0.24,
    g: 0.56,
    b: 0.94,
    a: 0.28,
};
const INSPECT_PADDING: Color = Color {
    r: 0.28,
    g: 0.72,
    b: 0.38,
    a: 0.30,
};
const INSPECT_OUTLINE: Color = Color {
    r: 0.16,
    g: 0.48,
    b: 0.95,
    a: 0.95,
};
const INSPECT_SELECTED_OUTLINE: Color = Color {
    r: 0.55,
    g: 0.36,
    b: 0.96,
    a: 0.95,
};
const INSPECT_MEASURE: Color = Color {
    r: 0.94,
    g: 0.24,
    b: 0.44,
    a: 0.96,
};
const INSPECT_BADGE_BG: Color = Color {
    r: 0.11,
    g: 0.13,
    b: 0.17,
    a: 0.92,
};
const INSPECT_BADGE_FG: Color = Color {
    r: 0.97,
    g: 0.98,
    b: 1.0,
    a: 1.0,
};

/// Active DevTools element picker and measurement overlay state.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectOverlayState {
    pub hovered: Option<u32>,
    pub selected: Option<u32>,
    pub measure: bool,
}

/// One pixel-distance measurement line between two inspected boxes or a box and
/// its parent/viewport.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct MeasureGuide {
    pub start_x: f32,
    pub start_y: f32,
    pub end_x: f32,
    pub end_y: f32,
    pub distance: f32,
    pub horizontal: bool,
}

#[cfg(not(target_arch = "wasm32"))]
fn now_ms() -> f64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0
}

#[cfg(target_arch = "wasm32")]
fn now_ms() -> f64 {
    0.0
}

#[cfg(not(target_arch = "wasm32"))]
fn now_us() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_micros() as u64
}

#[cfg(target_arch = "wasm32")]
fn now_us() -> u64 {
    0
}

/// Per-frame timing and node-count telemetry captured by [`RenderCore::draw`].
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct DrawStats {
    pub total_nodes: u32,
    pub visible_nodes: u32,
    pub quads: u32,
    pub glyph_runs: u32,
    pub did_solve: bool,
    pub solve_us: u64,
    pub commit_us: u64,
    pub display_list_us: u64,
}

/// Full layout, box-model, and interaction snapshot for one render node.
#[derive(Clone, Debug)]
pub struct RenderNodeInspect {
    pub id: u32,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub kind: &'static str,
    pub bounds: Option<Rect>,
    pub clip: Option<Rect>,
    pub padding: Edges,
    pub margin: Edges,
    pub scroll: (f32, f32),
    pub reach: Option<Size>,
    pub overflow_x: Overflow,
    pub overflow_y: Overflow,
    pub style: NodeStyle,
    pub text: Option<String>,
    pub cursor: Cursor,
    pub focusable: bool,
    pub editable: bool,
    pub unselectable: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub spilled: bool,
    pub semantics: Option<Semantics>,
    pub states: A11yStates,
}

// Which host-driven state transitions on a render node should emit a
// `CoreEvent` to the platform component.
#[cfg(feature = "wasmtime")]
wasmtime::component::flags! {
    WatchFlags {
        #[component(name = "hovered")]
        const HOVERED;
        #[component(name = "pressed")]
        const PRESSED;
        #[component(name = "focused")]
        const FOCUSED;
        #[component(name = "size")]
        const SIZE;
        #[component(name = "scroll")]
        const SCROLL;
        #[component(name = "focus-visible")]
        const FOCUS_VISIBLE;
    }
}

/// Non-wasmtime mirror of [`WatchFlags`] for `wasm32` / browser builds.
#[cfg(not(feature = "wasmtime"))]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchFlags(u8);

#[cfg(not(feature = "wasmtime"))]
impl WatchFlags {
    pub const HOVERED: Self = Self(1 << 0);
    pub const PRESSED: Self = Self(1 << 1);
    pub const FOCUSED: Self = Self(1 << 2);
    pub const SIZE: Self = Self(1 << 3);
    pub const SCROLL: Self = Self(1 << 4);
    pub const FOCUS_VISIBLE: Self = Self(1 << 5);

    pub const fn empty() -> Self {
        Self(0)
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

#[cfg(not(feature = "wasmtime"))]
impl std::ops::BitOr for WatchFlags {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

#[cfg(not(feature = "wasmtime"))]
impl std::ops::BitOrAssign for WatchFlags {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}

/// Initial resolved definition of a flat render node.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct RenderNodeDef {
    #[cfg_attr(feature = "wasmtime", component(name = "box"))]
    pub own_box: OwnBox,
    pub layout: Layout,
    pub style: NodeStyle,
    pub cursor: Cursor,
    pub focusable: bool,
    pub editable: bool,
    pub unselectable: bool,
    pub watched: WatchFlags,
    pub semantics: Option<Semantics>,
    pub states: A11yStates,
}

impl Default for RenderNodeDef {
    fn default() -> Self {
        Self {
            own_box: OwnBox::default(),
            layout: Layout::default(),
            style: NodeStyle::Nothing,
            cursor: Cursor::Default,
            focusable: false,
            editable: false,
            unselectable: false,
            watched: WatchFlags::empty(),
            semantics: None,
            states: A11yStates::empty(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct CreateOp {
    pub id: u32,
    pub def: RenderNodeDef,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct ChildrenOp {
    pub parent: u32,
    pub children: Vec<u32>,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct BoxOp {
    pub id: u32,
    #[cfg_attr(feature = "wasmtime", component(name = "box"))]
    pub own_box: OwnBox,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct LayoutOp {
    pub id: u32,
    pub layout: Layout,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct StyleOp {
    pub id: u32,
    pub style: NodeStyle,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct ContentOp {
    pub id: u32,
    pub content: String,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextStyleOp {
    pub id: u32,
    pub style: TextStyle,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct CursorOp {
    pub id: u32,
    pub cursor: Cursor,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct InteractionOp {
    pub id: u32,
    pub focusable: bool,
    pub editable: bool,
    pub unselectable: bool,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct WatchedOp {
    pub id: u32,
    pub watched: WatchFlags,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct SemanticsOp {
    pub id: u32,
    pub semantics: Option<Semantics>,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct StatesOp {
    pub id: u32,
    pub states: A11yStates,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct OverlayOp {
    pub id: u32,
    pub overlay: Option<OverlaySpec>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextSpansOp {
    pub id: u32,
    pub spans: Vec<TextSpan>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextDecorationsOp {
    pub id: u32,
    pub decorations: Vec<RangeDecoration>,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct TextCaretsOp {
    pub id: u32,
    pub carets: Vec<TextCaret>,
}

/// One flat render-tree mutation sent from the platform component.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum RenderOp {
    #[cfg_attr(feature = "wasmtime", component(name = "create"))]
    Create(CreateOp),
    #[cfg_attr(feature = "wasmtime", component(name = "remove"))]
    Remove(u32),
    #[cfg_attr(feature = "wasmtime", component(name = "set-root"))]
    SetRoot(Option<u32>),
    #[cfg_attr(feature = "wasmtime", component(name = "set-children"))]
    SetChildren(ChildrenOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-box"))]
    SetBox(BoxOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-layout"))]
    SetLayout(LayoutOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-style"))]
    SetStyle(StyleOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-content"))]
    SetContent(ContentOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-text-style"))]
    SetTextStyle(TextStyleOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-cursor"))]
    SetCursor(CursorOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-interaction"))]
    SetInteraction(InteractionOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-watched"))]
    SetWatched(WatchedOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-semantics"))]
    SetSemantics(SemanticsOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-states"))]
    SetStates(StatesOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-overlay"))]
    SetOverlay(OverlayOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-text-spans"))]
    SetTextSpans(TextSpansOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-text-decorations"))]
    SetTextDecorations(TextDecorationsOp),
    #[cfg_attr(feature = "wasmtime", component(name = "set-text-carets"))]
    SetTextCarets(TextCaretsOp),
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct NodeSize {
    pub id: u32,
    pub width: f32,
    pub height: f32,
}

#[derive(Copy, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(record))]
pub struct NodeScroll {
    pub id: u32,
    #[cfg_attr(feature = "wasmtime", component(name = "scroll-x"))]
    pub scroll_x: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "scroll-y"))]
    pub scroll_y: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "reach-x"))]
    pub reach_x: f32,
    #[cfg_attr(feature = "wasmtime", component(name = "reach-y"))]
    pub reach_y: f32,
}

/// Batched host-state notification emitted by [`RenderCore`] back to the
/// platform component when watched states change.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "wasmtime", derive(ComponentType, Lift, Lower))]
#[cfg_attr(feature = "wasmtime", component(variant))]
pub enum CoreEvent {
    #[cfg_attr(feature = "wasmtime", component(name = "hover-target"))]
    HoverTarget(Option<u32>),
    #[cfg_attr(feature = "wasmtime", component(name = "press-target"))]
    PressTarget(Option<u32>),
    #[cfg_attr(feature = "wasmtime", component(name = "focus-target"))]
    FocusTarget(Option<u32>),
    #[cfg_attr(feature = "wasmtime", component(name = "sizes-changed"))]
    SizesChanged(Vec<NodeSize>),
    #[cfg_attr(feature = "wasmtime", component(name = "scroll-changed"))]
    ScrollChanged(Vec<NodeScroll>),
    #[cfg_attr(feature = "wasmtime", component(name = "env-changed"))]
    EnvChanged(HostEnv),
    #[cfg_attr(feature = "wasmtime", component(name = "overlay-dismissed"))]
    OverlayDismissed(OverlayDismiss),
    #[cfg_attr(feature = "wasmtime", component(name = "focus-visible"))]
    FocusVisible(bool),
}

/// Outcome of processing a pointer input in [`RenderCore`].
#[derive(Clone, Debug, PartialEq)]
pub struct PointerOutcome {
    /// Hit render node under the pointer (or the captured node while captured).
    pub target: Option<u32>,
    /// Whether the native core changed something that requires a redraw
    /// (scrolling or selection).
    pub needs_redraw: bool,
    /// Watched state transitions to forward to the platform component.
    pub events: Vec<CoreEvent>,
    /// Click count for button-down inputs (1=single, 2=double, 3=triple); 0 otherwise.
    pub click_count: u8,
    /// Active keyboard modifiers at the time of the pointer input.
    pub modifiers: Modifiers,
}

struct Solved {
    available: Size,
    scale: f32,
    order: Vec<u32>,
    children_of: Vec<Vec<u32>>,
    position_of: HashMap<u32, u32>,
    placed: Vec<Placed>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum Selecting {
    Field(u32),
    Window,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Place {
    node: u32,
    index: u32,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
struct Selected {
    anchor: Place,
    focus: Place,
}

#[derive(Copy, Clone, Debug)]
struct Press {
    at_ms: f64,
    x: f32,
    y: f32,
    count: u8,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum ScrollAxis {
    Vertical,
    Horizontal,
}

#[derive(Copy, Clone, Debug)]
struct ScrollbarDrag {
    node: u32,
    axis: ScrollAxis,
    /// Offset from the thumb's start (`at`) to the grab point along the track
    /// in the node's local (unscaled) coordinate space.
    grab_offset: f32,
}

#[derive(Copy, Clone, Debug)]
struct ScrollbarHit {
    node: u32,
    axis: ScrollAxis,
    on_thumb: bool,
    local_pos: f32,
    thumb_start: f32,
    thumb_len: f32,
}

struct DecodedImage {
    width: u32,
    height: u32,
    pixmap: Arc<Pixmap>,
}

#[derive(Clone, Debug)]
struct PaintedLayer {
    overlay_id: Option<u32>,
    modal: bool,
    dismiss_on_outside: bool,
    nodes: Vec<u32>,
}

struct RenderNode {
    own_box: OwnBox,
    layout: Layout,
    style: NodeStyle,
    run: Option<u32>,
    children: Vec<u32>,
    parent: Option<u32>,
    cursor: Cursor,
    focusable: bool,
    editable: bool,
    unselectable: bool,
    watched: WatchFlags,
    semantics: Option<Semantics>,
    states: A11yStates,
    scroll: (f32, f32),
    spilled: bool,
    joined: String,
    vector_paths: Vec<Arc<BezPath>>,
    spans: Vec<TextSpan>,
    decorations: Vec<RangeDecoration>,
    carets: Vec<TextCaret>,
    flow_child_ranges: Vec<(u32, u32, u32)>,
    overlay: Option<OverlaySpec>,
    overlay_seq: u64,
    /// Last reported size for `WatchFlags::SIZE` change detection.
    last_size: Option<(f32, f32)>,
    /// Last reported scroll/reach for `WatchFlags::SCROLL` change detection.
    last_scroll: Option<(f32, f32, f32, f32)>,
}

impl RenderNode {
    fn from_def(def: RenderNodeDef, run: Option<u32>, vector_paths: Vec<Arc<BezPath>>) -> Self {
        Self {
            own_box: def.own_box,
            layout: def.layout,
            style: def.style,
            run,
            children: Vec::new(),
            parent: None,
            cursor: def.cursor,
            focusable: def.focusable,
            editable: def.editable,
            unselectable: def.unselectable,
            watched: def.watched,
            semantics: def.semantics,
            states: def.states,
            scroll: (0.0, 0.0),
            spilled: false,
            joined: String::new(),
            vector_paths,
            spans: Vec::new(),
            decorations: Vec::new(),
            carets: Vec::new(),
            flow_child_ranges: Vec::new(),
            overlay: None,
            overlay_seq: 0,
            last_size: None,
            last_scroll: None,
        }
    }
}

struct LayerRender {
    order: Vec<u32>,
    rects: Vec<Rect>,
    visual_rects: Vec<Rect>,
    clips: Vec<Option<ClipRect>>,
    opacities: Vec<f32>,
    transforms: Vec<ScaleTransform>,
    scrollers: Vec<Option<u32>>,
    placed: Vec<Placed>,
    scrim: Option<Color>,
}

/// Flat retained render tree owned by the native core.
#[derive(Default)]
pub struct RenderCore {
    nodes: HashMap<u32, RenderNode>,
    root: Option<u32>,
    pub dirty: bool,
    rects: HashMap<u32, Rect>,
    design_rects: HashMap<u32, Rect>,
    transforms: HashMap<u32, ScaleTransform>,
    clips: HashMap<u32, Option<Rect>>,
    reaches: HashMap<u32, Size>,
    flow_span_rects: HashMap<u32, Vec<Rect>>,
    painted: Vec<u32>,
    painted_layers: Vec<PaintedLayer>,
    hovered: Option<u32>,
    pressed: Option<u32>,
    captured: Option<u32>,
    scrollbar_drag: Option<ScrollbarDrag>,
    hovered_scrollbar: Option<(u32, ScrollAxis)>,
    focused: Option<u32>,
    focus_visible: bool,
    last_input_was_pointer: bool,
    pointer: (f32, f32),
    inside: bool,
    last_available: Option<Size>,
    solved: Option<Solved>,
    overlay_solved: HashMap<u32, Solved>,
    retained_layout: RetainedLayout,
    layout_pending: Vec<u32>,
    layout_children_pending: Vec<u32>,
    text_dirty: Vec<u32>,
    unsolved: bool,
    metrics_dirty: bool,
    pub solves: u32,
    selection: Option<Selected>,
    selecting: Option<Selecting>,
    selected_before: Option<Option<Selected>>,
    shift: bool,
    modifiers: Modifiers,
    env: HostEnv,
    pressed_last: Option<Press>,
    reveal: bool,
    reveal_focus: bool,
    pending_events: Vec<CoreEvent>,
    draw_hover: Option<Option<u32>>,
    last_draw_stats: DrawStats,
    inspect: InspectOverlayState,
    inspect_label_runs: Vec<u32>,
    images: HashMap<u32, DecodedImage>,
    next_image_id: u32,
    svg_cache: HashMap<String, Arc<BezPath>>,
    next_overlay_seq: u64,
    prev_drawn_scrolls: HashMap<u32, (f32, f32)>,
    last_scroll_blits: Vec<ScrollBlit>,
    last_cmd_scrollers: Vec<Option<u32>>,
    render_ops_since_take: u32,
}

impl RenderCore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn root(&self) -> Option<u32> {
        self.root
    }

    pub fn hovered(&self) -> Option<u32> {
        self.hovered
    }

    pub fn pressed(&self) -> Option<u32> {
        self.pressed
    }

    pub fn focused(&self) -> Option<u32> {
        self.focused
    }

    pub fn captured(&self) -> Option<u32> {
        self.captured
    }

    pub fn bounds(&self, id: u32) -> Option<Rect> {
        self.rects.get(&id).copied()
    }

    /// Take explicit scroll-blit hints computed during the most recent `draw()`.
    pub fn take_scroll_blits(&mut self) -> Vec<ScrollBlit> {
        std::mem::take(&mut self.last_scroll_blits)
    }

    /// Take per-command scroll-container ownership tags parallel to the most
    /// recent `draw()` display list.
    pub fn take_cmd_scrollers(&mut self) -> Vec<Option<u32>> {
        std::mem::take(&mut self.last_cmd_scrollers)
    }

    /// Inspect the latest scroll-blit hints without consuming them.
    pub fn last_scroll_blits(&self) -> &[ScrollBlit] {
        &self.last_scroll_blits
    }

    /// Number of `RenderOp`s applied since the last call to `take_render_ops_count()`.
    pub fn take_render_ops_count(&mut self) -> u32 {
        std::mem::take(&mut self.render_ops_since_take)
    }

    /// Active selection `(node_id, anchor, focus)` if any.
    pub fn active_selection(&self) -> Option<(u32, u32, u32)> {
        let sel = self.selection?;
        Some((sel.focus.node, sel.anchor.index, sel.focus.index))
    }

    /// All guest-managed carets `(node_id, byte_offset)` currently set on nodes.
    pub fn active_carets(&self) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        for (&id, node) in &self.nodes {
            for c in &node.carets {
                out.push((id, c.offset));
            }
        }
        out.sort_unstable();
        out
    }

    /// Scroll state `(node_id, scroll_x, scroll_y, reach_x, reach_y)` for all
    /// currently laid-out scrollable containers with positive scroll reach.
    pub fn scrolled_nodes(&self) -> Vec<(u32, f32, f32, f32, f32)> {
        let mut out = Vec::new();
        for (&id, &reach) in &self.reaches {
            if reach.width <= 0.0 && reach.height <= 0.0 {
                continue;
            }
            if let Some(node) = self.nodes.get(&id)
                && (node.own_box.overflow_x == Overflow::Scroll
                    || node.own_box.overflow_y == Overflow::Scroll)
            {
                out.push((id, node.scroll.0, node.scroll.1, reach.width, reach.height));
            }
        }
        out.sort_unstable_by_key(|t| t.0);
        out
    }

    pub fn svg_cache_len(&self) -> usize {
        self.svg_cache.len()
    }

    pub fn images_len(&self) -> usize {
        self.images.len()
    }

    /// Whether visual state, layout, or cached metrics need a fresh pass.
    pub fn is_dirty(&self) -> bool {
        self.dirty || self.unsolved || self.metrics_dirty
    }

    /// Accumulate ancestor scale factors down to `id` (stopping at overlay
    /// layer roots and ignoring flow-child local scales, matching `commit_layer`).
    fn effective_scale(&self, id: u32) -> f32 {
        let mut scale = 1.0_f32;
        let mut cur = Some(id);
        let mut steps = 0usize;
        while let Some(nid) = cur {
            if steps > self.nodes.len() {
                break;
            }
            steps += 1;
            let Some(node) = self.nodes.get(&nid) else {
                break;
            };
            let parent_is_flow = node
                .parent
                .and_then(|p| self.nodes.get(&p))
                .is_some_and(|p| p.layout.flow().is_some());
            if !parent_is_flow {
                let s = node.own_box.scale;
                if s.is_finite() && s > 0.0 {
                    let s = s.max(0.01);
                    if (s - 1.0).abs() > 1e-4 {
                        scale *= s;
                    }
                }
            }
            if node.overlay.is_some() {
                break;
            }
            cur = node.parent;
        }
        scale
    }

    /// Flush any pending layout, box, scroll, or scale changes against the most
    /// recent viewport size so `node_metrics` and `text_metrics` observe
    /// up-to-date coordinates before the next frame draws. Preserves `self.dirty`.
    pub fn ensure_layout(&mut self, text: &mut TextEngine) -> bool {
        let Some(available) = self.last_available else {
            return false;
        };
        let scale_changed = self
            .solved
            .as_ref()
            .is_some_and(|s| s.scale != text.scale());
        if !self.unsolved && !self.metrics_dirty && !scale_changed {
            return false;
        }
        let _ = self.solve_and_commit_layers(available, text, false);
        true
    }

    /// Computed layout, visual bounds, box-model, and flex metrics for `id`.
    pub fn node_metrics(&self, id: u32) -> Option<RenderNodeMetrics> {
        let node = self.nodes.get(&id)?;
        let visual_bounds = self.rects.get(&id).copied()?;
        let design_bounds = self.design_rects.get(&id).copied().unwrap_or(visual_bounds);
        let scale = self.effective_scale(id);
        let (border_widths, corner_radii) = match &node.style {
            NodeStyle::Fill(bs) => (bs.effective_border_widths(), bs.effective_corner_radii()),
            NodeStyle::Image(ic) => (
                Edges::default(),
                ic.corner_radii
                    .unwrap_or_else(|| Corners::all(ic.corner_radius)),
            ),
            _ => (Edges::default(), Corners::default()),
        };
        let (axis, gap) = match node.layout {
            Layout::Flex(f) => (f.axis, f.gap),
            Layout::Flow(_) => (Axis::Row, 0.0),
        };
        Some(RenderNodeMetrics {
            design_bounds,
            visual_bounds,
            margin: node.own_box.margin,
            padding: node.own_box.padding,
            border_widths,
            corner_radii,
            axis,
            gap,
            scale,
        })
    }

    /// Real shaped font and first-line metrics for text/flow node `id` in `1x` DIPs.
    pub fn text_metrics(&self, id: u32, text: &TextEngine) -> Option<TextMetrics> {
        let (run, padding, _, _) = self.text_target_run(id)?;
        let mut tm = text.text_metrics(run)?;
        tm.baseline += padding.top;
        tm.first_line_x += padding.left;
        tm.first_line_y += padding.top;
        Some(tm)
    }

    pub fn env(&self) -> HostEnv {
        self.env
    }

    pub fn set_env(&mut self, env: HostEnv) -> Vec<CoreEvent> {
        if self.env == env {
            return Vec::new();
        }
        self.env = env;
        self.pending_events.push(CoreEvent::EnvChanged(env));
        self.dirty = true;
        self.take_events()
    }

    pub fn modifiers(&self) -> Modifiers {
        self.modifiers
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
        self.shift = modifiers.shift;
    }

    pub fn has_focus(&self) -> bool {
        self.focused.is_some()
    }

    pub fn last_draw_stats(&self) -> DrawStats {
        self.last_draw_stats
    }

    pub fn inspect_highlight(&self) -> Option<u32> {
        self.inspect.hovered.or(self.inspect.selected)
    }

    pub fn inspect_state(&self) -> InspectOverlayState {
        self.inspect
    }

    /// Update DevTools hover/selected highlight and measurement guide state.
    /// Returns whether the inspect overlay changed.
    pub fn set_inspect_state(&mut self, state: InspectOverlayState) -> bool {
        if self.inspect == state {
            return false;
        }
        self.inspect = state;
        self.dirty = true;
        true
    }

    /// Highlight render node `id` with a translucent DevTools box-model overlay
    /// (margin, padding, content rect, and outline) on the next paint. Returns
    /// whether the highlighted node changed.
    pub fn set_inspect_highlight(&mut self, id: Option<u32>) -> bool {
        self.set_inspect_state(InspectOverlayState {
            hovered: id,
            selected: None,
            measure: false,
        })
    }

    /// Hit-test a point in window coordinates against the last painted tree.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<u32> {
        self.hit(x, y)
    }

    /// Decode PNG, JPEG, or WebP image bytes into a retained RGBA texture handle.
    pub fn create_image(&mut self, bytes: &[u8]) -> Result<u32, String> {
        let img = image::load_from_memory(bytes).map_err(|e| format!("invalid image: {e}"))?;
        let rgba = img.to_rgba8();
        let width = rgba.width();
        let height = rgba.height();
        if width == 0 || height == 0 || width > u16::MAX as u32 || height > u16::MAX as u32 {
            return Err(format!("image dimensions out of range: {width}x{height}"));
        }
        let mut may_alpha = false;
        let mut premul = Vec::with_capacity((width * height) as usize);
        for px in rgba.pixels() {
            let [r, g, b, a] = px.0;
            if a < 255 {
                may_alpha = true;
            }
            let af = a as f32 / 255.0;
            premul.push(PremulRgba8 {
                r: (r as f32 * af + 0.5) as u8,
                g: (g as f32 * af + 0.5) as u8,
                b: (b as f32 * af + 0.5) as u8,
                a,
            });
        }
        let pixmap = Arc::new(Pixmap::from_parts_with_opacity(
            premul,
            width as u16,
            height as u16,
            may_alpha,
        ));
        let mut id = self.next_image_id.max(1);
        while self.images.contains_key(&id) {
            id = id.wrapping_add(1).max(1);
        }
        self.next_image_id = id.wrapping_add(1).max(1);
        self.images.insert(
            id,
            DecodedImage {
                width,
                height,
                pixmap,
            },
        );
        Ok(id)
    }

    /// Release a retained image handle.
    pub fn drop_image(&mut self, id: u32) {
        if self.images.remove(&id).is_some() {
            for (&nid, node) in &self.nodes {
                if let NodeStyle::Image(ic) = &node.style
                    && ic.image == id
                {
                    self.layout_pending.push(nid);
                }
            }
            self.mark_unsolved();
        }
    }

    /// Query the pixel dimensions of a retained image handle, if valid.
    pub fn image_size(&self, id: u32) -> Option<Size> {
        self.images.get(&id).map(|img| Size {
            width: img.width as f32,
            height: img.height as f32,
        })
    }

    /// Inspect a single render node's box model, layout, and interaction state.
    pub fn inspect_node(&self, id: u32) -> Option<RenderNodeInspect> {
        let node = self.nodes.get(&id)?;
        let kind = self.kind_of(id, node);
        let text = match &node.style {
            NodeStyle::Text(tc) => Some(tc.content.clone()),
            _ if node.layout.flow().is_some() => self
                .content_of(id)
                .filter(|content| !content.is_empty())
                .map(str::to_owned),
            _ => None,
        };
        Some(RenderNodeInspect {
            id,
            parent: node.parent,
            children: node.children.clone(),
            kind,
            bounds: self.rects.get(&id).copied(),
            clip: self.clips.get(&id).copied().flatten(),
            padding: node.own_box.padding,
            margin: node.own_box.margin,
            scroll: node.scroll,
            reach: self.reaches.get(&id).copied(),
            overflow_x: node.own_box.overflow_x,
            overflow_y: node.own_box.overflow_y,
            style: node.style.clone(),
            text,
            cursor: node.cursor,
            focusable: node.focusable,
            editable: node.editable,
            unselectable: node.unselectable,
            hovered: self.hovered == Some(id),
            pressed: self.pressed == Some(id),
            focused: self.focused == Some(id),
            spilled: node.spilled,
            semantics: node.semantics.clone(),
            states: node.states,
        })
    }

    /// Inspect all live nodes reachable from the root and active overlays in breadth-first order.
    pub fn inspect_tree(&self) -> Vec<RenderNodeInspect> {
        let mut order = Vec::new();
        if let Some(root) = self.root
            && self.nodes.contains_key(&root)
        {
            order.push(root);
        }
        for (ov_id, _) in self.sorted_overlays() {
            if !order.contains(&ov_id) {
                order.push(ov_id);
            }
        }
        let mut i = 0;
        while i < order.len() {
            let id = order[i];
            if let Some(node) = self.nodes.get(&id) {
                for &child in &node.children {
                    if self.nodes.contains_key(&child) {
                        order.push(child);
                    }
                }
            }
            i += 1;
        }
        order
            .into_iter()
            .filter_map(|id| self.inspect_node(id))
            .collect()
    }

    /// Clear transient interaction and inspect state (hover, press, capture,
    /// focus, selection, inspect highlight, and solve counter).
    pub fn reset_interaction(&mut self) {
        self.hovered = None;
        self.pressed = None;
        self.captured = None;
        self.scrollbar_drag = None;
        self.hovered_scrollbar = None;
        self.focused = None;
        self.selection = None;
        self.selecting = None;
        self.selected_before = None;
        self.inside = false;
        self.inspect = InspectOverlayState::default();
        self.pending_events.clear();
        self.draw_hover = None;
        self.prev_drawn_scrolls.clear();
        self.last_scroll_blits.clear();
        self.last_cmd_scrollers.clear();
        self.solves = 0;
        self.dirty = true;
    }

    pub fn pointer_pos(&self) -> (f32, f32) {
        self.pointer
    }

    /// If the last [`RenderCore::draw`] moved a different node under a
    /// stationary pointer, returns `Some(new_target)`.
    pub fn take_draw_hover(&mut self) -> Option<Option<u32>> {
        self.draw_hover.take()
    }

    /// Take watched-state notifications produced during the last `draw` or
    /// state change.
    pub fn take_events(&mut self) -> Vec<CoreEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// Apply a batch of flat render-tree mutations in order.
    pub fn apply(&mut self, ops: &[RenderOp], text: &mut TextEngine) {
        self.render_ops_since_take = self.render_ops_since_take.saturating_add(ops.len() as u32);
        for op in ops {
            self.apply_one(op, text);
        }
    }

    fn sync_node_vector_paths(&mut self, style: &NodeStyle) -> Vec<Arc<BezPath>> {
        let NodeStyle::Vector(vg) = style else {
            return Vec::new();
        };
        vg.layers
            .iter()
            .map(|layer| self.resolve_path(&layer.path))
            .collect()
    }

    fn resolve_path(&mut self, path: &PathData) -> Arc<BezPath> {
        match path {
            PathData::Svg(svg) => {
                if let Some(cached) = self.svg_cache.get(svg) {
                    return Arc::clone(cached);
                }
                let parsed = Arc::new(BezPath::from_svg(svg).unwrap_or_default());
                if self.svg_cache.len() > 2048 {
                    self.svg_cache.clear();
                }
                self.svg_cache.insert(svg.clone(), Arc::clone(&parsed));
                parsed
            }
            PathData::Commands(cmds) => {
                let mut bez = BezPath::new();
                for cmd in cmds {
                    match cmd {
                        PathCmd::MoveTo(p) => bez.move_to((p.x as f64, p.y as f64)),
                        PathCmd::LineTo(p) => bez.line_to((p.x as f64, p.y as f64)),
                        PathCmd::QuadTo(q) => {
                            bez.quad_to((q.cx as f64, q.cy as f64), (q.x as f64, q.y as f64))
                        }
                        PathCmd::CubicTo(c) => bez.curve_to(
                            (c.c1x as f64, c.c1y as f64),
                            (c.c2x as f64, c.c2y as f64),
                            (c.x as f64, c.y as f64),
                        ),
                        PathCmd::Close => bez.close_path(),
                    }
                }
                Arc::new(bez)
            }
        }
    }

    fn sorted_overlays(&self) -> Vec<(u32, OverlaySpec)> {
        let mut active: Vec<(u32, OverlaySpec, u64)> = self
            .nodes
            .iter()
            .filter_map(|(&id, node)| {
                let spec = node.overlay?;
                Some((id, spec, node.overlay_seq))
            })
            .collect();
        active.sort_by_key(|&(_, spec, seq)| (spec.tier, seq));
        active.into_iter().map(|(id, spec, _)| (id, spec)).collect()
    }

    fn apply_one(&mut self, op: &RenderOp, text: &mut TextEngine) {
        match op {
            RenderOp::Create(CreateOp { id, def }) => {
                // Replacing an existing id frees its previous text run first.
                if let Some(old) = self.nodes.remove(id)
                    && let Some(run) = old.run
                {
                    text.release_run(run);
                }
                let vector_paths = self.sync_node_vector_paths(&def.style);
                let run = match &def.style {
                    NodeStyle::Text(tc) => Some(text.register_run(&tc.content, &tc.style)),
                    NodeStyle::Nothing
                    | NodeStyle::Fill(_)
                    | NodeStyle::Vector(_)
                    | NodeStyle::Image(_) => None,
                };
                self.nodes
                    .insert(*id, RenderNode::from_def(def.clone(), run, vector_paths));
                self.layout_pending.push(*id);
                self.layout_children_pending.push(*id);
                self.mark_unsolved();
            }
            RenderOp::Remove(id) => {
                let flow_parent = self.flow_above(*id);
                if let Some(node) = self.nodes.remove(id) {
                    if let Some(run) = node.run {
                        text.release_run(run);
                    }
                    // Detach from parent's child list if still referenced.
                    if let Some(parent_id) = node.parent
                        && let Some(parent) = self.nodes.get_mut(&parent_id)
                    {
                        parent.children.retain(|c| c != id);
                        self.layout_children_pending.push(parent_id);
                    }
                    // Clear parent pointers on former children.
                    for child in node.children {
                        if let Some(c) = self.nodes.get_mut(&child)
                            && c.parent == Some(*id)
                        {
                            c.parent = None;
                        }
                    }
                    if self.root == Some(*id) {
                        self.root = None;
                    }
                    self.rects.remove(id);
                    self.design_rects.remove(id);
                    self.transforms.remove(id);
                    self.clips.remove(id);
                    self.reaches.remove(id);
                    self.flow_span_rects.remove(id);
                    self.overlay_solved.remove(id);
                    self.retained_layout.remove(*id);
                    self.forget_node(*id);
                    if let Some(container) = flow_parent {
                        self.reflow(container, text);
                        self.layout_pending.push(container);
                        self.text_dirty.push(container);
                    }
                    self.mark_unsolved();
                }
            }
            RenderOp::SetRoot(id) => {
                if self.root != *id {
                    self.root = *id;
                    self.mark_unsolved();
                }
            }
            RenderOp::SetChildren(ChildrenOp { parent, children }) => {
                let Some(old_children) = self
                    .nodes
                    .get_mut(parent)
                    .map(|p| std::mem::replace(&mut p.children, children.clone()))
                else {
                    return;
                };
                for old in old_children {
                    if let Some(node) = self.nodes.get_mut(&old)
                        && node.parent == Some(*parent)
                    {
                        node.parent = None;
                    }
                }
                // The parents a child was taken from, whose lines may have
                // held its text.
                let mut left: Vec<u32> = Vec::new();
                for &child in children {
                    // If the child belonged to another parent, detach it there.
                    let prev_parent = self.nodes.get(&child).and_then(|n| n.parent);
                    if let Some(pp) = prev_parent
                        && pp != *parent
                        && let Some(old_p) = self.nodes.get_mut(&pp)
                    {
                        old_p.children.retain(|c| *c != child);
                        self.layout_children_pending.push(pp);
                        left.push(pp);
                    }
                    if let Some(node) = self.nodes.get_mut(&child) {
                        node.parent = Some(*parent);
                    }
                }
                left.dedup();
                for old_parent in left {
                    if let Some(container) = self.lines_of(old_parent) {
                        self.reflow_lines(container, text);
                    }
                }
                // What is inline is shaped with the flow container whose
                // lines it is in, and everything else by itself.
                self.settle_children(*parent, text);
                self.layout_children_pending.push(*parent);
                self.mark_unsolved();
            }
            RenderOp::SetBox(BoxOp { id, own_box }) => {
                if let Some(node) = self.nodes.get_mut(id)
                    && node.own_box != *own_box
                {
                    let only_scale_changed = node.own_box.scale != own_box.scale && {
                        let mut prev = node.own_box;
                        prev.scale = own_box.scale;
                        prev == *own_box
                    };
                    node.own_box = *own_box;
                    if only_scale_changed {
                        self.metrics_dirty = true;
                        self.dirty = true;
                    } else {
                        self.layout_pending.push(*id);
                        self.mark_unsolved();
                    }
                }
            }
            RenderOp::SetLayout(LayoutOp { id, layout }) => {
                let was_flow = self
                    .nodes
                    .get(id)
                    .is_some_and(|n| n.layout.flow().is_some());
                let now_flow = layout.flow().is_some();
                if let Some(node) = self.nodes.get_mut(id) {
                    if node.layout == *layout {
                        return;
                    }
                    node.layout = *layout;
                } else {
                    return;
                }
                if now_flow {
                    // Its children are text in lines: its own lines, or as
                    // a span those of the flow container above it.
                    self.settle_children(*id, text);
                } else if was_flow {
                    if let Some(node) = self.nodes.get_mut(id) {
                        if let Some(run) = node.run.take() {
                            text.release_run(run);
                        }
                        node.joined.clear();
                        node.flow_child_ranges.clear();
                    }
                    // Its children are items now, each shaped by itself.
                    self.settle_children(*id, text);
                    // It was a span if its parent is a flow container, and
                    // its text leaves that container's lines.
                    if let Some(container) = self.flow_above(*id) {
                        self.reflow_lines(container, text);
                    }
                }
                self.layout_pending.push(*id);
                self.layout_children_pending.push(*id);
                self.text_dirty.push(*id);
                self.mark_unsolved();
            }
            RenderOp::SetStyle(StyleOp { id, style }) => {
                let flow_parent = self.flow_above(*id);
                let unchanged = self.nodes.get(id).is_some_and(|n| n.style == *style);
                if unchanged {
                    return;
                }
                let vector_paths = self.sync_node_vector_paths(style);
                let Some(node) = self.nodes.get_mut(id) else {
                    return;
                };
                let prev_was_text = matches!(node.style, NodeStyle::Text(_));
                let size_changed = match (&node.style, style) {
                    (NodeStyle::Vector(old), NodeStyle::Vector(new)) => {
                        old.view_box != new.view_box
                    }
                    (NodeStyle::Image(old), NodeStyle::Image(new)) => old.image != new.image,
                    (NodeStyle::Vector(_) | NodeStyle::Image(_), _)
                    | (_, NodeStyle::Vector(_) | NodeStyle::Image(_)) => true,
                    _ => false,
                };
                node.style = style.clone();
                node.vector_paths = vector_paths;
                if flow_parent.is_none() {
                    match &node.style {
                        NodeStyle::Text(tc) => {
                            if let Some(run) = node.run {
                                if node.spans.is_empty() {
                                    text.update_run(run, &tc.content, &tc.style);
                                } else {
                                    text.update_run_with_spans(
                                        run,
                                        &tc.content,
                                        &tc.style,
                                        &node.spans,
                                    );
                                }
                            } else {
                                node.run = Some(if node.spans.is_empty() {
                                    text.register_run(&tc.content, &tc.style)
                                } else {
                                    text.register_run_with_spans(&tc.content, &tc.style, &node.spans)
                                });
                            }
                            self.layout_pending.push(*id);
                            self.text_dirty.push(*id);
                            self.mark_unsolved();
                        }
                        NodeStyle::Nothing
                        | NodeStyle::Fill(_)
                        | NodeStyle::Vector(_)
                        | NodeStyle::Image(_) => {
                            // A node that was text gives up its run. A flow
                            // container's run is its children's text, and
                            // stays whatever the container's own fill is.
                            if prev_was_text
                                && let Some(run) = node.run.take()
                            {
                                text.release_run(run);
                            }
                            if prev_was_text || size_changed {
                                self.layout_pending.push(*id);
                                self.mark_unsolved();
                            } else {
                                // Pure fill/visual style change needs repaint only.
                                self.dirty = true;
                            }
                        }
                    }
                } else if !prev_was_text && !matches!(node.style, NodeStyle::Text(_)) {
                    // A span's fill: the lines it is in stay as they are.
                    self.dirty = true;
                } else if let Some(container) = flow_parent {
                    self.reflow_lines(container, text);
                    self.mark_unsolved();
                }
                self.keep_selection_in_text();
            }
            RenderOp::SetContent(ContentOp { id, content }) => {
                let flow_parent = self.flow_above(*id);
                let Some(node) = self.nodes.get_mut(id) else {
                    return;
                };
                if let NodeStyle::Text(tc) = &mut node.style {
                    if tc.content == *content {
                        return;
                    }
                    tc.content = content.clone();
                    if flow_parent.is_none() {
                        if let Some(run) = node.run {
                            if node.spans.is_empty() {
                                text.update_run(run, &tc.content, &tc.style);
                            } else {
                                text.update_run_with_spans(
                                    run,
                                    &tc.content,
                                    &tc.style,
                                    &node.spans,
                                );
                            }
                        } else {
                            node.run = Some(if node.spans.is_empty() {
                                text.register_run(&tc.content, &tc.style)
                            } else {
                                text.register_run_with_spans(&tc.content, &tc.style, &node.spans)
                            });
                        }
                    }
                } else {
                    return;
                }
                if let Some(container) = flow_parent {
                    self.reflow(container, text);
                    self.layout_pending.push(container);
                    self.text_dirty.push(container);
                } else {
                    self.layout_pending.push(*id);
                    self.text_dirty.push(*id);
                }
                self.keep_selection_in_text();
                self.mark_unsolved();
            }
            RenderOp::SetTextStyle(TextStyleOp { id, style }) => {
                let flow_parent = self.flow_above(*id);
                let Some(node) = self.nodes.get_mut(id) else {
                    return;
                };
                if let NodeStyle::Text(tc) = &mut node.style {
                    if tc.style == *style {
                        return;
                    }
                    tc.style = style.clone();
                    if flow_parent.is_none() {
                        if let Some(run) = node.run {
                            if node.spans.is_empty() {
                                text.update_run(run, &tc.content, &tc.style);
                            } else {
                                text.update_run_with_spans(
                                    run,
                                    &tc.content,
                                    &tc.style,
                                    &node.spans,
                                );
                            }
                        } else {
                            node.run = Some(if node.spans.is_empty() {
                                text.register_run(&tc.content, &tc.style)
                            } else {
                                text.register_run_with_spans(&tc.content, &tc.style, &node.spans)
                            });
                        }
                    }
                } else {
                    return;
                }
                if let Some(container) = flow_parent {
                    self.reflow(container, text);
                    self.layout_pending.push(container);
                    self.text_dirty.push(container);
                } else {
                    self.layout_pending.push(*id);
                    self.text_dirty.push(*id);
                }
                self.mark_unsolved();
            }
            RenderOp::SetCursor(CursorOp { id, cursor }) => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.cursor = *cursor;
                }
            }
            RenderOp::SetInteraction(InteractionOp {
                id,
                focusable,
                editable,
                unselectable,
            }) => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.focusable = *focusable;
                    node.editable = *editable;
                    node.unselectable = *unselectable;
                }
            }
            RenderOp::SetWatched(WatchedOp { id, watched }) => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.watched = *watched;
                    if !watched.contains(WatchFlags::SIZE) {
                        node.last_size = None;
                    }
                    if !watched.contains(WatchFlags::SCROLL) {
                        node.last_scroll = None;
                    }
                }
            }
            RenderOp::SetSemantics(SemanticsOp { id, semantics }) => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.semantics = semantics.clone();
                }
            }
            RenderOp::SetStates(StatesOp { id, states }) => {
                if let Some(node) = self.nodes.get_mut(id) {
                    node.states = *states;
                }
            }
            RenderOp::SetOverlay(OverlayOp { id, overlay }) => {
                let seq = if overlay.is_some() {
                    self.next_overlay_seq += 1;
                    self.next_overlay_seq
                } else {
                    0
                };
                if let Some(node) = self.nodes.get_mut(id)
                    && node.overlay != *overlay
                {
                    node.overlay = *overlay;
                    node.overlay_seq = seq;
                    self.mark_unsolved();
                }
            }
            RenderOp::SetTextSpans(TextSpansOp { id, spans }) => {
                let flow_parent = self.flow_above(*id);
                let Some(node) = self.nodes.get_mut(id) else {
                    return;
                };
                if node.spans == *spans {
                    return;
                }
                node.spans = spans.clone();
                if let Some(container) = flow_parent {
                    self.reflow(container, text);
                    self.layout_pending.push(container);
                    self.text_dirty.push(container);
                    self.mark_unsolved();
                } else if node.layout.flow().is_some() {
                    self.reflow(*id, text);
                    self.layout_pending.push(*id);
                    self.text_dirty.push(*id);
                    self.mark_unsolved();
                } else if let Some(run) = node.run {
                    text.set_run_spans(run, spans);
                    self.text_dirty.push(*id);
                    self.mark_unsolved();
                }
            }
            RenderOp::SetTextDecorations(TextDecorationsOp { id, decorations }) => {
                if let Some(node) = self.nodes.get_mut(id)
                    && node.decorations != *decorations
                {
                    node.decorations = decorations.clone();
                    self.dirty = true;
                }
            }
            RenderOp::SetTextCarets(TextCaretsOp { id, carets }) => {
                if let Some(node) = self.nodes.get_mut(id)
                    && node.carets != *carets
                {
                    node.carets = carets.clone();
                    self.dirty = true;
                }
            }
        }
    }

    fn mark_unsolved(&mut self) {
        self.unsolved = true;
        self.metrics_dirty = true;
        self.dirty = true;
    }

    /// What kind of node `id` is, for the inspector: `node_kind_label`, with
    /// a flow container inside a flow container named a span.
    fn kind_of(&self, id: u32, node: &RenderNode) -> &'static str {
        match node_kind_label(node) {
            "flow" if self.flow_above(id).is_some() => "span",
            kind => kind,
        }
    }

    /// The flow container whose lines `id` is part of: the outermost of the
    /// flow containers above it that have nothing else between them and it.
    /// `None` for a node whose parent is not a flow container.
    ///
    /// A flow container inside another is a span, and its text is part of
    /// the lines of the outermost.
    fn flow_above(&self, id: u32) -> Option<u32> {
        let mut found = None;
        let mut at = self.nodes.get(&id)?.parent;
        // A node is its own ancestor only in a tree that is wrong, and the
        // count keeps this from going round one for ever.
        for _ in 0..=self.nodes.len() {
            let Some(node) = at.and_then(|above| self.nodes.get(&above)) else {
                break;
            };
            if node.layout.flow().is_none() {
                break;
            }
            found = at;
            at = node.parent;
        }
        found
    }

    /// The node that lays out the lines `id`'s children are part of, if
    /// they are part of any: the flow container above `id` when it is a
    /// span, and `id` itself when it is a flow container with none above.
    fn lines_of(&self, id: u32) -> Option<u32> {
        self.nodes.get(&id)?.layout.flow()?;
        Some(self.flow_above(id).unwrap_or(id))
    }

    /// Walk what is inline beneath `parent` in the order of the tree, to
    /// `depth` spans down. A text adds its string to `joined`. A span adds
    /// the strings of what it holds. `ranges` gets where each begins and
    /// ends in `joined`, a span before what it holds. `shaped_alone` gets
    /// each node that still has a run from when it was not inline.
    fn gather_inline(
        &self,
        parent: u32,
        depth: usize,
        joined: &mut String,
        ranges: &mut Vec<(u32, u32, u32)>,
        shaped_alone: &mut Vec<u32>,
    ) {
        let Some(node) = self.nodes.get(&parent) else {
            return;
        };
        for &child in &node.children {
            let Some(child_node) = self.nodes.get(&child) else {
                continue;
            };
            let start = joined.len() as u32;
            if let NodeStyle::Text(tc) = &child_node.style {
                joined.push_str(&tc.content);
                ranges.push((child, start, joined.len() as u32));
            } else if child_node.layout.flow().is_some() && depth < self.nodes.len() {
                let at = ranges.len();
                ranges.push((child, start, start));
                self.gather_inline(child, depth + 1, joined, ranges, shaped_alone);
                ranges[at].2 = joined.len() as u32;
            } else {
                // A box in a line, which is not shown yet.
                continue;
            }
            if child_node.run.is_some() || !child_node.flow_child_ranges.is_empty() {
                shaped_alone.push(child);
            }
        }
    }

    /// Shape a flow container's text again: the strings of its text
    /// children and of the texts in its spans, joined in the order of the
    /// tree, each in its own style. `container` is one that lays out lines
    /// of its own.
    fn reflow(&mut self, container: u32, text: &mut TextEngine) {
        let Some((flow, existing_run, container_spans)) =
            self.nodes.get(&container).and_then(|n| {
                let flow = n.layout.flow()?;
                Some((flow, n.run, n.spans.clone()))
            })
        else {
            return;
        };
        let mut ranges: Vec<(u32, u32, u32)> = Vec::new();
        let mut shaped_alone: Vec<u32> = Vec::new();
        let mut joined = String::new();
        self.gather_inline(container, 0, &mut joined, &mut ranges, &mut shaped_alone);
        // An inline node is shaped with the container, so the run it had
        // when it was laid out by itself goes.
        for id in shaped_alone {
            if let Some(node) = self.nodes.get_mut(&id) {
                if let Some(run) = node.run.take() {
                    text.release_run(run);
                }
                node.joined.clear();
                node.flow_child_ranges.clear();
            }
        }
        let mut parts: Vec<(&str, &TextStyle)> = Vec::new();
        let mut all_spans = container_spans;
        for &(id, start, _) in &ranges {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            if let NodeStyle::Text(tc) = &node.style {
                parts.push((tc.content.as_str(), &tc.style));
                for span in &node.spans {
                    all_spans.push(TextSpan {
                        start: start + span.start,
                        end: start + span.end,
                        ..span.clone()
                    });
                }
            }
        }
        let new_run = if parts.is_empty() {
            if let Some(run) = existing_run {
                text.release_run(run);
            }
            None
        } else if let Some(run) = existing_run {
            if all_spans.is_empty() {
                text.update_parts(run, &parts, &flow);
            } else {
                text.update_parts_with_spans(run, &parts, &flow, &all_spans);
            }
            Some(run)
        } else if all_spans.is_empty() {
            Some(text.register_parts(&parts, &flow))
        } else {
            Some(text.register_parts_with_spans(&parts, &flow, &all_spans))
        };
        if let Some(node) = self.nodes.get_mut(&container) {
            node.run = new_run;
            node.joined = joined;
            node.flow_child_ranges = ranges;
        }
    }

    /// [`Self::reflow`], and have the layout measure the container again.
    fn reflow_lines(&mut self, container: u32, text: &mut TextEngine) {
        self.reflow(container, text);
        self.layout_pending.push(container);
        self.text_dirty.push(container);
    }

    /// Shape `id` for a place that is not inside a flow container. A text
    /// there has a run of its own, and a flow container there lays out
    /// lines of its own. A node that was inline has neither yet.
    fn shape_alone(&mut self, id: u32, text: &mut TextEngine) {
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        if node.run.is_some() {
            return;
        }
        if let NodeStyle::Text(tc) = &node.style {
            node.run = Some(if node.spans.is_empty() {
                text.register_run(&tc.content, &tc.style)
            } else {
                text.register_run_with_spans(&tc.content, &tc.style, &node.spans)
            });
            self.layout_pending.push(id);
            self.text_dirty.push(id);
        } else if node.layout.flow().is_some() && !node.children.is_empty() {
            self.reflow_lines(id, text);
        }
    }

    /// Shape again the text that depends on which children `id` has. In a
    /// flow container or a span they are part of the lines of the
    /// outermost flow container. Anywhere else each is shaped by itself.
    fn settle_children(&mut self, id: u32, text: &mut TextEngine) {
        if let Some(container) = self.lines_of(id) {
            self.reflow_lines(container, text);
            return;
        }
        let children = self
            .nodes
            .get(&id)
            .map(|node| node.children.clone())
            .unwrap_or_default();
        for child in children {
            self.shape_alone(child, text);
        }
    }

    fn forget_node(&mut self, gone: u32) {
        if self.hovered == Some(gone) {
            self.set_hover(None);
        }
        if self.pressed == Some(gone) {
            self.set_press(None);
        }
        if self.captured == Some(gone) {
            self.captured = None;
        }
        if self.scrollbar_drag.is_some_and(|d| d.node == gone) {
            self.scrollbar_drag = None;
        }
        if self.hovered_scrollbar.is_some_and(|(n, _)| n == gone) {
            self.hovered_scrollbar = None;
        }
        if self.focused == Some(gone) {
            self.set_focus_state(None, false, false);
        }
        if self
            .selection
            .is_some_and(|s| s.anchor.node == gone || s.focus.node == gone)
        {
            self.selection = None;
            self.selecting = None;
        }
    }

    fn layout_content(node: &RenderNode, images: &HashMap<u32, DecodedImage>) -> Content {
        if let Some(run) = node.run {
            Content::Text(run)
        } else {
            match &node.style {
                NodeStyle::Vector(vg) => Content::Intrinsic(Size {
                    width: vg.view_box.width.max(0.0),
                    height: vg.view_box.height.max(0.0),
                }),
                NodeStyle::Image(ic) => Content::Intrinsic(images.get(&ic.image).map_or(
                    Size {
                        width: 0.0,
                        height: 0.0,
                    },
                    |im| Size {
                        width: im.width as f32,
                        height: im.height as f32,
                    },
                )),
                _ => match node.layout {
                    Layout::Flex(flex) => Content::Box(flex),
                    Layout::Flow(_) => Content::Box(Flex::default()),
                },
            }
        }
    }

    fn flush_retained_layout(&mut self) {
        if self.layout_pending.is_empty()
            && self.layout_children_pending.is_empty()
            && self.text_dirty.is_empty()
        {
            return;
        }
        self.layout_pending.sort_unstable();
        self.layout_pending.dedup();
        for id in self.layout_pending.drain(..) {
            if let Some(node) = self.nodes.get(&id) {
                let content = Self::layout_content(node, &self.images);
                self.retained_layout.upsert(id, &node.own_box, content);
            }
        }
        self.layout_children_pending.sort_unstable();
        self.layout_children_pending.dedup();
        for parent_id in self.layout_children_pending.drain(..) {
            if let Some(parent) = self.nodes.get(&parent_id) {
                if parent.layout.flow().is_some() {
                    self.retained_layout.set_children(parent_id, &[]);
                } else {
                    let live: Vec<u32> = parent
                        .children
                        .iter()
                        .copied()
                        .filter(|c| self.nodes.contains_key(c))
                        .collect();
                    self.retained_layout.set_children(parent_id, &live);
                }
            }
        }
        self.text_dirty.sort_unstable();
        self.text_dirty.dedup();
        for id in self.text_dirty.drain(..) {
            self.retained_layout.mark_dirty(id);
        }
    }

    fn collect_subtree_topology(
        &self,
        root: u32,
    ) -> (Vec<u32>, Vec<Vec<u32>>, HashMap<u32, u32>) {
        let mut order: Vec<u32> = vec![root];
        let mut children_of: Vec<Vec<u32>> = Vec::new();
        let mut i = 0;
        while i < order.len() {
            let id = order[i];
            let node = &self.nodes[&id];
            // A flow container shapes its text children jointly, so layout
            // treats the flow container itself as a text leaf.
            let children: Vec<u32> = if node.layout.flow().is_some() {
                Vec::new()
            } else {
                node.children
                    .iter()
                    .copied()
                    .filter(|c| self.nodes.contains_key(c))
                    .collect()
            };
            order.extend(children.iter().copied());
            children_of.push(children);
            i += 1;
        }
        let mut position_of: HashMap<u32, u32> = HashMap::with_capacity(order.len());
        for (idx, &id) in order.iter().enumerate() {
            position_of.insert(id, idx as u32);
        }
        (order, children_of, position_of)
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_layer(
        &mut self,
        order: &[u32],
        children_of: &[Vec<u32>],
        position_of: &HashMap<u32, u32>,
        placed: &[Placed],
        text: &mut TextEngine,
        size_changes: &mut Vec<NodeSize>,
        scroll_changes: &mut Vec<NodeScroll>,
        next_drawn_scrolls: &mut Option<HashMap<u32, (f32, f32)>>,
        scroll_blits: &mut Vec<ScrollBlit>,
        can_blit: bool,
    ) -> (
        Vec<Rect>,
        Vec<Rect>,
        Vec<Option<ClipRect>>,
        Vec<f32>,
        Vec<ScaleTransform>,
        Vec<Option<u32>>,
    ) {
        let scale = text.scale().max(0.25);
        let mut parent_of = vec![usize::MAX; order.len()];
        for (idx, children) in children_of.iter().enumerate() {
            for child in children {
                parent_of[position_of[child] as usize] = idx;
            }
        }
        let mut passed_down: Vec<((f32, f32), Option<ClipRect>, f32, ScaleTransform, Option<u32>)> =
            Vec::with_capacity(order.len());
        let mut design_rects: Vec<Rect> = Vec::with_capacity(order.len());
        let mut visual_rects: Vec<Rect> = Vec::with_capacity(order.len());
        let mut clips: Vec<Option<ClipRect>> = Vec::with_capacity(order.len());
        let mut opacities: Vec<f32> = Vec::with_capacity(order.len());
        let mut transforms: Vec<ScaleTransform> = Vec::with_capacity(order.len());
        let mut scrollers: Vec<Option<u32>> = Vec::with_capacity(order.len());

        for (idx, &id) in order.iter().enumerate() {
            let (shift, clip, parent_opacity, parent_xf, parent_scroller) = match parent_of[idx] {
                usize::MAX => ((0.0, 0.0), None, 1.0, ScaleTransform::identity(), None),
                p => passed_down[p],
            };
            let Placed {
                rect: solved,
                reach,
            } = placed[idx];
            let rect = Rect {
                x: solved.x - shift.0,
                y: solved.y - shift.1,
                ..solved
            };
            let spills = children_of[idx]
                .iter()
                .any(|child| !contains(solved, placed[position_of[child] as usize].rect));
            let node = self.nodes.get_mut(&id).expect("live node");
            let (over_x, over_y) = (node.own_box.overflow_x, node.own_box.overflow_y);
            let expects_more = over_x != Overflow::Clip || over_y != Overflow::Clip;
            if spills && !expects_more && !node.spilled {
                log::warn!(
                    "content does not fit in render node {id} ({}x{}), and is cut off",
                    solved.width,
                    solved.height,
                );
            }
            node.spilled = spills && !expects_more;
            node.scroll = (
                within(node.scroll.0, reach.width, over_x),
                within(node.scroll.1, reach.height, over_y),
            );
            if node.watched.contains(WatchFlags::SIZE) {
                let sz = (solved.width, solved.height);
                if node.last_size != Some(sz) {
                    node.last_size = Some(sz);
                    size_changes.push(NodeSize {
                        id,
                        width: solved.width,
                        height: solved.height,
                    });
                }
            }
            if node.watched.contains(WatchFlags::SCROLL) {
                let sc = (node.scroll.0, node.scroll.1, reach.width, reach.height);
                if node.last_scroll != Some(sc) {
                    node.last_scroll = Some(sc);
                    scroll_changes.push(NodeScroll {
                        id,
                        scroll_x: node.scroll.0,
                        scroll_y: node.scroll.1,
                        reach_x: reach.width,
                        reach_y: reach.height,
                    });
                }
            }

            let node_opacity = match &node.style {
                NodeStyle::Fill(style) => style.opacity.clamp(0.0, 1.0),
                NodeStyle::Vector(vg) => vg.opacity.clamp(0.0, 1.0),
                NodeStyle::Image(ic) => ic.opacity.clamp(0.0, 1.0),
                _ => 1.0,
            };
            let effective_opacity = (parent_opacity * node_opacity).clamp(0.0, 1.0);
            let node_xf = parent_xf.compose_local(rect.x, rect.y, node.own_box.scale);
            let visual_rect = node_xf.map_rect(rect);

            // Quantize painted scroll shift to physical pixels so fractional
            // HiDPI trackpad deltas (e.g. `.5` at 2x Retina) align with exact
            // integer physical-pixel shifts for crisp text and scroll-blitting.
            let eff_scroll = (
                (node.scroll.0 * scale).round() / scale,
                (node.scroll.1 * scale).round() / scale,
            );
            let inner_shift = (shift.0 + eff_scroll.0, shift.1 + eff_scroll.1);
            let (bw, inner_radii) = match &node.style {
                NodeStyle::Fill(style) => {
                    let widths = style.effective_border_widths();
                    let colors = style.effective_border_colors();
                    let active = Edges {
                        top: if colors.top.is_some() { widths.top.max(0.0) } else { 0.0 },
                        right: if colors.right.is_some() { widths.right.max(0.0) } else { 0.0 },
                        bottom: if colors.bottom.is_some() { widths.bottom.max(0.0) } else { 0.0 },
                        left: if colors.left.is_some() { widths.left.max(0.0) } else { 0.0 },
                    };
                    let radii = style.effective_corner_radii().inset_by(active);
                    (active, radii)
                }
                _ => (Edges::default(), Corners::default()),
            };
            let inside = Rect {
                x: rect.x + bw.left,
                y: rect.y + bw.top,
                width: (rect.width - bw.left - bw.right).max(0.0),
                height: (rect.height - bw.top - bw.bottom).max(0.0),
            };
            let visual_inside = node_xf.map_clip(ClipRect {
                rect: inside,
                radii: inner_radii,
            });
            let inner_clip = cut_clip(clip, visual_inside, expects_more || spills);
            if let Some(drawn_scrolls) = next_drawn_scrolls.as_mut()
                && (over_x == Overflow::Scroll || over_y == Overflow::Scroll)
            {
                drawn_scrolls.insert(id, eff_scroll);
                if can_blit
                    && node_xf.is_identity()
                    && over_y == Overflow::Scroll
                    && reach.height > 0.0
                    && let Some(&(prev_ex, prev_ey)) = self.prev_drawn_scrolls.get(&id)
                    && (eff_scroll.0 - prev_ex).abs() < 1e-4
                    && (eff_scroll.1 - prev_ey).abs() > 1e-4
                    && let Some(ic) = inner_clip
                    && ic.radii.is_zero()
                    && ic.rect.width >= 16.0
                    && ic.rect.height >= 16.0
                {
                    scroll_blits.push(ScrollBlit {
                        node_id: id,
                        clip: ic.rect,
                        dx: 0.0,
                        dy: prev_ey - eff_scroll.1,
                    });
                }
            }
            let child_scroller = if over_y == Overflow::Scroll && reach.height > 0.0 {
                Some(id)
            } else {
                parent_scroller
            };
            passed_down.push((
                inner_shift,
                inner_clip,
                effective_opacity,
                node_xf,
                child_scroller,
            ));
            design_rects.push(rect);
            visual_rects.push(visual_rect);
            clips.push(clip);
            opacities.push(effective_opacity);
            transforms.push(node_xf);
            scrollers.push(parent_scroller);
        }

        for (idx, &id) in order.iter().enumerate() {
            let drect = design_rects[idx];
            let vrect = visual_rects[idx];
            let xf = transforms[idx];
            let clip_rect = clips[idx].map(|c| c.rect);
            self.design_rects.insert(id, drect);
            self.transforms.insert(id, xf);
            self.rects.insert(id, vrect);
            self.clips.insert(id, clip_rect);
            self.reaches.insert(id, placed[idx].reach);

            let (run, flow_ranges, padding) = {
                let node = &self.nodes[&id];
                (node.run, node.flow_child_ranges.clone(), node.own_box.padding)
            };
            if let Some(run) = run
                && !flow_ranges.is_empty()
            {
                let content_w = (drect.width - padding.left - padding.right).max(0.0);
                text.prepare_ellipsis(run, content_w);
                let tx = drect.x + padding.left;
                let ty = drect.y + padding.top;
                for (child_id, start, end) in flow_ranges {
                    let design_spans: Vec<Rect> = text
                        .selection(run, start, end)
                        .into_iter()
                        .map(|r| Rect {
                            x: r.x + tx,
                            y: r.y + ty,
                            ..r
                        })
                        .collect();
                    let span_rects: Vec<Rect> =
                        design_spans.iter().map(|&r| xf.map_rect(r)).collect();
                    let design_union = union_rects(&design_spans).unwrap_or(Rect {
                        x: tx,
                        y: ty,
                        width: 0.0,
                        height: 0.0,
                    });
                    let union = union_rects(&span_rects).unwrap_or_else(|| xf.map_rect(design_union));
                    self.design_rects.insert(child_id, design_union);
                    self.transforms.insert(child_id, xf);
                    self.rects.insert(child_id, union);
                    self.clips.insert(child_id, clip_rect);
                    self.flow_span_rects.insert(child_id, span_rects);
                }
            }
        }
        (design_rects, visual_rects, clips, opacities, transforms, scrollers)
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_layer_commands(
        &self,
        order: &[u32],
        rects: &[Rect],
        visual_rects: &[Rect],
        clips: &[Option<ClipRect>],
        opacities: &[f32],
        transforms: &[ScaleTransform],
        scrollers: &[Option<u32>],
        placed: &[Placed],
        selected: &[(u32, u32, u32, Option<u32>)],
        text: &mut TextEngine,
        commands: &mut Vec<Command>,
        cmd_scrollers: &mut Vec<Option<u32>>,
        visible_nodes: &mut u32,
    ) {
        let mut open_clip: Option<ClipRect> = None;
        let mut open_xf = ScaleTransform::identity();
        for (idx, &id) in order.iter().enumerate() {
            let (rect, vrect, clip, opacity, xf) = (
                rects[idx],
                visual_rects[idx],
                clips[idx],
                opacities[idx],
                transforms[idx],
            );
            if opacity <= 0.0 {
                continue;
            }
            let node = &self.nodes[&id];
            // Keep zero-width empty editable text nodes eligible for painting so
            // their caret quad is not culled inside `Overflow::Hidden` containers.
            let cull_rect = if node.editable || !node.carets.is_empty() {
                Rect {
                    x: vrect.x,
                    y: vrect.y,
                    width: vrect.width.max(CARET_WIDTH * xf.scale),
                    height: vrect.height.max(xf.scale),
                }
            } else {
                vrect
            };
            if clip.is_some_and(|c| !overlaps(c.rect, cull_rect)) {
                continue;
            }
            *visible_nodes += 1;
            let mut drawn: Vec<Command> = Vec::new();
            match &node.style {
                NodeStyle::Fill(style) => {
                    drawn.push(Command::Quad(Quad {
                        bounds: rect,
                        background: style.background,
                        border_color: style.border_color,
                        border_colors: style.border_colors,
                        border_width: style.border_width,
                        border_widths: style.border_widths,
                        corner_radius: style.corner_radius,
                        corner_radii: style.corner_radii,
                        opacity,
                        shadow: style.shadow,
                        outline: style.outline,
                    }));
                }
                NodeStyle::Vector(vg) => {
                    let bounds = content_rect(rect, node.own_box.padding);
                    let layers = vg
                        .layers
                        .iter()
                        .zip(node.vector_paths.iter())
                        .map(|(l, path)| PaintedVectorLayer {
                            path: Arc::clone(path),
                            fill: l.fill,
                            stroke: l.stroke,
                            fill_rule: l.fill_rule,
                        })
                        .collect();
                    drawn.push(Command::Vector(VectorCmd {
                        bounds,
                        view_box: vg.view_box,
                        color: vg.color,
                        opacity,
                        layers,
                    }));
                }
                NodeStyle::Image(ic) => {
                    if let Some(im) = self.images.get(&ic.image) {
                        drawn.push(Command::Image(ImageCmd {
                            image: ic.image,
                            pixmap: Arc::clone(&im.pixmap),
                            bounds: content_rect(rect, node.own_box.padding),
                            fit: ic.fit,
                            opacity,
                            corner_radius: ic.corner_radius,
                            corner_radii: ic.corner_radii,
                        }));
                    }
                }
                NodeStyle::Nothing | NodeStyle::Text(_) => {}
            }
            match node.run {
                Some(run) => {
                    let (x, y) = (
                        rect.x + node.own_box.padding.left,
                        rect.y + node.own_box.padding.top,
                    );
                    let content_w =
                        (rect.width - node.own_box.padding.left - node.own_box.padding.right)
                            .max(0.0);
                    text.prepare_ellipsis(run, content_w);
                    let placed_rect = |r: Rect| Rect {
                        x: r.x + x,
                        y: r.y + y,
                        ..r
                    };
                    // A span's fill and outline, for each line it is on.
                    for &(inline, start, end) in &node.flow_child_ranges {
                        let Some(NodeStyle::Fill(style)) =
                            self.nodes.get(&inline).map(|span| &span.style)
                        else {
                            continue;
                        };
                        for r in text.glyph_boxes(run, start, end) {
                            drawn.push(Command::Quad(Quad {
                                bounds: placed_rect(r),
                                background: style.background,
                                border_color: style.border_color,
                                border_colors: style.border_colors,
                                border_width: style.border_width,
                                border_widths: style.border_widths,
                                corner_radius: style.corner_radius,
                                corner_radii: style.corner_radii,
                                opacity: opacity * style.opacity.clamp(0.0, 1.0),
                                shadow: style.shadow,
                                outline: style.outline,
                            }));
                        }
                    }
                    for dec in &node.decorations {
                        if dec.layer == DecorationLayer::BehindText {
                            for r in text.selection(run, dec.start, dec.end) {
                                drawn.push(Command::Decoration(DecorationCmd {
                                    bounds: placed_rect(r),
                                    background: dec.background,
                                    border_color: dec.border_color,
                                    border_width: dec.border_width,
                                    corner_radius: dec.corner_radius,
                                    underline_style: dec.underline_style,
                                    underline_color: dec.underline_color,
                                    opacity,
                                }));
                            }
                        }
                    }
                    let sel = selected
                        .iter()
                        .find(|(text_node, ..)| *text_node == id)
                        .map(|(_, from, to, caret)| (*from, *to, *caret))
                        .filter(|_| !node.editable || self.is_at_or_beneath(id, self.focused));
                    // Guest-managed editors that paint their own `carets` also paint
                    // their own selection via `decorations`; keep `self.selection` in
                    // sync for clipboard/inspect without double-painting the host wash.
                    if let Some((from, to, _)) = sel
                        && !(node.editable && !node.carets.is_empty())
                    {
                        let covered = text.selection(run, from, to);
                        drawn.extend(
                            covered
                                .into_iter()
                                .map(|r| plain_with_opacity(placed_rect(r), SELECTION, opacity)),
                        );
                    }
                    drawn.push(Command::Glyphs(Glyphs {
                        run,
                        x,
                        y,
                        opacity,
                    }));
                    for dec in &node.decorations {
                        if dec.layer == DecorationLayer::OverText {
                            for r in text.selection(run, dec.start, dec.end) {
                                drawn.push(Command::Decoration(DecorationCmd {
                                    bounds: placed_rect(r),
                                    background: dec.background,
                                    border_color: dec.border_color,
                                    border_width: dec.border_width,
                                    corner_radius: dec.corner_radius,
                                    underline_style: dec.underline_style,
                                    underline_color: dec.underline_color,
                                    opacity,
                                }));
                            }
                        }
                    }
                    if !node.carets.is_empty() {
                        let content = self.content_of(id).unwrap_or("");
                        for c in &node.carets {
                            if let Some(cr) = caret_cmd_rect(text, run, content, *c) {
                                drawn.push(plain_with_opacity(
                                    placed_rect(cr),
                                    c.color,
                                    opacity,
                                ));
                            }
                        }
                    } else {
                        let caret = sel
                            .filter(|_| node.editable)
                            .and_then(|(_, _, caret)| caret)
                            .and_then(|at| text.caret(run, at, CARET_WIDTH));
                        if let (Some(caret), NodeStyle::Text(own)) = (caret, &node.style) {
                            drawn.push(plain_with_opacity(
                                placed_rect(caret),
                                own.style.color,
                                opacity,
                            ));
                        }
                    }
                }
                None if drawn.is_empty() => continue,
                None => {}
            }
            if clip != open_clip {
                if !open_xf.is_identity() {
                    commands.push(Command::PopTransform);
                    cmd_scrollers.push(None);
                    open_xf = ScaleTransform::identity();
                }
                if open_clip.is_some() {
                    commands.push(Command::PopClip);
                    cmd_scrollers.push(None);
                }
                if let Some(c) = clip {
                    commands.push(Command::PushClip(c));
                    cmd_scrollers.push(None);
                }
                open_clip = clip;
            }
            if xf != open_xf {
                if !open_xf.is_identity() {
                    commands.push(Command::PopTransform);
                    cmd_scrollers.push(None);
                }
                if !xf.is_identity() {
                    commands.push(Command::PushTransform(xf));
                    cmd_scrollers.push(None);
                }
                open_xf = xf;
            }
            let drawn_len = drawn.len();
            commands.extend(drawn);
            cmd_scrollers.extend(std::iter::repeat_n(scrollers[idx], drawn_len));
        }
        if !open_xf.is_identity() {
            commands.push(Command::PopTransform);
            cmd_scrollers.push(None);
        }
        if open_clip.is_some() {
            commands.push(Command::PopClip);
            cmd_scrollers.push(None);
        }

        // Scrollbar thumbs on top of content.
        for (idx, &id) in order.iter().enumerate() {
            let (rect, vrect, clip, opacity, xf) = (
                rects[idx],
                visual_rects[idx],
                clips[idx],
                opacities[idx],
                transforms[idx],
            );
            if opacity <= 0.0 {
                continue;
            }
            if clip.is_some_and(|c| !overlaps(c.rect, vrect)) {
                continue;
            }
            let node = &self.nodes[&id];
            let reach = placed[idx].reach;
            let across = node.own_box.overflow_x == Overflow::Scroll && reach.width > 0.0;
            let down = node.own_box.overflow_y == Overflow::Scroll && reach.height > 0.0;
            let mut thumbs: Vec<(Rect, f32, Color)> = Vec::new();
            let base_thumb_color = self.scrollbar_thumb_color(id);
            let thumb_visual = |axis: ScrollAxis| -> (f32, Color) {
                let active = self
                    .scrollbar_drag
                    .is_some_and(|d| d.node == id && d.axis == axis);
                let hovered = self.hovered_scrollbar == Some((id, axis));
                let width = if active || hovered {
                    THUMB_ACTIVE_WIDTH
                } else {
                    THUMB_WIDTH
                };
                let mut color = base_thumb_color;
                if active {
                    color.a = (color.a * 2.0).min(0.80);
                } else if hovered {
                    color.a = (color.a * 1.65).min(0.68);
                }
                (width, color)
            };
            if down {
                let (at, length) = thumb(rect.height, reach.height, node.scroll.1);
                let (w, color) = thumb_visual(ScrollAxis::Vertical);
                thumbs.push((
                    Rect {
                        x: rect.x + rect.width - THUMB_INSET - w,
                        y: rect.y + at,
                        width: w,
                        height: length,
                    },
                    w / 2.0,
                    color,
                ));
            }
            if across {
                let (at, length) = thumb(rect.width, reach.width, node.scroll.0);
                let (w, color) = thumb_visual(ScrollAxis::Horizontal);
                thumbs.push((
                    Rect {
                        x: rect.x + at,
                        y: rect.y + rect.height - THUMB_INSET - w,
                        width: length,
                        height: w,
                    },
                    w / 2.0,
                    color,
                ));
            }
            if thumbs.is_empty() {
                continue;
            }
            if let Some(c) = clip {
                commands.push(Command::PushClip(c));
            }
            if !xf.is_identity() {
                commands.push(Command::PushTransform(xf));
            }
            commands.extend(thumbs.into_iter().map(|(bounds, corner_radius, thumb_color)| {
                Command::Quad(Quad {
                    bounds,
                    background: Some(thumb_color),
                    border_color: None,
                    border_colors: None,
                    border_width: 0.0,
                    border_widths: None,
                    corner_radius,
                    corner_radii: None,
                    opacity,
                    shadow: None,
                    outline: None,
                })
            }));
            if !xf.is_identity() {
                commands.push(Command::PopTransform);
            }
            if clip.is_some() {
                commands.push(Command::PopClip);
            }
        }
        cmd_scrollers.resize(commands.len(), None);
    }

    fn solve_and_commit_layers(
        &mut self,
        available: Size,
        text: &mut TextEngine,
        record_scroll_blits: bool,
    ) -> (Vec<LayerRender>, bool, u64, u64) {
        self.last_available = Some(available);
        let has_root = self.root.is_some_and(|r| self.nodes.contains_key(&r));
        let overlays = self.sorted_overlays();
        if !has_root && overlays.is_empty() {
            self.rects.clear();
            self.design_rects.clear();
            self.transforms.clear();
            self.clips.clear();
            self.reaches.clear();
            self.flow_span_rects.clear();
            self.painted.clear();
            self.painted_layers.clear();
            if record_scroll_blits {
                self.prev_drawn_scrolls.clear();
                self.last_scroll_blits.clear();
                self.last_cmd_scrollers.clear();
            }
            self.unsolved = false;
            self.metrics_dirty = false;
            return (Vec::new(), false, 0, 0);
        }

        let mut size_changes: Vec<NodeSize> = Vec::new();
        let mut scroll_changes: Vec<NodeScroll> = Vec::new();
        let mut next_drawn_scrolls: Option<HashMap<u32, (f32, f32)>> =
            record_scroll_blits.then(HashMap::new);
        let mut scroll_blits: Vec<ScrollBlit> = Vec::new();
        self.rects.clear();
        self.design_rects.clear();
        self.transforms.clear();
        self.clips.clear();
        self.reaches.clear();
        self.flow_span_rects.clear();
        self.painted.clear();
        self.painted_layers.clear();

        self.flush_retained_layout();

        let was_unsolved = self.unsolved;
        let mut layer_renders: Vec<LayerRender> = Vec::new();
        let mut did_solve = false;
        let mut solve_us: u64 = 0;
        let mut commit_us: u64 = 0;

        if has_root {
            let root = self.root.expect("checked above");
            let stands = !was_unsolved
                && self
                    .solved
                    .as_ref()
                    .is_some_and(|s| s.available == available && s.scale == text.scale());
            did_solve = !stands;
            let solve_start = now_us();
            if !stands {
                let (order, children_of, position_of) = self.collect_subtree_topology(root);
                let scale = text.scale();
                let placed = self.retained_layout.solve_root(
                    root,
                    &order,
                    &children_of,
                    &position_of,
                    available,
                    scale,
                    |content, query| match content {
                        Content::Text(run) => measure_text(text, *run, query),
                        _ => Measured {
                            width: 0.0,
                            height: 0.0,
                            baseline: 0.0,
                        },
                    },
                );
                self.solved = Some(Solved {
                    available,
                    scale,
                    order,
                    children_of,
                    position_of,
                    placed,
                });
                self.solves += 1;
            }
            solve_us = if did_solve {
                now_us().saturating_sub(solve_start)
            } else {
                0
            };

            let solved = self.solved.as_ref().expect("solved above");
            let order = solved.order.clone();
            let children_of = solved.children_of.clone();
            let position_of = solved.position_of.clone();
            let placed = solved.placed.clone();
            if std::mem::take(&mut self.reveal_focus) {
                self.bring_focused_into_sight(&placed, &position_of);
            }
            if std::mem::take(&mut self.reveal) {
                self.bring_caret_into_sight(&placed, &position_of, text);
            }

            let commit_start = now_us();
            let (rects, visual_rects, clips, opacities, transforms, scrollers) = self.commit_layer(
                &order,
                &children_of,
                &position_of,
                &placed,
                text,
                &mut size_changes,
                &mut scroll_changes,
                &mut next_drawn_scrolls,
                &mut scroll_blits,
                record_scroll_blits && !did_solve,
            );
            commit_us = commit_us.saturating_add(now_us().saturating_sub(commit_start));
            self.painted.extend_from_slice(&order);
            self.painted_layers.push(PaintedLayer {
                overlay_id: None,
                modal: false,
                dismiss_on_outside: false,
                nodes: order.clone(),
            });
            layer_renders.push(LayerRender {
                order,
                rects,
                visual_rects,
                clips,
                opacities,
                transforms,
                scrollers,
                placed,
                scrim: None,
            });
        }

        self.overlay_solved
            .retain(|id, _| overlays.iter().any(|(ov_id, _)| ov_id == id));
        for (ov_id, spec) in overlays {
            if !self.nodes.contains_key(&ov_id) {
                continue;
            }
            if let Some(anchor) = spec.anchor
                && (has_root || !self.nodes.contains_key(&anchor.target))
                && !self.rects.contains_key(&anchor.target)
            {
                if let Some(node) = self.nodes.get_mut(&ov_id) {
                    node.overlay = None;
                    node.overlay_seq = 0;
                }
                self.overlay_solved.remove(&ov_id);
                self.dirty = true;
                self.pending_events
                    .push(CoreEvent::OverlayDismissed(OverlayDismiss {
                        id: ov_id,
                        reason: OverlayDismissReason::OutsideClick,
                    }));
                continue;
            }
            let scale = text.scale();
            let ov_stands = !was_unsolved
                && !did_solve
                && self
                    .overlay_solved
                    .get(&ov_id)
                    .is_some_and(|s| s.available == available && s.scale == scale);
            if !ov_stands {
                let (order, children_of, position_of) = self.collect_subtree_topology(ov_id);
                let placed = self.retained_layout.solve_overlay(
                    ov_id,
                    &order,
                    &children_of,
                    &position_of,
                    available,
                    scale,
                    |content, query| match content {
                        Content::Text(run) => measure_text(text, *run, query),
                        _ => Measured {
                            width: 0.0,
                            height: 0.0,
                            baseline: 0.0,
                        },
                    },
                );
                self.overlay_solved.insert(
                    ov_id,
                    Solved {
                        available,
                        scale,
                        order,
                        children_of,
                        position_of,
                        placed,
                    },
                );
            }
            let cached_ov = &self.overlay_solved[&ov_id];
            let order = cached_ov.order.clone();
            let children_of = cached_ov.children_of.clone();
            let position_of = cached_ov.position_of.clone();
            let mut placed = cached_ov.placed.clone();
            if let Some(anchor) = spec.anchor
                && let Some(&anchor_rect) = self.rects.get(&anchor.target)
                && let Some(first_placed) = placed.first()
            {
                let (ax, ay) =
                    compute_anchored_position(anchor_rect, first_placed.rect, available, anchor);
                let dx = ax - first_placed.rect.x;
                let dy = ay - first_placed.rect.y;
                for p in &mut placed {
                    p.rect.x += dx;
                    p.rect.y += dy;
                }
            }
            let commit_start = now_us();
            let (rects, visual_rects, clips, opacities, transforms, scrollers) = self.commit_layer(
                &order,
                &children_of,
                &position_of,
                &placed,
                text,
                &mut size_changes,
                &mut scroll_changes,
                &mut next_drawn_scrolls,
                &mut scroll_blits,
                false,
            );
            commit_us = commit_us.saturating_add(now_us().saturating_sub(commit_start));
            self.painted.extend_from_slice(&order);
            self.painted_layers.push(PaintedLayer {
                overlay_id: Some(ov_id),
                modal: spec.modal,
                dismiss_on_outside: spec.dismiss_on_outside,
                nodes: order.clone(),
            });
            layer_renders.push(LayerRender {
                order,
                rects,
                visual_rects,
                clips,
                opacities,
                transforms,
                scrollers,
                placed,
                scrim: spec.scrim_color,
            });
        }

        if let Some(drawn_scrolls) = next_drawn_scrolls {
            self.prev_drawn_scrolls = drawn_scrolls;
            self.last_scroll_blits = if did_solve { Vec::new() } else { scroll_blits };
        }

        if !size_changes.is_empty() {
            self.pending_events
                .push(CoreEvent::SizesChanged(size_changes));
        }
        if !scroll_changes.is_empty() {
            self.pending_events
                .push(CoreEvent::ScrollChanged(scroll_changes));
        }

        self.unsolved = false;
        self.metrics_dirty = false;
        (layer_renders, did_solve, solve_us, commit_us)
    }

    /// Solve layout at `available` and return the display list.
    ///
    /// Also detects watched `SIZE` and `SCROLL` changes and hover changes
    /// caused by layout moving boxes under a stationary pointer, queueing them
    /// for [`RenderCore::take_events`].
    pub fn draw(&mut self, available: Size, text: &mut TextEngine) -> Vec<Command> {
        for run_id in self.inspect_label_runs.drain(..) {
            text.release_run(run_id);
        }

        let (layer_renders, did_solve, solve_us, commit_us) =
            self.solve_and_commit_layers(available, text, true);
        if layer_renders.is_empty() {
            self.last_cmd_scrollers.clear();
            self.dirty = false;
            return Vec::new();
        }

        let list_start = now_us();

        // Re-check what is under a stationary pointer after layout moved boxes.
        self.draw_hover = None;
        if self.inside && self.captured.is_none() {
            let (x, y) = self.pointer;
            let under = self.hit(x, y);
            if under != self.hovered {
                self.draw_hover = Some(under);
                self.set_hover(under);
            }
        }

        let selected = self.selected_ranges();
        let mut commands = Vec::new();
        let mut cmd_scrollers = Vec::new();
        let mut visible_nodes: u32 = 0;
        let viewport_rect = Rect {
            x: 0.0,
            y: 0.0,
            width: available.width,
            height: available.height,
        };
        for lr in &layer_renders {
            if let Some(scrim) = lr.scrim {
                commands.push(Command::Quad(Quad::plain(viewport_rect, scrim)));
                cmd_scrollers.push(None);
            }
            self.emit_layer_commands(
                &lr.order,
                &lr.rects,
                &lr.visual_rects,
                &lr.clips,
                &lr.opacities,
                &lr.transforms,
                &lr.scrollers,
                &lr.placed,
                &selected,
                text,
                &mut commands,
                &mut cmd_scrollers,
                &mut visible_nodes,
            );
        }

        self.emit_active_inspect_overlays(available, text, &mut commands);
        cmd_scrollers.resize(commands.len(), None);
        self.last_cmd_scrollers = cmd_scrollers;

        let mut quads: u32 = 0;
        let mut glyph_runs: u32 = 0;
        for cmd in &commands {
            match cmd {
                Command::Quad(_) => quads += 1,
                Command::Glyphs(_) => glyph_runs += 1,
                Command::PushClip(_)
                | Command::PopClip
                | Command::PushTransform(_)
                | Command::PopTransform
                | Command::Vector(_)
                | Command::Image(_)
                | Command::Decoration(_) => {}
            }
        }
        self.last_draw_stats = DrawStats {
            total_nodes: self.nodes.len() as u32,
            visible_nodes,
            quads,
            glyph_runs,
            did_solve,
            solve_us,
            commit_us,
            display_list_us: now_us().saturating_sub(list_start),
        };

        self.unsolved = false;
        self.dirty = false;
        commands
    }

    /// Process a pointer input natively: hit-test, update hover/press/focus,
    /// handle wheel scrolling and text selection, and return only watched
    /// state transitions.
    pub fn pointer(&mut self, input: PointerInput, text: &TextEngine) -> PointerOutcome {
        self.pointer_at(input, text, now_ms())
    }

    pub fn pointer_at(
        &mut self,
        input: PointerInput,
        text: &TextEngine,
        now_ms: f64,
    ) -> PointerOutcome {
        let mut needs_redraw = false;
        let mut click_count: u8 = 0;
        let target = match input {
            PointerInput::Moved { x, y } => {
                self.pointer = (x, y);
                self.inside = true;
                if let Some(drag) = self.scrollbar_drag {
                    if self.apply_scrollbar_drag(drag, x, y) {
                        needs_redraw = true;
                    }
                    None
                } else {
                    let next_sb = if self.captured.is_none() && self.selecting.is_none() {
                        self.hit_scrollbar(x, y).map(|h| (h.node, h.axis))
                    } else {
                        None
                    };
                    if self.hovered_scrollbar != next_sb {
                        self.hovered_scrollbar = next_sb;
                        self.dirty = true;
                        needs_redraw = true;
                    }
                    let target = if next_sb.is_some() {
                        None
                    } else {
                        self.captured.or_else(|| self.hit(x, y))
                    };
                    self.set_hover(target);
                    if self.select_with_at(input, text, 0) {
                        needs_redraw = true;
                    }
                    target
                }
            }
            PointerInput::Button {
                x,
                y,
                button,
                down,
            } => {
                self.pointer = (x, y);
                self.inside = true;
                if down {
                    self.dismiss_overlays_outside(x, y);
                }
                if button == 0 && down && self.captured.is_none()
                    && let Some(hit) = self.hit_scrollbar(x, y)
                {
                    self.last_input_was_pointer = true;
                    self.hovered_scrollbar = Some((hit.node, hit.axis));
                    self.set_hover(None);
                    let drag = if hit.on_thumb {
                        ScrollbarDrag {
                            node: hit.node,
                            axis: hit.axis,
                            grab_offset: hit.local_pos - hit.thumb_start,
                        }
                    } else {
                        let d = ScrollbarDrag {
                            node: hit.node,
                            axis: hit.axis,
                            grab_offset: hit.thumb_len * 0.5,
                        };
                        self.apply_scrollbar_drag(d, x, y);
                        d
                    };
                    self.scrollbar_drag = Some(drag);
                    self.dirty = true;
                    needs_redraw = true;
                    None
                } else if button == 0 && !down && self.scrollbar_drag.take().is_some() {
                    self.hovered_scrollbar = self.hit_scrollbar(x, y).map(|h| (h.node, h.axis));
                    self.dirty = true;
                    needs_redraw = true;
                    None
                } else {
                    let target = self.captured.or_else(|| self.hit(x, y));
                    self.set_hover(target);
                    if down {
                        click_count = self.count_press(x, y, now_ms);
                    }
                    if button == 0 {
                        if down {
                            self.last_input_was_pointer = true;
                            self.set_press(target);
                            let focus_target = self.nearest_focusable(target);
                            let editable =
                                focus_target.is_some_and(|f| self.editable_in(f).is_some());
                            self.set_focus_state(focus_target, editable, true);
                        } else {
                            self.set_press(None);
                            if self.captured.is_some() {
                                self.captured = None;
                                let under = self.hit(x, y);
                                self.set_hover(under);
                            }
                        }
                        if self.select_with_at(input, text, click_count) {
                            needs_redraw = true;
                        }
                    }
                    target
                }
            }
            PointerInput::Wheel { x, y, dx, dy } => {
                self.pointer = (x, y);
                self.inside = true;
                let target = self.captured.or_else(|| self.hit(x, y));
                if let Some(t) = target {
                    let xf = self.transforms.get(&t).copied().unwrap_or_default();
                    let inv = 1.0 / xf.scale.max(0.01);
                    if self.scroll_from(t, dx * inv, dy * inv) {
                        needs_redraw = true;
                        self.dirty = true;
                    }
                }
                target
            }
            PointerInput::Left => {
                self.inside = false;
                if self.scrollbar_drag.is_none() && self.hovered_scrollbar.take().is_some() {
                    self.dirty = true;
                    needs_redraw = true;
                }
                if self.captured.is_none() {
                    self.set_hover(None);
                }
                self.captured
            }
            PointerInput::Cancel => {
                let target = self.captured.or(self.pressed);
                if self.scrollbar_drag.take().is_some() || self.hovered_scrollbar.take().is_some() {
                    self.dirty = true;
                    needs_redraw = true;
                }
                self.set_press(None);
                self.captured = None;
                self.cancel_selecting();
                if self.inside {
                    let (x, y) = self.pointer;
                    let under = self.hit(x, y);
                    self.set_hover(under);
                } else {
                    self.set_hover(None);
                }
                target
            }
        };

        let events = self.take_events();
        PointerOutcome {
            target,
            needs_redraw,
            events,
            click_count,
            modifiers: self.modifiers,
        }
    }

    pub fn capture_pointer(&mut self, id: Option<u32>) -> bool {
        let valid = id.filter(|i| self.nodes.contains_key(i));
        if valid.is_some() && self.pressed.is_none() {
            // The pointer button was already released before the async
            // listener replied `Answer::Capture`; reject capture so it cannot
            // stick indefinitely.
            return false;
        }
        self.captured = valid;
        if let Some(cap) = self.captured {
            self.set_hover(Some(cap));
            self.cancel_selecting();
        }
        self.captured.is_some()
    }

    pub fn focus_visible(&self) -> bool {
        self.focus_visible
    }

    pub fn focus(&mut self, id: Option<u32>) -> Vec<CoreEvent> {
        let valid = id.filter(|i| self.nodes.get(i).is_some_and(|n| n.focusable));
        let editable = valid.is_some_and(|f| self.editable_in(f).is_some());
        let visible = valid.is_some() && (!self.last_input_was_pointer || editable);
        self.set_focus_state(valid, visible, false);
        self.take_events()
    }

    pub fn move_focus(&mut self, backwards: bool) -> Vec<CoreEvent> {
        self.last_input_was_pointer = false;
        let order = self.focus_order();
        if order.is_empty() {
            return Vec::new();
        }
        let next = match self.focused.and_then(|f| order.iter().position(|id| *id == f)) {
            Some(pos) if backwards => {
                if pos == 0 {
                    order[order.len() - 1]
                } else {
                    order[pos - 1]
                }
            }
            Some(pos) => order[(pos + 1) % order.len()],
            None if backwards => order[order.len() - 1],
            None => order[0],
        };
        self.set_focus_state(Some(next), true, false);
        self.take_events()
    }

    pub fn notice_key(&mut self, key: &KeyEvent) {
        // Modifier key events report modifiers as they were before the key,
        // so the key's own down/up state determines that modifier's new state.
        let mut m = key.modifiers;
        let is_modifier = match key.key.as_str() {
            "Shift" => {
                m.shift = key.down;
                true
            }
            "Control" => {
                m.control = key.down;
                true
            }
            "Alt" => {
                m.alt = key.down;
                true
            }
            "Meta" | "Super" => {
                m.meta = key.down;
                true
            }
            _ => false,
        };
        self.modifiers = m;
        self.shift = m.shift;
        if key.down && !is_modifier {
            self.last_input_was_pointer = false;
            if matches!(
                key.key.as_str(),
                "Tab"
                    | "ArrowLeft"
                    | "ArrowRight"
                    | "ArrowUp"
                    | "ArrowDown"
                    | "Home"
                    | "End"
                    | "PageUp"
                    | "PageDown"
            ) && self.focused.is_some()
                && !self.focus_visible
            {
                self.set_focus_state(self.focused, true, false);
            }
        }
        if key.down && key.key == "Escape" {
            for (ov_id, spec) in self.sorted_overlays().into_iter().rev() {
                if spec.dismiss_on_escape {
                    self.pending_events
                        .push(CoreEvent::OverlayDismissed(OverlayDismiss {
                            id: ov_id,
                            reason: OverlayDismissReason::Escape,
                        }));
                    break;
                }
            }
        }
    }

    /// Ensure `id`'s underlying text run has broken lines using its last known
    /// content width, so text geometry queries immediately after `SetContent`
    /// return accurate coordinates instead of a degenerate top-left rect.
    pub fn ensure_text_broken(&self, id: u32, text: &mut TextEngine) {
        let Some((run, padding, _, _)) = self.text_target_run(id) else {
            return;
        };
        let fallback_width = self.design_rects.get(&id).and_then(|r| {
            let w = r.width - padding.left - padding.right;
            (w > 0.0).then_some(w)
        });
        text.ensure_broken(run, fallback_width);
    }

    /// Character/byte index at `(x, y)` in `id`'s local coordinates.
    pub fn text_index_at(&self, id: u32, x: f32, y: f32, text: &mut TextEngine) -> u32 {
        self.ensure_text_broken(id, text);
        let Some((run, padding, flow_offset, flow_len)) = self.text_target_run(id) else {
            return 0;
        };
        let lx = x - padding.left;
        let ly = y - padding.top;
        let idx = text.index_at(run, lx, ly);
        idx.saturating_sub(flow_offset).min(flow_len)
    }

    /// Caret bounding rectangle at byte `offset` in `id`'s local coordinates.
    pub fn text_caret_rect(&self, id: u32, offset: u32, text: &mut TextEngine) -> Option<Rect> {
        self.ensure_text_broken(id, text);
        let (run, padding, flow_offset, flow_len) = self.text_target_run(id)?;
        let r = text.caret(run, offset.min(flow_len) + flow_offset, CARET_WIDTH)?;
        Some(Rect {
            x: r.x + padding.left,
            y: r.y + padding.top,
            ..r
        })
    }

    /// Per-line selection rectangles covering `[start, end)` in `id`'s local coordinates.
    pub fn text_range_rects(
        &self,
        id: u32,
        start: u32,
        end: u32,
        text: &mut TextEngine,
    ) -> Vec<Rect> {
        self.ensure_text_broken(id, text);
        let Some((run, padding, flow_offset, flow_len)) = self.text_target_run(id) else {
            return Vec::new();
        };
        let s = start.min(flow_len) + flow_offset;
        let e = end.min(flow_len) + flow_offset;
        text.selection(run, s, e)
            .into_iter()
            .map(|r| Rect {
                x: r.x + padding.left,
                y: r.y + padding.top,
                ..r
            })
            .collect()
    }

    /// Move `offset` vertically by `delta` visual lines, preserving optional `preferred_x`.
    pub fn text_move_line(
        &self,
        id: u32,
        offset: u32,
        delta: i32,
        preferred_x: Option<f32>,
        text: &mut TextEngine,
    ) -> u32 {
        self.ensure_text_broken(id, text);
        let Some((run, padding, flow_offset, flow_len)) = self.text_target_run(id) else {
            return 0;
        };
        let local_pref = preferred_x.map(|px| px - padding.left);
        let moved = text.move_line(run, offset.min(flow_len) + flow_offset, delta, local_pref);
        moved.saturating_sub(flow_offset).min(flow_len)
    }

    /// Word byte range surrounding `offset` on `id`.
    pub fn text_word_bounds(&self, id: u32, offset: u32, text: &TextEngine) -> TextRange {
        let Some((run, _, flow_offset, flow_len)) = self.text_target_run(id) else {
            return TextRange::default();
        };
        let (s, e) = text.word_bounds(run, offset.min(flow_len) + flow_offset);
        TextRange {
            start: s.saturating_sub(flow_offset).min(flow_len),
            end: e.saturating_sub(flow_offset).min(flow_len),
        }
    }

    fn text_target_run(&self, id: u32) -> Option<(u32, Edges, u32, u32)> {
        let node = self.nodes.get(&id)?;
        if let Some(run) = node.run {
            let len = self.length_of(id);
            return Some((run, node.own_box.padding, 0, len));
        }
        let flow_id = self.flow_above(id)?;
        let flow_node = self.nodes.get(&flow_id)?;
        let run = flow_node.run?;
        let (_, start, end) = flow_node
            .flow_child_ranges
            .iter()
            .copied()
            .find(|&(cid, _, _)| cid == id)?;
        Some((run, flow_node.own_box.padding, start, end - start))
    }

    pub fn cursor(&self) -> Cursor {
        if self.scrollbar_drag.is_some() || self.hovered_scrollbar.is_some() {
            return Cursor::Default;
        }
        let mut current = self.captured.or(self.hovered);
        while let Some(id) = current {
            let Some(node) = self.nodes.get(&id) else {
                break;
            };
            if node.cursor != Cursor::Default {
                return node.cursor;
            }
            current = node.parent;
        }
        Cursor::Default
    }

    pub fn selection_in(&self, id: u32) -> Option<TextSelection> {
        let sel = self.selection?;
        if sel.anchor.node == id && sel.focus.node == id {
            Some(TextSelection {
                anchor: sel.anchor.index,
                focus: sel.focus.index,
            })
        } else {
            None
        }
    }

    pub fn select(&mut self, id: u32, to: TextSelection) -> bool {
        let Some(node) = self.nodes.get(&id) else {
            return false;
        };
        let len = self.length_of(id);
        let content = self.content_of(id).unwrap_or("");
        let clamp = |pos: u32| {
            let mut p = pos.min(len) as usize;
            while p > 0 && !content.is_char_boundary(p) {
                p -= 1;
            }
            p as u32
        };
        let next = Selected {
            anchor: Place {
                node: id,
                index: clamp(to.anchor),
            },
            focus: Place {
                node: id,
                index: clamp(to.focus),
            },
        };
        let editable = node.editable;
        let has_custom_carets = !node.carets.is_empty();
        // Guest explicitly took ownership of the selection; clear any pending
        // pointer-selection backup so a subsequent `capture_pointer()` does
        // not revert this selection.
        self.selecting = None;
        self.selected_before = None;
        let changed = self.set_selection(Some(next));
        if editable {
            if !has_custom_carets {
                self.reveal = true;
            }
            self.dirty = true;
        }
        changed
    }

    /// Set the scroll offset of render node `id`. The offset is clamped to the
    /// node's laid-out scroll reach on the next `draw` pass, so passing a large
    /// value (such as `f32::MAX` or `1e9`) scrolls cleanly to the bottom even
    /// before newly appended children have been measured.
    pub fn set_scroll(&mut self, id: u32, x: f32, y: f32) {
        let Some(node) = self.nodes.get_mut(&id) else {
            return;
        };
        let nx = if x.is_finite() { x.max(0.0) } else { 0.0 };
        let ny = if y.is_finite() { y.max(0.0) } else { 0.0 };
        if node.scroll != (nx, ny) {
            node.scroll = (nx, ny);
            self.metrics_dirty = true;
            self.dirty = true;
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        let ranges = self.selected_ranges();
        if ranges.is_empty() {
            return None;
        }
        let mut out = String::new();
        let mut prev_rect: Option<Rect> = None;
        let mut emitted = false;
        for (id, from, to, _) in &ranges {
            let Some(content) = self.content_of(*id) else {
                continue;
            };
            let start = (*from as usize).min(content.len());
            let end = (*to as usize).min(content.len());
            if start >= end {
                continue;
            }
            let curr_rect = self.rects.get(id).copied();
            if emitted {
                let same_line = match (prev_rect, curr_rect) {
                    (Some(prev), Some(curr)) => {
                        let prev_mid = prev.y + prev.height * 0.5;
                        let curr_mid = curr.y + curr.height * 0.5;
                        let tol = prev.height.max(curr.height).max(4.0) * 0.5;
                        (curr_mid - prev_mid).abs() <= tol && curr.x >= prev.x - 1.0
                    }
                    _ => false,
                };
                if !same_line {
                    out.push('\n');
                }
            }
            out.push_str(&content[start..end]);
            emitted = true;
            prev_rect = curr_rect;
        }
        (!out.is_empty()).then_some(out)
    }

    pub fn select_all_text(&mut self) -> bool {
        let order = self.text_order();
        let (Some(&first), Some(&last)) = (order.first(), order.last()) else {
            return false;
        };
        let end = self.length_of(last);
        self.set_selection(Some(Selected {
            anchor: Place {
                node: first,
                index: 0,
            },
            focus: Place {
                node: last,
                index: end,
            },
        }))
    }

    pub fn cancel_selecting(&mut self) {
        self.selecting = None;
        self.reveal = false;
        if let Some(before) = self.selected_before.take() {
            self.set_selection(before);
        }
    }

    fn dismiss_overlays_outside(&mut self, x: f32, y: f32) {
        for layer in self.painted_layers.iter().rev() {
            let Some(ov_id) = layer.overlay_id else {
                continue;
            };
            if self.layer_hits(layer, x, y).is_some() {
                break;
            }
            if layer.dismiss_on_outside {
                self.pending_events
                    .push(CoreEvent::OverlayDismissed(OverlayDismiss {
                        id: ov_id,
                        reason: OverlayDismissReason::OutsideClick,
                    }));
            }
            if layer.modal {
                break;
            }
        }
    }

    fn layer_hits(&self, layer: &PaintedLayer, x: f32, y: f32) -> Option<u32> {
        for &id in layer.nodes.iter().rev() {
            let Some(&rect) = self.rects.get(&id) else {
                continue;
            };
            if !point_in_rect(rect, x, y) {
                continue;
            }
            if let Some(Some(clip)) = self.clips.get(&id)
                && !point_in_rect(*clip, x, y)
            {
                continue;
            }
            if let Some(node) = self.nodes.get(&id)
                && !node.flow_child_ranges.is_empty()
            {
                for &(child_id, _, _) in node.flow_child_ranges.iter().rev() {
                    if let Some(span_rects) = self.flow_span_rects.get(&child_id)
                        && span_rects.iter().any(|&r| point_in_rect(r, x, y))
                    {
                        return Some(child_id);
                    }
                }
            }
            return Some(id);
        }
        None
    }

    fn hit_scrollbar_in_nodes(&self, nodes: &[u32], x: f32, y: f32) -> Option<ScrollbarHit> {
        for &id in nodes.iter().rev() {
            let Some(&vrect) = self.rects.get(&id) else {
                continue;
            };
            if !point_in_rect(vrect, x, y) {
                continue;
            }
            if let Some(Some(clip)) = self.clips.get(&id)
                && !point_in_rect(*clip, x, y)
            {
                continue;
            }
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let Some(&reach) = self.reaches.get(&id) else {
                continue;
            };
            let Some(&drect) = self.design_rects.get(&id) else {
                continue;
            };
            let xf = self.transforms.get(&id).copied().unwrap_or_default();
            let (dx, dy) = xf.inv_point(x, y);
            if node.own_box.overflow_y == Overflow::Scroll && reach.height > 0.0 {
                let hit_w = THUMB_HIT_WIDTH.min(drect.width);
                if dx >= drect.x + drect.width - hit_w
                    && dx <= drect.x + drect.width
                    && dy >= drect.y
                    && dy <= drect.y + drect.height
                {
                    let (at, length) = thumb(drect.height, reach.height, node.scroll.1);
                    let local_pos = dy - drect.y;
                    let on_thumb = local_pos >= at && local_pos <= at + length;
                    return Some(ScrollbarHit {
                        node: id,
                        axis: ScrollAxis::Vertical,
                        on_thumb,
                        local_pos,
                        thumb_start: at,
                        thumb_len: length,
                    });
                }
            }
            if node.own_box.overflow_x == Overflow::Scroll && reach.width > 0.0 {
                let hit_h = THUMB_HIT_WIDTH.min(drect.height);
                if dy >= drect.y + drect.height - hit_h
                    && dy <= drect.y + drect.height
                    && dx >= drect.x
                    && dx <= drect.x + drect.width
                {
                    let (at, length) = thumb(drect.width, reach.width, node.scroll.0);
                    let local_pos = dx - drect.x;
                    let on_thumb = local_pos >= at && local_pos <= at + length;
                    return Some(ScrollbarHit {
                        node: id,
                        axis: ScrollAxis::Horizontal,
                        on_thumb,
                        local_pos,
                        thumb_start: at,
                        thumb_len: length,
                    });
                }
            }
        }
        None
    }

    fn hit_scrollbar(&self, x: f32, y: f32) -> Option<ScrollbarHit> {
        if self.painted_layers.is_empty() {
            return self.hit_scrollbar_in_nodes(&self.painted, x, y);
        }
        for layer in self.painted_layers.iter().rev() {
            if let Some(hit) = self.hit_scrollbar_in_nodes(&layer.nodes, x, y) {
                return Some(hit);
            }
            if layer.modal || (layer.overlay_id.is_some() && self.layer_hits(layer, x, y).is_some())
            {
                return None;
            }
        }
        None
    }

    fn apply_scrollbar_drag(&mut self, drag: ScrollbarDrag, x: f32, y: f32) -> bool {
        let Some(&drect) = self.design_rects.get(&drag.node) else {
            return false;
        };
        let Some(&reach) = self.reaches.get(&drag.node) else {
            return false;
        };
        let xf = self.transforms.get(&drag.node).copied().unwrap_or_default();
        let (dx, dy) = xf.inv_point(x, y);
        let (extent, r, local_pos) = match drag.axis {
            ScrollAxis::Vertical => (drect.height, reach.height, dy - drect.y),
            ScrollAxis::Horizontal => (drect.width, reach.width, dx - drect.x),
        };
        if r <= 0.0 || extent <= 0.0 {
            return false;
        }
        let track = (extent - 2.0 * THUMB_INSET).max(0.0);
        let (_, length) = thumb(extent, r, 0.0);
        let travel = (track - length).max(0.0);
        let next = if travel > 0.0 {
            ((local_pos - drag.grab_offset - THUMB_INSET) / travel).clamp(0.0, 1.0) * r
        } else {
            0.0
        };
        let Some(node) = self.nodes.get_mut(&drag.node) else {
            return false;
        };
        let (nx, ny) = match drag.axis {
            ScrollAxis::Vertical => (node.scroll.0, within(next, reach.height, Overflow::Scroll)),
            ScrollAxis::Horizontal => (within(next, reach.width, Overflow::Scroll), node.scroll.1),
        };
        if (nx, ny) == node.scroll {
            return false;
        }
        node.scroll = (nx, ny);
        self.metrics_dirty = true;
        self.dirty = true;
        if node.watched.contains(WatchFlags::SCROLL) {
            let sc = (nx, ny, reach.width, reach.height);
            if node.last_scroll != Some(sc) {
                node.last_scroll = Some(sc);
                self.pending_events
                    .push(CoreEvent::ScrollChanged(vec![NodeScroll {
                        id: drag.node,
                        scroll_x: nx,
                        scroll_y: ny,
                        reach_x: reach.width,
                        reach_y: reach.height,
                    }]));
            }
        }
        true
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<u32> {
        if self.painted_layers.is_empty() {
            for &id in self.painted.iter().rev() {
                let Some(&rect) = self.rects.get(&id) else {
                    continue;
                };
                if !point_in_rect(rect, x, y) {
                    continue;
                }
                if let Some(Some(clip)) = self.clips.get(&id)
                    && !point_in_rect(*clip, x, y)
                {
                    continue;
                }
                return Some(id);
            }
            return None;
        }
        for layer in self.painted_layers.iter().rev() {
            if let Some(hit_id) = self.layer_hits(layer, x, y) {
                return Some(hit_id);
            }
            if layer.modal {
                return None;
            }
        }
        None
    }

    fn set_hover(&mut self, next: Option<u32>) {
        if self.hovered == next {
            return;
        }
        let old = self.hovered;
        self.hovered = next;
        if self.watched_on_either_path(old, next, WatchFlags::HOVERED) {
            self.pending_events.push(CoreEvent::HoverTarget(next));
        }
    }

    fn set_press(&mut self, next: Option<u32>) {
        if self.pressed == next {
            return;
        }
        let old = self.pressed;
        self.pressed = next;
        if self.watched_on_either_path(old, next, WatchFlags::PRESSED) {
            self.pending_events.push(CoreEvent::PressTarget(next));
        }
    }

    fn set_focus_state(&mut self, next: Option<u32>, visible: bool, from_pointer: bool) {
        let next_vis = next.is_some() && visible;
        if self.focused == next && self.focus_visible == next_vis {
            return;
        }
        let old = self.focused;
        let old_vis = self.focus_visible;
        self.focused = next;
        self.focus_visible = next_vis;
        if old != next {
            if next.is_some() {
                self.reveal_focus = true;
                self.dirty = true;
            }
            // Focusing a field via keyboard or programmatic focus moves the
            // caret to the end of its editable text. Pointer focus skips this
            // because `select_with_at` / guest `onPointerDown` places the caret
            // at the click point.
            if !from_pointer
                && let Some(f) = next
                && let Some(field) = self.editable_in(f)
                && self.selection.is_none_or(|s| s.focus.node != field)
            {
                let end = self.length_of(field);
                self.set_selection(Some(Selected {
                    anchor: Place {
                        node: field,
                        index: end,
                    },
                    focus: Place {
                        node: field,
                        index: end,
                    },
                }));
                self.reveal = true;
                self.dirty = true;
            }
            if self.watched_on_either_path(old, next, WatchFlags::FOCUSED) {
                self.pending_events.push(CoreEvent::FocusTarget(next));
            }
        }
        if old_vis != next_vis
            && (self.watched_on_either_path(old, next, WatchFlags::FOCUS_VISIBLE)
                || self.path_watches(self.focused, WatchFlags::FOCUS_VISIBLE))
        {
            self.pending_events.push(CoreEvent::FocusVisible(next_vis));
        }
    }

    fn watched_on_either_path(&self, a: Option<u32>, b: Option<u32>, flag: WatchFlags) -> bool {
        self.path_watches(a, flag) || self.path_watches(b, flag)
    }

    fn path_watches(&self, start: Option<u32>, flag: WatchFlags) -> bool {
        let mut current = start;
        while let Some(id) = current {
            let Some(node) = self.nodes.get(&id) else {
                break;
            };
            if node.watched.contains(flag) {
                return true;
            }
            current = node.parent;
        }
        false
    }

    fn nearest_focusable(&self, start: Option<u32>) -> Option<u32> {
        let mut current = start;
        while let Some(id) = current {
            let node = self.nodes.get(&id)?;
            if node.focusable {
                return Some(id);
            }
            current = node.parent;
        }
        None
    }

    fn scrollbar_thumb_color(&self, id: u32) -> Color {
        let mut cur = Some(id);
        while let Some(nid) = cur {
            let Some(node) = self.nodes.get(&nid) else {
                break;
            };
            if let NodeStyle::Fill(fill) = &node.style
                && let Some(bg) = fill.background
                && bg.a > 0.05
            {
                let luma = 0.2126 * bg.r + 0.7152 * bg.g + 0.0722 * bg.b;
                return if luma < 0.45 {
                    THUMB_LIGHT
                } else {
                    THUMB_DARK
                };
            }
            cur = node.parent;
        }
        THUMB_DARK
    }

    fn focus_order(&self) -> Vec<u32> {
        let mut out = Vec::new();
        let overlays = self.sorted_overlays();
        if let Some(modal_pos) = overlays.iter().rposition(|(_, spec)| spec.modal) {
            for &(ov_id, _) in &overlays[modal_pos..] {
                self.collect_focusable(ov_id, &mut out);
            }
            return out;
        }
        if let Some(root) = self.root {
            self.collect_focusable(root, &mut out);
        }
        for (ov_id, _) in overlays {
            self.collect_focusable(ov_id, &mut out);
        }
        out
    }

    fn collect_focusable(&self, id: u32, out: &mut Vec<u32>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        if node.focusable {
            out.push(id);
        }
        for &child in &node.children {
            self.collect_focusable(child, out);
        }
    }

    fn scroll_from(&mut self, target: u32, dx: f32, dy: f32) -> bool {
        let mut current = Some(target);
        let mut scrolled_changes = Vec::new();
        let mut moved = false;
        let mut rem_dx = dx;
        let mut rem_dy = dy;
        while let Some(id) = current {
            let Some(node) = self.nodes.get_mut(&id) else {
                break;
            };
            let parent = node.parent;
            // Inline flow children (e.g. text/link/code spans inside Flow
            // containers) are hit-tested via `flow_span_rects` and do not have
            // their own layout `reaches` entry; walk up to their parent block.
            let Some(reach) = self.reaches.get(&id).copied() else {
                current = parent;
                continue;
            };
            let nx = if rem_dx != 0.0
                && node.own_box.overflow_x == Overflow::Scroll
                && reach.width > 0.0
            {
                within(node.scroll.0 + rem_dx, reach.width, Overflow::Scroll)
            } else {
                node.scroll.0
            };
            let ny = if rem_dy != 0.0
                && node.own_box.overflow_y == Overflow::Scroll
                && reach.height > 0.0
            {
                within(node.scroll.1 + rem_dy, reach.height, Overflow::Scroll)
            } else {
                node.scroll.1
            };
            let moved_x = nx != node.scroll.0;
            let moved_y = ny != node.scroll.1;
            if moved_x || moved_y {
                node.scroll = (nx, ny);
                moved = true;
                self.metrics_dirty = true;
                if node.watched.contains(WatchFlags::SCROLL) {
                    let sc = (nx, ny, reach.width, reach.height);
                    if node.last_scroll != Some(sc) {
                        node.last_scroll = Some(sc);
                        scrolled_changes.push(NodeScroll {
                            id,
                            scroll_x: nx,
                            scroll_y: ny,
                            reach_x: reach.width,
                            reach_y: reach.height,
                        });
                    }
                }
                if moved_x {
                    rem_dx = 0.0;
                }
                if moved_y {
                    rem_dy = 0.0;
                }
                if rem_dx == 0.0 && rem_dy == 0.0 {
                    break;
                }
            }
            current = parent;
        }
        if !scrolled_changes.is_empty() {
            self.pending_events
                .push(CoreEvent::ScrollChanged(scrolled_changes));
        }
        moved
    }

    fn is_at_or_beneath(&self, node: u32, above: Option<u32>) -> bool {
        let Some(target) = above else {
            return false;
        };
        let mut cur = Some(node);
        while let Some(id) = cur {
            if id == target {
                return true;
            }
            cur = self.nodes.get(&id).and_then(|n| n.parent);
        }
        false
    }

    fn content_of(&self, id: u32) -> Option<&str> {
        let node = self.nodes.get(&id)?;
        if node.layout.flow().is_some() {
            // A span's text is its part of the text of the lines it is in.
            match self.flow_above(id) {
                Some(container) => {
                    let lines = self.nodes.get(&container)?;
                    let (_, start, end) = lines
                        .flow_child_ranges
                        .iter()
                        .copied()
                        .find(|&(inline, _, _)| inline == id)?;
                    lines.joined.get(start as usize..end as usize)
                }
                None => Some(&node.joined),
            }
        } else if let NodeStyle::Text(tc) = &node.style {
            Some(&tc.content)
        } else {
            None
        }
    }

    fn length_of(&self, id: u32) -> u32 {
        self.content_of(id).map_or(0, |s| s.len() as u32)
    }

    fn set_selection(&mut self, to: Option<Selected>) -> bool {
        if self.selection == to {
            return false;
        }
        self.selection = to;
        self.dirty = true;
        true
    }

    fn keep_selection_in_text(&mut self) {
        let Some(sel) = self.selection else {
            return;
        };
        let clamp = |p: Place| -> Option<Place> {
            let content = self.content_of(p.node)?;
            let mut idx = (p.index as usize).min(content.len());
            while idx > 0 && !content.is_char_boundary(idx) {
                idx -= 1;
            }
            Some(Place {
                node: p.node,
                index: idx as u32,
            })
        };
        self.selection = clamp(sel.anchor).zip(clamp(sel.focus)).map(|(anchor, focus)| Selected {
            anchor,
            focus,
        });
    }

    fn is_selectable_text(&self, id: u32) -> bool {
        let Some(node) = self.nodes.get(&id) else {
            return false;
        };
        node.run.is_some() && !node.editable && !node.unselectable
    }

    fn text_order(&self) -> Vec<u32> {
        let mut out = Vec::new();
        if let Some(root) = self.root {
            self.collect_selectable_text(root, &mut out);
        }
        out
    }

    fn collect_selectable_text(&self, id: u32, out: &mut Vec<u32>) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        if self.is_selectable_text(id) {
            out.push(id);
        }
        if node.layout.flow().is_none() {
            for &child in &node.children {
                self.collect_selectable_text(child, out);
            }
        }
    }

    fn selected_ranges(&self) -> Vec<(u32, u32, u32, Option<u32>)> {
        let Some(sel) = self.selection else {
            return Vec::new();
        };
        if sel.anchor.node == sel.focus.node {
            let (from, to) = if sel.anchor.index <= sel.focus.index {
                (sel.anchor.index, sel.focus.index)
            } else {
                (sel.focus.index, sel.anchor.index)
            };
            return vec![(sel.anchor.node, from, to, Some(sel.focus.index))];
        }
        let order = self.text_order();
        let (Some(a_pos), Some(f_pos)) = (
            order.iter().position(|id| *id == sel.anchor.node),
            order.iter().position(|id| *id == sel.focus.node),
        ) else {
            return Vec::new();
        };
        let (start_pos, start_idx, end_pos, end_idx) = if a_pos <= f_pos {
            (a_pos, sel.anchor.index, f_pos, sel.focus.index)
        } else {
            (f_pos, sel.focus.index, a_pos, sel.anchor.index)
        };
        let mut out = Vec::new();
        for (pos, &id) in order[start_pos..=end_pos].iter().enumerate() {
            let abs = start_pos + pos;
            let from = if abs == start_pos { start_idx } else { 0 };
            let to = if abs == end_pos {
                end_idx
            } else {
                self.length_of(id)
            };
            let caret = (id == sel.focus.node).then_some(sel.focus.index);
            out.push((id, from, to, caret));
        }
        out
    }

    fn editable_in(&self, id: u32) -> Option<u32> {
        let node = self.nodes.get(&id)?;
        if node.editable && node.run.is_some() {
            return Some(id);
        }
        for &child in &node.children {
            if let Some(found) = self.editable_in(child) {
                return Some(found);
            }
        }
        None
    }

    fn field_at(&self, target: Option<u32>) -> Option<u32> {
        let mut cur = target;
        while let Some(id) = cur {
            let node = self.nodes.get(&id)?;
            if node.editable && node.run.is_some() {
                return Some(id);
            }
            if node.focusable
                && let Some(ed) = self.editable_in(id)
            {
                return Some(ed);
            }
            cur = node.parent;
        }
        None
    }

    fn place_at(&self, id: u32, x: f32, y: f32, text: &TextEngine) -> Option<Place> {
        let node = self.nodes.get(&id)?;
        let run = node.run?;
        let drect = self.design_rects.get(&id)?;
        let xf = self.transforms.get(&id).copied().unwrap_or_default();
        let (dx, dy) = xf.inv_point(x, y);
        let lx = dx - drect.x - node.own_box.padding.left;
        let ly = dy - drect.y - node.own_box.padding.top;
        Some(Place {
            node: id,
            index: text.index_at(run, lx, ly),
        })
    }

    fn nearest_place(&self, x: f32, y: f32, text: &TextEngine) -> Option<Place> {
        let mut best: Option<(f32, u32)> = None;
        for &id in &self.painted {
            if !self.is_selectable_text(id) {
                continue;
            }
            let Some(&rect) = self.rects.get(&id) else {
                continue;
            };
            let dx = if x < rect.x {
                rect.x - x
            } else if x > rect.x + rect.width {
                x - (rect.x + rect.width)
            } else {
                0.0
            };
            let dy = if y < rect.y {
                rect.y - y
            } else if y > rect.y + rect.height {
                y - (rect.y + rect.height)
            } else {
                0.0
            };
            let dist = dx * dx + dy * dy;
            if best.is_none_or(|(b, _)| dist < b) {
                best = Some((dist, id));
            }
        }
        let (_, id) = best?;
        self.place_at(id, x, y, text)
    }

    fn select_with_at(&mut self, input: PointerInput, text: &TextEngine, click_count: u8) -> bool {
        match input {
            PointerInput::Button {
                x,
                y,
                button: 0,
                down: true,
            } => {
                let count = click_count.max(1);
                self.selecting = None;
                self.selected_before = Some(self.selection);
                let field = self.field_at(self.pressed);
                let at = match (field, self.pressed) {
                    (Some(field), _) => self.place_at(field, x, y, text),
                    (None, Some(target))
                        if self.nodes.get(&target).is_some_and(|n| n.unselectable) =>
                    {
                        return false;
                    }
                    (None, _) => self.nearest_place(x, y, text),
                };
                let Some(at) = at else {
                    return self.set_selection(None);
                };
                let run = self.nodes.get(&at.node).and_then(|n| n.run);
                let ends = |start: u32, end: u32| Selected {
                    anchor: Place {
                        node: at.node,
                        index: start,
                    },
                    focus: Place {
                        node: at.node,
                        index: end,
                    },
                };
                let begun = self.selection.filter(|s| match field {
                    Some(field) => s.anchor.node == field,
                    None => self.is_selectable_text(s.anchor.node),
                });
                let to = match (count, run) {
                    (1, _) => Selected {
                        anchor: match begun {
                            Some(b) if self.shift => b.anchor,
                            _ => at,
                        },
                        focus: at,
                    },
                    (2, Some(run)) => {
                        let (start, end) = text.word_at(run, at.index);
                        ends(start, end)
                    }
                    _ => ends(0, self.length_of(at.node)),
                };
                self.selecting = (count == 1).then_some(match field {
                    Some(field) => Selecting::Field(field),
                    None => Selecting::Window,
                });
                self.set_selection(Some(to))
            }
            PointerInput::Button {
                button: 0,
                down: false,
                ..
            } => {
                self.selecting = None;
                self.selected_before = None;
                false
            }
            PointerInput::Moved { x, y } => {
                let (Some(selecting), Some(selected)) = (self.selecting, self.selection) else {
                    return false;
                };
                let focus = match selecting {
                    Selecting::Field(field) => self.place_at(field, x, y, text),
                    Selecting::Window => self.nearest_place(x, y, text),
                };
                let Some(focus) = focus else {
                    return false;
                };
                self.set_selection(Some(Selected { focus, ..selected }))
            }
            _ => false,
        }
    }

    fn count_press(&mut self, x: f32, y: f32, now_ms: f64) -> u8 {
        let again = self.pressed_last.filter(|last| {
            let elapsed = now_ms - last.at_ms;
            elapsed >= 0.0
                && elapsed <= PRESS_AGAIN_WITHIN_MS
                && (x - last.x).abs() <= PRESS_AGAIN_NEAR
                && (y - last.y).abs() <= PRESS_AGAIN_NEAR
        });
        let count = again.map_or(1, |last| last.count.saturating_add(1));
        self.pressed_last = Some(Press {
            at_ms: now_ms,
            x,
            y,
            count,
        });
        count
    }

    fn bring_focused_into_sight(&mut self, placed: &[Placed], position_of: &HashMap<u32, u32>) {
        let Some(focused_id) = self.focused else {
            return;
        };
        let target_id = match position_of.get(&focused_id) {
            Some(_) => focused_id,
            None => match self.flow_above(focused_id) {
                Some(flow) => flow,
                None => return,
            },
        };
        let Some(&pos) = position_of.get(&target_id) else {
            return;
        };
        let own = placed[pos as usize].rect;
        let (left, top) = (own.x, own.y);
        let (right, bottom) = (own.x + own.width, own.y + own.height);

        let mut above = self.nodes.get(&target_id).and_then(|n| n.parent);
        while let Some(id) = above {
            let Some(outer) = self.nodes.get_mut(&id) else {
                break;
            };
            above = outer.parent;
            let Some(&outer_pos) = position_of.get(&id) else {
                continue;
            };
            let Placed { rect: frame, reach } = placed[outer_pos as usize];
            let padding = outer.own_box.padding;
            if outer.own_box.overflow_x != Overflow::Clip && reach.width > 0.0 {
                let (start, extent) = (
                    frame.x + padding.left,
                    (frame.width - padding.left - padding.right).max(0.0),
                );
                outer.scroll.0 = within(
                    shown(outer.scroll.0, left, right, start, extent),
                    reach.width,
                    outer.own_box.overflow_x,
                );
            }
            if outer.own_box.overflow_y != Overflow::Clip && reach.height > 0.0 {
                let (start, extent) = (
                    frame.y + padding.top,
                    (frame.height - padding.top - padding.bottom).max(0.0),
                );
                outer.scroll.1 = within(
                    shown(outer.scroll.1, top, bottom, start, extent),
                    reach.height,
                    outer.own_box.overflow_y,
                );
            }
        }
    }

    fn bring_caret_into_sight(
        &mut self,
        placed: &[Placed],
        position_of: &HashMap<u32, u32>,
        text: &TextEngine,
    ) {
        let Some(at) = self.selection.map(|s| s.focus) else {
            return;
        };
        let Some(held) = self.nodes.get(&at.node) else {
            return;
        };
        let (Some(run), Some(&pos)) = (held.run, position_of.get(&at.node)) else {
            return;
        };
        let own = placed[pos as usize].rect;
        let Some(caret) = text.caret(run, at.index, CARET_WIDTH) else {
            return;
        };
        let inset = held.own_box.padding;
        let (left, top) = (own.x + inset.left + caret.x, own.y + inset.top + caret.y);
        let (right, bottom) = (left + caret.width, top + caret.height);

        let (mut across, mut down) = (false, false);
        let mut above = held.parent;
        while let Some(id) = above {
            if across && down {
                break;
            }
            let Some(outer) = self.nodes.get_mut(&id) else {
                break;
            };
            above = outer.parent;
            let Some(&outer_pos) = position_of.get(&id) else {
                continue;
            };
            let frame = placed[outer_pos as usize].rect;
            let padding = outer.own_box.padding;
            if !across && outer.own_box.overflow_x != Overflow::Clip {
                let (start, extent) = (
                    frame.x + padding.left,
                    frame.width - padding.left - padding.right,
                );
                outer.scroll.0 = shown(outer.scroll.0, left, right, start, extent);
                across = true;
            }
            if !down && outer.own_box.overflow_y != Overflow::Clip {
                let (start, extent) = (
                    frame.y + padding.top,
                    frame.height - padding.top - padding.bottom,
                );
                outer.scroll.1 = shown(outer.scroll.1, top, bottom, start, extent);
                down = true;
            }
        }
    }
}

fn thumb(extent: f32, reach: f32, scroll: f32) -> (f32, f32) {
    let track = (extent - 2.0 * THUMB_INSET).max(0.0);
    let total = extent + reach;
    let length = (track * extent / total).max(20.0).min(track);
    let travel = (track - length).max(0.0);
    let at = THUMB_INSET + travel * (scroll / reach);
    (at, length)
}

fn within(scroll: f32, reach: f32, overflow: Overflow) -> f32 {
    if overflow == Overflow::Clip || reach <= 0.0 {
        0.0
    } else {
        scroll.clamp(0.0, reach)
    }
}

fn shown(scroll: f32, near: f32, far: f32, start: f32, extent: f32) -> f32 {
    let end = start + extent;
    if far - scroll > end {
        far - end
    } else if near - scroll < start {
        near - start
    } else {
        scroll
    }
}

fn plain(bounds: Rect, color: Color) -> Command {
    Command::Quad(Quad::plain(bounds, color))
}

fn plain_with_opacity(bounds: Rect, color: Color, opacity: f32) -> Command {
    Command::Quad(Quad {
        opacity,
        ..Quad::plain(bounds, color)
    })
}

/// Compute pixel-distance measurement guides between `from` and `to` (or
/// between `from` and `viewport` when comparing identical boxes).
pub fn compute_measurement_guides(
    from: Rect,
    to: Rect,
    viewport: Size,
) -> Vec<MeasureGuide> {
    const EPS: f32 = 0.5;
    let same = (from.x - to.x).abs() < EPS
        && (from.y - to.y).abs() < EPS
        && (from.width - to.width).abs() < EPS
        && (from.height - to.height).abs() < EPS;
    let target = if same {
        Rect {
            x: 0.0,
            y: 0.0,
            width: viewport.width,
            height: viewport.height,
        }
    } else {
        to
    };

    let mut guides = Vec::new();
    let from_in_target = contains(target, from);
    let target_in_from = !from_in_target && contains(from, target);

    if from_in_target || target_in_from {
        let (inner, outer) = if from_in_target {
            (from, target)
        } else {
            (target, from)
        };
        let cx = inner.x + inner.width * 0.5;
        let cy = inner.y + inner.height * 0.5;
        let top = (inner.y - outer.y).max(0.0);
        let bottom = ((outer.y + outer.height) - (inner.y + inner.height)).max(0.0);
        let left = (inner.x - outer.x).max(0.0);
        let right = ((outer.x + outer.width) - (inner.x + inner.width)).max(0.0);
        if top >= EPS {
            guides.push(MeasureGuide {
                start_x: cx,
                start_y: outer.y,
                end_x: cx,
                end_y: inner.y,
                distance: top,
                horizontal: false,
            });
        }
        if bottom >= EPS {
            guides.push(MeasureGuide {
                start_x: cx,
                start_y: inner.y + inner.height,
                end_x: cx,
                end_y: outer.y + outer.height,
                distance: bottom,
                horizontal: false,
            });
        }
        if left >= EPS {
            guides.push(MeasureGuide {
                start_x: outer.x,
                start_y: cy,
                end_x: inner.x,
                end_y: cy,
                distance: left,
                horizontal: true,
            });
        }
        if right >= EPS {
            guides.push(MeasureGuide {
                start_x: inner.x + inner.width,
                start_y: cy,
                end_x: outer.x + outer.width,
                end_y: cy,
                distance: right,
                horizontal: true,
            });
        }
        return guides;
    }

    let from_right = from.x + from.width;
    let target_right = target.x + target.width;
    let from_bottom = from.y + from.height;
    let target_bottom = target.y + target.height;

    let overlap_y0 = from.y.max(target.y);
    let overlap_y1 = from_bottom.min(target_bottom);
    let guide_y = if overlap_y1 > overlap_y0 {
        (overlap_y0 + overlap_y1) * 0.5
    } else {
        from.y + from.height * 0.5
    };

    let overlap_x0 = from.x.max(target.x);
    let overlap_x1 = from_right.min(target_right);
    let guide_x = if overlap_x1 > overlap_x0 {
        (overlap_x0 + overlap_x1) * 0.5
    } else {
        from.x + from.width * 0.5
    };

    let mut separated = false;
    if target.x >= from_right + EPS {
        separated = true;
        guides.push(MeasureGuide {
            start_x: from_right,
            start_y: guide_y,
            end_x: target.x,
            end_y: guide_y,
            distance: target.x - from_right,
            horizontal: true,
        });
    } else if from.x >= target_right + EPS {
        separated = true;
        guides.push(MeasureGuide {
            start_x: target_right,
            start_y: guide_y,
            end_x: from.x,
            end_y: guide_y,
            distance: from.x - target_right,
            horizontal: true,
        });
    }

    if target.y >= from_bottom + EPS {
        separated = true;
        guides.push(MeasureGuide {
            start_x: guide_x,
            start_y: from_bottom,
            end_x: guide_x,
            end_y: target.y,
            distance: target.y - from_bottom,
            horizontal: false,
        });
    } else if from.y >= target_bottom + EPS {
        separated = true;
        guides.push(MeasureGuide {
            start_x: guide_x,
            start_y: target_bottom,
            end_x: guide_x,
            end_y: from.y,
            distance: from.y - target_bottom,
            horizontal: false,
        });
    }

    if !separated {
        let dx = (target.x - from.x).abs();
        let dy = (target.y - from.y).abs();
        if dx >= EPS {
            guides.push(MeasureGuide {
                start_x: from.x.min(target.x),
                start_y: guide_y,
                end_x: from.x.max(target.x),
                end_y: guide_y,
                distance: dx,
                horizontal: true,
            });
        }
        if dy >= EPS {
            guides.push(MeasureGuide {
                start_x: guide_x,
                start_y: from.y.min(target.y),
                end_x: guide_x,
                end_y: from.y.max(target.y),
                distance: dy,
                horizontal: false,
            });
        }
    }

    guides
}

impl RenderCore {
    fn emit_active_inspect_overlays(
        &mut self,
        available: Size,
        text: &mut TextEngine,
        commands: &mut Vec<Command>,
    ) {
        let selected_id = self.inspect.selected;
        let hovered_id = self.inspect.hovered;

        if let Some(sid) = selected_id
            && let (Some(&srect), Some(snode)) = (self.rects.get(&sid), self.nodes.get(&sid))
        {
            if hovered_id == Some(sid) || hovered_id.is_none() {
                let label = format_inspect_badge(sid, self.kind_of(sid, snode), snode, srect);
                emit_inspect_box_model(
                    commands,
                    text,
                    &mut self.inspect_label_runs,
                    srect,
                    snode.own_box.padding,
                    snode.own_box.margin,
                    INSPECT_SELECTED_OUTLINE,
                    available,
                    Some(&label),
                );
            } else {
                commands.push(Command::Quad(Quad {
                    bounds: srect,
                    background: None,
                    border_color: Some(INSPECT_SELECTED_OUTLINE),
                    border_colors: None,
                    border_width: 2.0,
                    border_widths: None,
                    corner_radius: 0.0,
                    corner_radii: None,
                    opacity: 1.0,
                    shadow: None,
                    outline: None,
                }));
            }
        }

        if let Some(hid) = hovered_id
            && hovered_id != selected_id
            && let (Some(&hrect), Some(hnode)) = (self.rects.get(&hid), self.nodes.get(&hid))
        {
            let label = format_inspect_badge(hid, self.kind_of(hid, hnode), hnode, hrect);
            emit_inspect_box_model(
                commands,
                text,
                &mut self.inspect_label_runs,
                hrect,
                hnode.own_box.padding,
                hnode.own_box.margin,
                INSPECT_OUTLINE,
                available,
                Some(&label),
            );
        }

        if self.inspect.measure
            && let Some(from_id) = selected_id.or(hovered_id)
            && let Some(&from_rect) = self.rects.get(&from_id)
        {
            let to_rect = match (selected_id, hovered_id) {
                (Some(sid), Some(hid)) if sid != hid => {
                    self.rects.get(&hid).copied().unwrap_or(from_rect)
                }
                _ => self
                    .nodes
                    .get(&from_id)
                    .and_then(|n| n.parent)
                    .and_then(|pid| self.rects.get(&pid).copied())
                    .unwrap_or(Rect {
                        x: 0.0,
                        y: 0.0,
                        width: available.width,
                        height: available.height,
                    }),
            };
            let guides = compute_measurement_guides(from_rect, to_rect, available);
            emit_measurement_guides(
                commands,
                text,
                &mut self.inspect_label_runs,
                &guides,
                available,
            );
        }
    }
}

fn node_kind_label(node: &RenderNode) -> &'static str {
    match (&node.style, node.layout) {
        (NodeStyle::Text(_), _) => "text",
        (NodeStyle::Vector(_), _) => "vector",
        (NodeStyle::Image(_), _) => "image",
        (_, Layout::Flow(_)) => "flow",
        _ => "box",
    }
}

fn format_inspect_badge(id: u32, kind: &str, node: &RenderNode, rect: Rect) -> String {
    let role_prefix = node
        .semantics
        .as_ref()
        .filter(|s| s.role != crate::types::Role::None)
        .map(|s| s.role.as_aria_str());
    let w = format_px_num(rect.width);
    let h = format_px_num(rect.height);
    match role_prefix {
        Some(role) => format!("{role} #{id} ({w}x{h})"),
        None => format!("{kind} #{id} ({w}x{h})"),
    }
}

fn format_px_num(v: f32) -> String {
    let rounded = v.round();
    if (v - rounded).abs() < 0.05 {
        format!("{}", rounded as i32)
    } else {
        format!("{v:.1}")
    }
}

fn emit_inspect_label(
    commands: &mut Vec<Command>,
    text: &mut TextEngine,
    runs: &mut Vec<u32>,
    label: &str,
    anchor_x: f32,
    anchor_y: f32,
    bg: Color,
    viewport: Size,
) {
    let style = TextStyle {
        size: 11.0,
        weight: 600,
        color: INSPECT_BADGE_FG,
        ..TextStyle::default()
    };
    let run_id = text.register_run(label, &style);
    let measured = text.measure_run(run_id, None);
    runs.push(run_id);

    let pad_x = 5.0;
    let pad_y = 2.0;
    let pill_w = measured.width + pad_x * 2.0;
    let pill_h = measured.height + pad_y * 2.0;
    let x = anchor_x.clamp(2.0, (viewport.width - pill_w - 2.0).max(2.0));
    let y = anchor_y.clamp(2.0, (viewport.height - pill_h - 2.0).max(2.0));

    commands.push(Command::Quad(Quad {
        bounds: Rect {
            x,
            y,
            width: pill_w,
            height: pill_h,
        },
        background: Some(bg),
        border_color: None,
        border_colors: None,
        border_width: 0.0,
        border_widths: None,
        corner_radius: 4.0,
        corner_radii: None,
        opacity: 1.0,
        shadow: None,
        outline: None,
    }));
    commands.push(Command::Glyphs(Glyphs {
        run: run_id,
        x: x + pad_x,
        y: y + pad_y,
        opacity: 1.0,
    }));
}

#[allow(clippy::too_many_arguments)]
fn emit_inspect_box_model(
    commands: &mut Vec<Command>,
    text: &mut TextEngine,
    runs: &mut Vec<u32>,
    rect: Rect,
    padding: Edges,
    margin: Edges,
    outline: Color,
    viewport: Size,
    badge: Option<&str>,
) {
    let mt = margin.top.max(0.0);
    let mb = margin.bottom.max(0.0);
    let ml = margin.left.max(0.0);
    let mr = margin.right.max(0.0);

    if mt > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x - ml,
                y: rect.y - mt,
                width: rect.width + ml + mr,
                height: mt,
            },
            INSPECT_MARGIN,
        ));
    }
    if mb > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x - ml,
                y: rect.y + rect.height,
                width: rect.width + ml + mr,
                height: mb,
            },
            INSPECT_MARGIN,
        ));
    }
    if ml > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x - ml,
                y: rect.y,
                width: ml,
                height: rect.height,
            },
            INSPECT_MARGIN,
        ));
    }
    if mr > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x + rect.width,
                y: rect.y,
                width: mr,
                height: rect.height,
            },
            INSPECT_MARGIN,
        ));
    }

    let pt = padding.top.clamp(0.0, rect.height);
    let pb = padding.bottom.clamp(0.0, (rect.height - pt).max(0.0));
    let pl = padding.left.clamp(0.0, rect.width);
    let pr = padding.right.clamp(0.0, (rect.width - pl).max(0.0));

    let content = Rect {
        x: rect.x + pl,
        y: rect.y + pt,
        width: (rect.width - pl - pr).max(0.0),
        height: (rect.height - pt - pb).max(0.0),
    };

    if pt > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x,
                y: rect.y,
                width: rect.width,
                height: pt,
            },
            INSPECT_PADDING,
        ));
    }
    if pb > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x,
                y: rect.y + rect.height - pb,
                width: rect.width,
                height: pb,
            },
            INSPECT_PADDING,
        ));
    }
    if pl > 0.0 && content.height > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x,
                y: content.y,
                width: pl,
                height: content.height,
            },
            INSPECT_PADDING,
        ));
    }
    if pr > 0.0 && content.height > 0.0 {
        commands.push(plain(
            Rect {
                x: rect.x + rect.width - pr,
                y: content.y,
                width: pr,
                height: content.height,
            },
            INSPECT_PADDING,
        ));
    }
    if content.width > 0.0 && content.height > 0.0 {
        commands.push(plain(content, INSPECT_CONTENT));
    }
    commands.push(Command::Quad(Quad {
        bounds: rect,
        background: None,
        border_color: Some(outline),
        border_colors: None,
        border_width: 1.5,
        border_widths: None,
        corner_radius: 0.0,
        corner_radii: None,
        opacity: 1.0,
        shadow: None,
        outline: None,
    }));

    if let Some(label) = badge {
        let preferred_y = if rect.y >= 24.0 {
            rect.y - 22.0
        } else {
            rect.y + rect.height + 4.0
        };
        emit_inspect_label(
            commands,
            text,
            runs,
            label,
            rect.x,
            preferred_y,
            INSPECT_BADGE_BG,
            viewport,
        );
    }
}

fn emit_measurement_guides(
    commands: &mut Vec<Command>,
    text: &mut TextEngine,
    runs: &mut Vec<u32>,
    guides: &[MeasureGuide],
    viewport: Size,
) {
    const CAP_HALF: f32 = 3.5;
    for g in guides {
        if g.horizontal {
            let x0 = g.start_x.min(g.end_x);
            let x1 = g.start_x.max(g.end_x);
            let w = (x1 - x0).max(1.0);
            commands.push(plain(
                Rect {
                    x: x0,
                    y: g.start_y - 0.5,
                    width: w,
                    height: 1.0,
                },
                INSPECT_MEASURE,
            ));
            for cap_x in [x0, x1] {
                commands.push(plain(
                    Rect {
                        x: cap_x - 0.5,
                        y: g.start_y - CAP_HALF,
                        width: 1.0,
                        height: CAP_HALF * 2.0,
                    },
                    INSPECT_MEASURE,
                ));
            }
            if g.distance >= 12.0 {
                let label = format!("{}px", format_px_num(g.distance));
                let mid_x = (x0 + x1) * 0.5 - 14.0;
                emit_inspect_label(
                    commands,
                    text,
                    runs,
                    &label,
                    mid_x,
                    g.start_y - 19.0,
                    INSPECT_MEASURE,
                    viewport,
                );
            }
        } else {
            let y0 = g.start_y.min(g.end_y);
            let y1 = g.start_y.max(g.end_y);
            let h = (y1 - y0).max(1.0);
            commands.push(plain(
                Rect {
                    x: g.start_x - 0.5,
                    y: y0,
                    width: 1.0,
                    height: h,
                },
                INSPECT_MEASURE,
            ));
            for cap_y in [y0, y1] {
                commands.push(plain(
                    Rect {
                        x: g.start_x - CAP_HALF,
                        y: cap_y - 0.5,
                        width: CAP_HALF * 2.0,
                        height: 1.0,
                    },
                    INSPECT_MEASURE,
                ));
            }
            if g.distance >= 12.0 {
                let label = format!("{}px", format_px_num(g.distance));
                let mid_y = (y0 + y1) * 0.5 - 8.0;
                emit_inspect_label(
                    commands,
                    text,
                    runs,
                    &label,
                    g.start_x + 5.0,
                    mid_y,
                    INSPECT_MEASURE,
                    viewport,
                );
            }
        }
    }
}

fn contains(outer: Rect, inner: Rect) -> bool {
    const SLOP: f32 = 0.5;
    inner.x + SLOP >= outer.x
        && inner.y + SLOP >= outer.y
        && inner.x + inner.width <= outer.x + outer.width + SLOP
        && inner.y + inner.height <= outer.y + outer.height + SLOP
}

fn cut_clip(clip: Option<ClipRect>, inner: ClipRect, narrows: bool) -> Option<ClipRect> {
    if !narrows {
        return clip;
    }
    Some(match clip {
        None => inner,
        Some(c) => {
            let x = c.rect.x.max(inner.rect.x);
            let y = c.rect.y.max(inner.rect.y);
            let right = (c.rect.x + c.rect.width).min(inner.rect.x + inner.rect.width);
            let bottom = (c.rect.y + c.rect.height).min(inner.rect.y + inner.rect.height);
            let rect = Rect {
                x,
                y,
                width: (right - x).max(0.0),
                height: (bottom - y).max(0.0),
            };
            // Preserve the inner box's rounded corners when its corners coincide
            // with the intersected edges, otherwise fall back to the outer radii.
            let radii = Corners {
                top_left: if (x - inner.rect.x).abs() < 0.5 && (y - inner.rect.y).abs() < 0.5 {
                    inner.radii.top_left.max(c.radii.top_left)
                } else if (x - c.rect.x).abs() < 0.5 && (y - c.rect.y).abs() < 0.5 {
                    c.radii.top_left
                } else {
                    0.0
                },
                top_right: if (right - (inner.rect.x + inner.rect.width)).abs() < 0.5
                    && (y - inner.rect.y).abs() < 0.5
                {
                    inner.radii.top_right.max(c.radii.top_right)
                } else if (right - (c.rect.x + c.rect.width)).abs() < 0.5
                    && (y - c.rect.y).abs() < 0.5
                {
                    c.radii.top_right
                } else {
                    0.0
                },
                bottom_right: if (right - (inner.rect.x + inner.rect.width)).abs() < 0.5
                    && (bottom - (inner.rect.y + inner.rect.height)).abs() < 0.5
                {
                    inner.radii.bottom_right.max(c.radii.bottom_right)
                } else if (right - (c.rect.x + c.rect.width)).abs() < 0.5
                    && (bottom - (c.rect.y + c.rect.height)).abs() < 0.5
                {
                    c.radii.bottom_right
                } else {
                    0.0
                },
                bottom_left: if (x - inner.rect.x).abs() < 0.5
                    && (bottom - (inner.rect.y + inner.rect.height)).abs() < 0.5
                {
                    inner.radii.bottom_left.max(c.radii.bottom_left)
                } else if (x - c.rect.x).abs() < 0.5
                    && (bottom - (c.rect.y + c.rect.height)).abs() < 0.5
                {
                    c.radii.bottom_left
                } else {
                    0.0
                },
            };
            ClipRect { rect, radii }
        }
    })
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
}

fn point_in_rect(r: Rect, x: f32, y: f32) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

fn content_rect(rect: Rect, padding: Edges) -> Rect {
    Rect {
        x: rect.x + padding.left,
        y: rect.y + padding.top,
        width: (rect.width - padding.left - padding.right).max(0.0),
        height: (rect.height - padding.top - padding.bottom).max(0.0),
    }
}

fn union_rects(rects: &[Rect]) -> Option<Rect> {
    let first = rects.first().copied()?;
    let mut left = first.x;
    let mut top = first.y;
    let mut right = first.x + first.width;
    let mut bottom = first.y + first.height;
    for r in &rects[1..] {
        left = left.min(r.x);
        top = top.min(r.y);
        right = right.max(r.x + r.width);
        bottom = bottom.max(r.y + r.height);
    }
    Some(Rect {
        x: left,
        y: top,
        width: (right - left).max(0.0),
        height: (bottom - top).max(0.0),
    })
}

fn caret_cmd_rect(text: &TextEngine, run: u32, content: &str, caret: TextCaret) -> Option<Rect> {
    let idx = (caret.offset as usize).min(content.len());
    match caret.style {
        CaretStyle::Bar => text.caret(run, idx as u32, CARET_WIDTH),
        CaretStyle::Block | CaretStyle::Underline => {
            let mut next = idx;
            if next < content.len() {
                while next < content.len() && !content.is_char_boundary(next) {
                    next += 1;
                }
                if let Some(ch) = content[next..].chars().next() {
                    next += ch.len_utf8();
                }
            }
            let base = if next > idx {
                text.selection(run, idx as u32, next as u32)
                    .into_iter()
                    .next()
                    .map(|mut r| {
                        r.width = r.width.max(4.0);
                        r
                    })
                    .or_else(|| text.caret(run, idx as u32, 8.0))
            } else {
                text.caret(run, idx as u32, 8.0)
            }?;
            match caret.style {
                CaretStyle::Block => Some(base),
                CaretStyle::Underline => Some(Rect {
                    x: base.x,
                    y: base.y + (base.height - 2.0).max(0.0),
                    width: base.width,
                    height: 2.0_f32.min(base.height),
                }),
                CaretStyle::Bar => Some(base),
            }
        }
    }
}

fn placement_xy(
    a: Rect,
    ow: f32,
    oh: f32,
    p: Placement,
    main_off: f32,
    cross_off: f32,
) -> (f32, f32) {
    match p {
        Placement::TopStart => (a.x + cross_off, a.y - main_off - oh),
        Placement::TopCenter => (a.x + (a.width - ow) * 0.5 + cross_off, a.y - main_off - oh),
        Placement::TopEnd => (a.x + a.width - ow + cross_off, a.y - main_off - oh),
        Placement::BottomStart => (a.x + cross_off, a.y + a.height + main_off),
        Placement::BottomCenter => (
            a.x + (a.width - ow) * 0.5 + cross_off,
            a.y + a.height + main_off,
        ),
        Placement::BottomEnd => (a.x + a.width - ow + cross_off, a.y + a.height + main_off),
        Placement::LeftStart => (a.x - main_off - ow, a.y + cross_off),
        Placement::LeftCenter => (a.x - main_off - ow, a.y + (a.height - oh) * 0.5 + cross_off),
        Placement::LeftEnd => (a.x - main_off - ow, a.y + a.height - oh + cross_off),
        Placement::RightStart => (a.x + a.width + main_off, a.y + cross_off),
        Placement::RightCenter => (
            a.x + a.width + main_off,
            a.y + (a.height - oh) * 0.5 + cross_off,
        ),
        Placement::RightEnd => (
            a.x + a.width + main_off,
            a.y + a.height - oh + cross_off,
        ),
    }
}

fn flip_placement(p: Placement) -> Placement {
    match p {
        Placement::TopStart => Placement::BottomStart,
        Placement::TopCenter => Placement::BottomCenter,
        Placement::TopEnd => Placement::BottomEnd,
        Placement::BottomStart => Placement::TopStart,
        Placement::BottomCenter => Placement::TopCenter,
        Placement::BottomEnd => Placement::TopEnd,
        Placement::LeftStart => Placement::RightStart,
        Placement::LeftCenter => Placement::RightCenter,
        Placement::LeftEnd => Placement::RightEnd,
        Placement::RightStart => Placement::LeftStart,
        Placement::RightCenter => Placement::LeftCenter,
        Placement::RightEnd => Placement::LeftEnd,
    }
}

fn compute_anchored_position(
    anchor_rect: Rect,
    overlay_rect: Rect,
    viewport: Size,
    anchor: OverlayAnchor,
) -> (f32, f32) {
    let ow = overlay_rect.width;
    let oh = overlay_rect.height;
    let mut placement = anchor.placement;
    let (mut x, mut y) = placement_xy(
        anchor_rect,
        ow,
        oh,
        placement,
        anchor.main_offset,
        anchor.cross_offset,
    );
    if anchor.flip {
        let should_flip = match placement {
            Placement::TopStart | Placement::TopCenter | Placement::TopEnd => {
                y < 0.0 && (viewport.height - (anchor_rect.y + anchor_rect.height) > anchor_rect.y)
            }
            Placement::BottomStart | Placement::BottomCenter | Placement::BottomEnd => {
                y + oh > viewport.height
                    && (anchor_rect.y > viewport.height - (anchor_rect.y + anchor_rect.height))
            }
            Placement::LeftStart | Placement::LeftCenter | Placement::LeftEnd => {
                x < 0.0 && (viewport.width - (anchor_rect.x + anchor_rect.width) > anchor_rect.x)
            }
            Placement::RightStart | Placement::RightCenter | Placement::RightEnd => {
                x + ow > viewport.width
                    && (anchor_rect.x > viewport.width - (anchor_rect.x + anchor_rect.width))
            }
        };
        if should_flip {
            placement = flip_placement(placement);
            (x, y) = placement_xy(
                anchor_rect,
                ow,
                oh,
                placement,
                anchor.main_offset,
                anchor.cross_offset,
            );
        }
    }
    if anchor.shift {
        x = x.clamp(0.0, (viewport.width - ow).max(0.0));
        y = y.clamp(0.0, (viewport.height - oh).max(0.0));
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::TextContent;
    use crate::types::{
        Align, Axis, BoxStyle, DecorationUnderline, Edges, FillRule, Flow, ImageContent, ImageFit,
        Justify, Length, OverlayTier, VectorGraphic, VectorLayer, VectorPaint,
    };

    fn box_def(width: Length, height: Length, bg: Color) -> RenderNodeDef {
        RenderNodeDef {
            own_box: OwnBox {
                width,
                height,
                ..OwnBox::default()
            },
            style: NodeStyle::Fill(BoxStyle {
                background: Some(bg),
                opacity: 1.0,
                ..BoxStyle::default()
            }),
            ..RenderNodeDef::default()
        }
    }

    fn text_def(content: &str) -> RenderNodeDef {
        RenderNodeDef {
            style: NodeStyle::Text(TextContent {
                content: content.to_owned(),
                style: TextStyle::default(),
            }),
            ..RenderNodeDef::default()
        }
    }

    #[test]
    fn batched_create_layout_and_paint_flat_tree() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let red = Color::rgb(1.0, 0.0, 0.0);
        let blue = Color::rgb(0.0, 0.0, 1.0);

        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(200.0),
                            height: Length::Px(100.0),
                            padding: Edges::all(10.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flex(Flex {
                            axis: Axis::Row,
                            justify_content: Justify::Start,
                            align_items: Align::Start,
                            gap: 10.0,
                            ..Flex::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: box_def(Length::Px(50.0), Length::Px(40.0), red),
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: box_def(Length::Px(60.0), Length::Px(40.0), blue),
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );

        let viewport = Size {
            width: 400.0,
            height: 300.0,
        };
        let cmds = core.draw(viewport, &mut text);
        assert_eq!(core.solves, 1);
        assert_eq!(
            core.bounds(2),
            Some(Rect {
                x: 10.0,
                y: 10.0,
                width: 50.0,
                height: 40.0
            })
        );
        assert_eq!(
            core.bounds(3),
            Some(Rect {
                x: 70.0,
                y: 10.0,
                width: 60.0,
                height: 40.0
            })
        );
        assert_eq!(cmds.len(), 2);

        // Visual-only style patch repaints without re-solving layout.
        core.apply(
            &[RenderOp::SetStyle(StyleOp {
                id: 2,
                style: NodeStyle::Fill(BoxStyle {
                    background: Some(Color::rgb(0.0, 1.0, 0.0)),
                    opacity: 1.0,
                    ..BoxStyle::default()
                }),
            })],
            &mut text,
        );
        let _ = core.draw(viewport, &mut text);
        assert_eq!(core.solves, 1);
    }

    #[test]
    fn watch_flags_gate_hover_press_focus_and_size_events() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let grey = Color::rgb(0.5, 0.5, 0.5);

        let mut watched_btn = box_def(Length::Px(100.0), Length::Px(40.0), grey);
        watched_btn.focusable = true;
        watched_btn.watched = WatchFlags::HOVERED | WatchFlags::PRESSED | WatchFlags::FOCUSED;

        let mut watched_panel = box_def(Length::Percent(100.0), Length::Px(100.0), grey);
        watched_panel.watched = WatchFlags::SIZE;

        let unwatched = box_def(Length::Px(100.0), Length::Px(40.0), grey);

        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: watched_panel,
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: watched_btn,
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: unwatched,
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );

        let _ = core.draw(
            Size {
                width: 400.0,
                height: 300.0,
            },
            &mut text,
        );
        assert_eq!(
            core.take_events(),
            vec![CoreEvent::SizesChanged(vec![NodeSize {
                id: 1,
                width: 400.0,
                height: 100.0,
            }])]
        );

        // Moving over unwatched child 3 produces no hover event.
        let out = core.pointer(PointerInput::Moved { x: 20.0, y: 55.0 }, &text);
        assert_eq!(out.target, Some(3));
        assert!(out.events.is_empty());

        // Moving over watched button 2 emits HoverTarget(Some(2)).
        let out = core.pointer(PointerInput::Moved { x: 20.0, y: 20.0 }, &text);
        assert_eq!(out.target, Some(2));
        assert_eq!(out.events, vec![CoreEvent::HoverTarget(Some(2))]);

        // Pressing watched focusable button 2 emits PressTarget and FocusTarget.
        let out = core.pointer(
            PointerInput::Button {
                x: 20.0,
                y: 20.0,
                button: 0,
                down: true,
            },
            &text,
        );
        assert_eq!(
            out.events,
            vec![
                CoreEvent::PressTarget(Some(2)),
                CoreEvent::FocusTarget(Some(2)),
            ]
        );

        // Resizing to same panel width emits no SizesChanged; changing width does.
        let _ = core.draw(
            Size {
                width: 400.0,
                height: 350.0,
            },
            &mut text,
        );
        assert!(core.take_events().is_empty());

        let _ = core.draw(
            Size {
                width: 600.0,
                height: 350.0,
            },
            &mut text,
        );
        assert_eq!(
            core.take_events(),
            vec![CoreEvent::SizesChanged(vec![NodeSize {
                id: 1,
                width: 600.0,
                height: 100.0,
            }])]
        );
    }

    #[test]
    fn scrolling_emits_only_when_watched_and_does_not_resolve() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut scroller = RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(100.0),
                height: Length::Px(100.0),
                overflow_y: Overflow::Scroll,
                ..OwnBox::default()
            },
            watched: WatchFlags::SCROLL,
            ..RenderNodeDef::default()
        };
        scroller.style = NodeStyle::Fill(BoxStyle {
            background: Some(Color::rgb(1.0, 1.0, 1.0)),
            opacity: 1.0,
            ..BoxStyle::default()
        });
        let mut tall_child = box_def(Length::Px(100.0), Length::Px(300.0), Color::rgb(0.2, 0.3, 0.4));
        tall_child.own_box.shrink = 0.0;

        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: scroller,
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: tall_child,
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );

        let vp = Size {
            width: 200.0,
            height: 200.0,
        };
        let _ = core.draw(vp, &mut text);
        assert_eq!(core.solves, 1);
        assert_eq!(
            core.take_events(),
            vec![CoreEvent::ScrollChanged(vec![NodeScroll {
                id: 1,
                scroll_x: 0.0,
                scroll_y: 0.0,
                reach_x: 0.0,
                reach_y: 200.0,
            }])]
        );

        let out = core.pointer(
            PointerInput::Wheel {
                x: 50.0,
                y: 50.0,
                dx: 0.0,
                dy: 48.0,
            },
            &text,
        );
        assert!(out.needs_redraw);
        assert_eq!(
            out.events,
            vec![CoreEvent::ScrollChanged(vec![NodeScroll {
                id: 1,
                scroll_x: 0.0,
                scroll_y: 48.0,
                reach_x: 0.0,
                reach_y: 200.0,
            }])]
        );

        let _ = core.draw(vp, &mut text);
        // Scrolling reuses the cached solve.
        assert_eq!(core.solves, 1);
        assert_eq!(core.bounds(2).unwrap().y, -48.0);
    }

    #[test]
    fn flow_container_reflows_on_child_content_patch() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(200.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flow(Flow::default()),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: text_def("Hello "),
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: text_def("world"),
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );

        let _ = core.draw(
            Size {
                width: 300.0,
                height: 200.0,
            },
            &mut text,
        );
        assert!(core.select_all_text());
        assert_eq!(core.selected_text().as_deref(), Some("Hello world"));

        core.apply(
            &[RenderOp::SetContent(ContentOp {
                id: 3,
                content: "ZenaFX".to_owned(),
            })],
            &mut text,
        );
        assert!(core.select_all_text());
        assert_eq!(core.selected_text().as_deref(), Some("Hello ZenaFX"));
    }

    #[test]
    fn move_focus_cycles_focusable_nodes() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut f = RenderNodeDef::default();
        f.focusable = true;
        f.watched = WatchFlags::FOCUSED;
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef::default(),
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: f.clone(),
                }),
                RenderOp::Create(CreateOp { id: 3, def: f }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );

        assert_eq!(core.move_focus(false), vec![CoreEvent::FocusTarget(Some(2))]);
        assert_eq!(core.move_focus(false), vec![CoreEvent::FocusTarget(Some(3))]);
        assert_eq!(core.move_focus(false), vec![CoreEvent::FocusTarget(Some(2))]);
        assert_eq!(core.move_focus(true), vec![CoreEvent::FocusTarget(Some(3))]);
    }

    #[test]
    fn focus_auto_scrolls_into_view_and_host_env_emits_event() {
        let mut text = TextEngine::new();
        let mut core = RenderCore::new();
        let red = Color::rgb(1.0, 0.0, 0.0);
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(200.0),
                            height: Length::Px(100.0),
                            overflow_y: Overflow::Scroll,
                            ..OwnBox::default()
                        },
                        watched: WatchFlags::SCROLL,
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(200.0),
                            height: Length::Px(200.0),
                            shrink: 0.0,
                            ..OwnBox::default()
                        },
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(200.0),
                            height: Length::Px(40.0),
                            shrink: 0.0,
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(red),
                            ..BoxStyle::default()
                        }),
                        focusable: true,
                        semantics: Some(Semantics {
                            role: crate::types::Role::Button,
                            name: Some("Bottom".to_owned()),
                            ..Semantics::default()
                        }),
                        states: A11yStates::SELECTED,
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let vp = Size {
            width: 200.0,
            height: 100.0,
        };
        let _ = core.draw(vp, &mut text);
        assert_eq!(core.inspect_node(1).unwrap().scroll.1, 0.0);

        let _ = core.focus(Some(3));
        let _ = core.draw(vp, &mut text);
        let scroll_y = core.inspect_node(1).unwrap().scroll.1;
        assert!(
            (scroll_y - 140.0).abs() < 1.0,
            "expected scroll_y ~140 to reveal node 3 (200..240), got {scroll_y}"
        );
        let draw_events = core.take_events();
        assert!(draw_events.iter().any(|e| matches!(e, CoreEvent::ScrollChanged(_))));

        let n3 = core.inspect_node(3).unwrap();
        assert_eq!(n3.semantics.as_ref().unwrap().role, crate::types::Role::Button);
        assert_eq!(n3.semantics.as_ref().unwrap().name.as_deref(), Some("Bottom"));
        assert!(n3.states.contains(A11yStates::SELECTED));

        let env = HostEnv {
            prefers_dark: true,
            prefers_reduced_motion: true,
            prefers_high_contrast: false,
            is_mac: false,
            text_scale: 1.25,
        };
        let env_events = core.set_env(env);
        assert_eq!(env_events, vec![CoreEvent::EnvChanged(env)]);
        assert!(core.set_env(env).is_empty(), "unchanged env emits nothing");

        core.set_modifiers(Modifiers {
            shift: true,
            control: false,
            alt: false,
            meta: false,
        });
        let p1 = core.pointer_at(
            PointerInput::Button {
                x: 50.0,
                y: 80.0,
                button: 0,
                down: true,
            },
            &text,
            100.0,
        );
        assert_eq!(p1.click_count, 1);
        assert!(p1.modifiers.shift);
        let p2 = core.pointer_at(
            PointerInput::Button {
                x: 50.0,
                y: 80.0,
                button: 0,
                down: true,
            },
            &text,
            200.0,
        );
        assert_eq!(p2.click_count, 2);
        let cancelled = core.pointer_at(PointerInput::Cancel, &text, 210.0);
        assert!(core.pressed().is_none());
        assert!(core.captured().is_none());
        assert_eq!(cancelled.click_count, 0);
    }

    #[test]
    fn vector_image_overlay_and_text_decorations() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut png: Vec<u8> = Vec::new();
        {
            let img = image::RgbaImage::from_fn(2, 2, |x, y| {
                image::Rgba([if x == 0 { 255 } else { 0 }, if y == 0 { 200 } else { 50 }, 100, 255])
            });
            image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .expect("encode png");
        }
        let img_id = core.create_image(&png).expect("2x2 png");
        assert_eq!(
            core.image_size(img_id),
            Some(Size {
                width: 2.0,
                height: 2.0
            })
        );

        let red = Color::rgb(1.0, 0.0, 0.0);
        let green = Color::rgb(0.0, 0.8, 0.2);
        let svg_vec = VectorGraphic {
            view_box: Rect {
                x: 0.0,
                y: 0.0,
                width: 24.0,
                height: 24.0,
            },
            layers: vec![VectorLayer {
                path: PathData::Svg("M 2 2 L 22 2 L 22 22 Z".to_owned()),
                fill: Some(VectorPaint::CurrentColor(1.0)),
                stroke: None,
                fill_rule: FillRule::NonZero,
            }],
            color: red,
            opacity: 1.0,
        };

        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: box_def(Length::Px(400.0), Length::Px(300.0), Color::rgb(0.1, 0.1, 0.1)),
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: RenderNodeDef {
                        style: NodeStyle::Vector(svg_vec),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: RenderNodeDef {
                        style: NodeStyle::Image(ImageContent {
                            image: img_id,
                            fit: ImageFit::Contain,
                            opacity: 1.0,
                            corner_radius: 0.0,
                            corner_radii: None,
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 4,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(200.0),
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Text(TextContent {
                            content: "hello world".to_owned(),
                            style: TextStyle::default(),
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetTextSpans(TextSpansOp {
                    id: 4,
                    spans: vec![TextSpan {
                        start: 6,
                        end: 11,
                        color: Some(green),
                        weight: Some(700),
                        italic: None,
                        font_family: None,
                        underline: Some(true),
                        strikethrough: None,
                    }],
                }),
                RenderOp::SetTextDecorations(TextDecorationsOp {
                    id: 4,
                    decorations: vec![RangeDecoration {
                        start: 6,
                        end: 11,
                        background: Some(Color::rgba(0.2, 0.4, 1.0, 0.2)),
                        border_color: None,
                        border_width: 0.0,
                        corner_radius: 2.0,
                        underline_style: DecorationUnderline::Wavy,
                        underline_color: Some(red),
                        layer: DecorationLayer::BehindText,
                    }],
                }),
                RenderOp::SetTextCarets(TextCaretsOp {
                    id: 4,
                    carets: vec![TextCaret {
                        offset: 2,
                        style: CaretStyle::Block,
                        color: green,
                    }],
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3, 4],
                }),
                RenderOp::SetRoot(Some(1)),
                // Detached overlay anchored to node 2 (24x24 at y=0..24), flipped/shifted when near edge
                RenderOp::Create(CreateOp {
                    id: 10,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(80.0),
                            height: Length::Px(40.0),
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(Color::rgb(0.2, 0.2, 0.3)),
                            opacity: 1.0,
                            ..BoxStyle::default()
                        }),
                        focusable: true,
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetOverlay(OverlayOp {
                    id: 10,
                    overlay: Some(OverlaySpec {
                        tier: OverlayTier::Menu,
                        anchor: Some(OverlayAnchor {
                            target: 2,
                            placement: Placement::TopStart,
                            main_offset: 6.0,
                            cross_offset: 0.0,
                            flip: true,
                            shift: true,
                        }),
                        modal: true,
                        scrim_color: Some(Color::rgba(0.0, 0.0, 0.0, 0.5)),
                        dismiss_on_outside: true,
                        dismiss_on_escape: true,
                    }),
                }),
            ],
            &mut text,
        );

        let cmds = core.draw(
            Size {
                width: 400.0,
                height: 300.0,
            },
            &mut text,
        );
        assert!(cmds.iter().any(|c| matches!(c, Command::Vector(v) if v.color == red)));
        assert!(cmds.iter().any(|c| matches!(c, Command::Image(im) if im.image == img_id)));
        assert!(cmds.iter().any(|c| matches!(c, Command::Decoration(d) if d.underline_style == DecorationUnderline::Wavy)));
        assert_eq!(core.bounds(2).unwrap().width, 24.0);
        assert_eq!(core.bounds(3).unwrap().width, 2.0);
        // TopStart above y=0 would overflow top, so flip moves overlay below node 2 (24 + 6 = 30)
        assert!((core.bounds(10).unwrap().y - 30.0).abs() < 0.5);
        // Modal scrim blocks hits behind overlay
        assert_eq!(core.hit(350.0, 250.0), None);
        assert_eq!(core.hit(10.0, 40.0), Some(10));

        // Outside click dismisses modal overlay
        let out = core.pointer_at(
            PointerInput::Button {
                x: 350.0,
                y: 250.0,
                button: 0,
                down: true,
            },
            &text,
            100.0,
        );
        assert_eq!(
            out.events,
            vec![CoreEvent::OverlayDismissed(OverlayDismiss {
                id: 10,
                reason: OverlayDismissReason::OutsideClick,
            })]
        );

        // Escape dismisses top escape-enabled overlay
        core.notice_key(&KeyEvent {
            key: "Escape".to_owned(),
            code: "Escape".to_owned(),
            text: None,
            down: true,
            repeat: false,
            modifiers: Modifiers::default(),
        });
        assert!(
            core.take_events().contains(&CoreEvent::OverlayDismissed(OverlayDismiss {
                id: 10,
                reason: OverlayDismissReason::Escape,
            }))
        );

        // Text geometry queries
        assert_eq!(core.text_word_bounds(4, 1, &text), TextRange { start: 0, end: 5 });
        assert!(!core.text_range_rects(4, 0, 5, &mut text).is_empty());
        assert!(core.text_caret_rect(4, 2, &mut text).is_some());
    }

    #[test]
    fn flow_children_are_interactive_and_focusable() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(300.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flow(Flow::default()),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: text_def("Read "),
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: RenderNodeDef {
                        cursor: Cursor::Pointer,
                        focusable: true,
                        ..text_def("the docs")
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 4,
                    def: text_def(" now."),
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3, 4],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        core.draw(
            Size {
                width: 300.0,
                height: 100.0,
            },
            &mut text,
        );
        let link_bounds = core.bounds(3).expect("flow child bounds populated");
        assert!(link_bounds.width > 10.0);
        let cx = link_bounds.x + link_bounds.width * 0.5;
        let cy = link_bounds.y + link_bounds.height * 0.5;
        assert_eq!(core.hit(cx, cy), Some(3));
        let moved = core.pointer_at(PointerInput::Moved { x: cx, y: cy }, &text, 10.0);
        assert_eq!(moved.target, Some(3));
        assert_eq!(core.cursor(), Cursor::Pointer);
        core.move_focus(false);
        assert_eq!(core.focused(), Some(3));
    }

    #[test]
    fn anchored_overlay_auto_dismisses_when_anchor_detached() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef::default(),
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: box_def(
                        Length::Px(80.0),
                        Length::Px(24.0),
                        Color::rgb(0.2, 0.2, 0.2),
                    ),
                }),
                RenderOp::Create(CreateOp {
                    id: 10,
                    def: box_def(
                        Length::Px(120.0),
                        Length::Px(32.0),
                        Color::rgb(0.1, 0.4, 0.9),
                    ),
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetRoot(Some(1)),
                RenderOp::SetOverlay(OverlayOp {
                    id: 10,
                    overlay: Some(OverlaySpec {
                        tier: OverlayTier::Tooltip,
                        anchor: Some(OverlayAnchor {
                            target: 2,
                            placement: Placement::BottomStart,
                            main_offset: 4.0,
                            cross_offset: 0.0,
                            flip: true,
                            shift: true,
                        }),
                        modal: false,
                        scrim_color: None,
                        dismiss_on_outside: true,
                        dismiss_on_escape: true,
                    }),
                }),
            ],
            &mut text,
        );
        let cmds_open = core.draw(
            Size {
                width: 400.0,
                height: 300.0,
            },
            &mut text,
        );
        assert!(core.bounds(10).is_some(), "overlay rendered while anchor rooted");
        assert!(cmds_open.len() >= 2);
        let _ = core.take_events();

        // Detach anchor node 2 from root (simulating CacheByDirective view park / route swap).
        core.apply(
            &[RenderOp::SetChildren(ChildrenOp {
                parent: 1,
                children: vec![],
            })],
            &mut text,
        );
        let cmds_detached = core.draw(
            Size {
                width: 400.0,
                height: 300.0,
            },
            &mut text,
        );
        assert!(
            core.bounds(10).is_none(),
            "orphaned anchored overlay must not paint at (0,0)"
        );
        assert_eq!(cmds_detached.len(), 0);
        assert!(
            core.take_events()
                .contains(&CoreEvent::OverlayDismissed(OverlayDismiss {
                    id: 10,
                    reason: OverlayDismissReason::OutsideClick,
                }))
        );
    }

    #[test]
    fn measurement_guides_cover_siblings_containment_and_viewport_fallback() {
        let vp = Size {
            width: 800.0,
            height: 600.0,
        };
        let a = Rect {
            x: 40.0,
            y: 50.0,
            width: 100.0,
            height: 40.0,
        };
        let b = Rect {
            x: 180.0,
            y: 120.0,
            width: 80.0,
            height: 60.0,
        };
        let sibling_guides = compute_measurement_guides(a, b, vp);
        assert!(
            sibling_guides
                .iter()
                .any(|g| g.horizontal && (g.distance - 40.0).abs() < 0.01),
            "expected horizontal gap 40px: {sibling_guides:?}"
        );
        assert!(
            sibling_guides
                .iter()
                .any(|g| !g.horizontal && (g.distance - 30.0).abs() < 0.01),
            "expected vertical gap 30px: {sibling_guides:?}"
        );

        let outer = Rect {
            x: 10.0,
            y: 20.0,
            width: 300.0,
            height: 200.0,
        };
        let inner = Rect {
            x: 30.0,
            y: 45.0,
            width: 100.0,
            height: 50.0,
        };
        let nested_guides = compute_measurement_guides(outer, inner, vp);
        assert_eq!(nested_guides.len(), 4);
        assert!(nested_guides.iter().any(|g| !g.horizontal && (g.distance - 25.0).abs() < 0.01));
        assert!(nested_guides.iter().any(|g| !g.horizontal && (g.distance - 125.0).abs() < 0.01));
        assert!(nested_guides.iter().any(|g| g.horizontal && (g.distance - 20.0).abs() < 0.01));
        assert!(nested_guides.iter().any(|g| g.horizontal && (g.distance - 180.0).abs() < 0.01));

        let self_guides = compute_measurement_guides(outer, outer, vp);
        assert_eq!(self_guides.len(), 4);
    }

    #[test]
    fn inspect_overlay_with_measurement_guides_emits_and_releases_labels() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(400.0),
                            height: Length::Px(200.0),
                            padding: Edges::all(12.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flex(Flex {
                            axis: Axis::Row,
                            gap: 24.0,
                            ..Flex::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(80.0),
                            height: Length::Px(40.0),
                            margin: Edges::all(8.0),
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(Color::rgb(0.2, 0.4, 0.8)),
                            ..BoxStyle::default()
                        }),
                        semantics: Some(Semantics {
                            role: crate::types::Role::Button,
                            ..Semantics::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(90.0),
                            height: Length::Px(40.0),
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(Color::rgb(0.4, 0.6, 0.2)),
                            ..BoxStyle::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let vp = Size {
            width: 400.0,
            height: 200.0,
        };
        let baseline_cmds = core.draw(vp, &mut text);
        assert!(core.inspect_label_runs.is_empty());

        core.set_inspect_state(InspectOverlayState {
            selected: Some(2),
            hovered: Some(3),
            measure: true,
        });
        let measured_cmds = core.draw(vp, &mut text);
        assert!(measured_cmds.len() > baseline_cmds.len());
        let label_runs = core.inspect_label_runs.clone();
        assert!(!label_runs.is_empty());
        let has_px_label = measured_cmds.iter().any(|c| match c {
            Command::Glyphs(g) => text
                .get(g.run)
                .is_some_and(|r| r.content().ends_with("px")),
            _ => false,
        });
        assert!(has_px_label, "expected pixel distance label in measurement mode");

        core.set_inspect_highlight(None);
        let cleared_cmds = core.draw(vp, &mut text);
        assert_eq!(cleared_cmds.len(), baseline_cmds.len());
        assert!(core.inspect_label_runs.is_empty());
        for run_id in label_runs {
            assert!(text.get(run_id).is_none(), "inspect label run {run_id} should be released");
        }
    }

    #[test]
    fn node_scale_transforms_visual_bounds_hit_testing_and_node_metrics() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let vp = Size {
            width: 500.0,
            height: 400.0,
        };
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(500.0),
                            height: Length::Px(400.0),
                            padding: Edges::all(20.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flex(Flex {
                            axis: Axis::Column,
                            gap: 12.0,
                            ..Flex::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(100.0),
                            height: Length::Px(60.0),
                            padding: Edges::all(8.0),
                            margin: Edges::all(4.0),
                            scale: 2.0,
                            ..OwnBox::default()
                        },
                        layout: Layout::Flex(Flex {
                            axis: Axis::Row,
                            gap: 6.0,
                            ..Flex::default()
                        }),
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(Color::rgb(0.2, 0.3, 0.4)),
                            border_width: 2.0,
                            corner_radius: 10.0,
                            ..BoxStyle::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(40.0),
                            height: Length::Px(20.0),
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(Color::rgb(0.8, 0.2, 0.2)),
                            ..BoxStyle::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 2,
                    children: vec![3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let cmds = core.draw(vp, &mut text);
        assert!(
            cmds.iter().any(|c| matches!(c, Command::PushTransform(_))),
            "expected PushTransform for scaled subtree"
        );

        // Node 2 design origin: padding(20) + margin(4) = (24, 24), size 100x60.
        // At 2.0x around (24, 24), visual bounds are (24, 24, 200x120).
        let m2 = core.node_metrics(2).expect("node 2 metrics");
        assert_eq!(m2.design_bounds.width, 100.0);
        assert_eq!(m2.design_bounds.height, 60.0);
        assert_eq!(m2.visual_bounds.x, 24.0);
        assert_eq!(m2.visual_bounds.y, 24.0);
        assert_eq!(m2.visual_bounds.width, 200.0);
        assert_eq!(m2.visual_bounds.height, 120.0);
        assert_eq!(m2.scale, 2.0);
        assert_eq!(m2.margin, Edges::all(4.0));
        assert_eq!(m2.padding, Edges::all(8.0));
        assert_eq!(m2.border_widths, Edges::all(2.0));
        assert_eq!(m2.corner_radii, Corners::all(10.0));
        assert_eq!(m2.axis, Axis::Row);
        assert_eq!(m2.gap, 6.0);

        // Child 3 design origin: (24+8, 24+8) = (32, 32), 40x20.
        // Scaled 2.0x around (24, 24) -> visual (40, 40, 80x40), inheriting ancestor scale 2.0.
        let m3 = core.node_metrics(3).expect("node 3 metrics");
        assert_eq!(m3.design_bounds.x, 32.0);
        assert_eq!(m3.design_bounds.width, 40.0);
        assert_eq!(m3.visual_bounds.x, 40.0);
        assert_eq!(m3.visual_bounds.y, 40.0);
        assert_eq!(m3.visual_bounds.width, 80.0);
        assert_eq!(m3.visual_bounds.height, 40.0);
        assert_eq!(m3.scale, 2.0);

        // Hit testing matches scaled visual rect (point (115, 75) is inside 40..120 x 40..80).
        assert_eq!(core.hit_test(115.0, 75.0), Some(3));
        assert_eq!(core.hit_test(210.0, 130.0), Some(2));
        assert_eq!(core.hit_test(230.0, 150.0), Some(1));
    }

    #[test]
    fn ensure_layout_flushes_dirty_box_and_ancestor_scale_before_draw() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let vp = Size {
            width: 500.0,
            height: 400.0,
        };
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(500.0),
                            height: Length::Px(400.0),
                            padding: Edges::all(10.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flex(Flex {
                            axis: Axis::Column,
                            ..Flex::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(120.0),
                            height: Length::Px(60.0),
                            padding: Edges::all(8.0),
                            ..OwnBox::default()
                        },
                        layout: Layout::Flex(Flex {
                            axis: Axis::Row,
                            ..Flex::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(40.0),
                            height: Length::Px(20.0),
                            ..OwnBox::default()
                        },
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 2,
                    children: vec![3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let _ = core.draw(vp, &mut text);
        assert!(!core.is_dirty());
        assert_eq!(core.node_metrics(3).unwrap().scale, 1.0);

        // Mutate ancestor padding + scale and child width without calling draw().
        core.apply(
            &[
                RenderOp::SetBox(BoxOp {
                    id: 1,
                    own_box: OwnBox {
                        width: Length::Px(500.0),
                        height: Length::Px(400.0),
                        padding: Edges::all(24.0),
                        ..OwnBox::default()
                    },
                }),
                RenderOp::SetBox(BoxOp {
                    id: 2,
                    own_box: OwnBox {
                        width: Length::Px(120.0),
                        height: Length::Px(60.0),
                        padding: Edges::all(8.0),
                        scale: 2.0,
                        ..OwnBox::default()
                    },
                }),
                RenderOp::SetBox(BoxOp {
                    id: 3,
                    own_box: OwnBox {
                        width: Length::Px(60.0),
                        height: Length::Px(20.0),
                        ..OwnBox::default()
                    },
                }),
            ],
            &mut text,
        );
        assert!(core.is_dirty());
        assert!(core.ensure_layout(&mut text));
        // Preserves self.dirty so the host still paints the updated frame, while a
        // second ensure_layout call is a no-op.
        assert!(core.is_dirty());
        assert!(!core.ensure_layout(&mut text));

        let m3 = core.node_metrics(3).expect("updated child metrics");
        assert_eq!(m3.scale, 2.0);
        assert_eq!(m3.design_bounds.x, 32.0);
        assert_eq!(m3.design_bounds.y, 32.0);
        assert_eq!(m3.design_bounds.width, 60.0);
        assert_eq!(m3.visual_bounds.x, 40.0);
        assert_eq!(m3.visual_bounds.y, 40.0);
        assert_eq!(m3.visual_bounds.width, 120.0);
        assert_eq!(m3.visual_bounds.height, 40.0);
    }

    #[test]
    fn text_metrics_matches_padded_text_and_flow_nodes() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(300.0),
                            height: Length::Px(100.0),
                            padding: Edges {
                                top: 6.0,
                                right: 4.0,
                                bottom: 6.0,
                                left: 10.0,
                            },
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Text(TextContent {
                            content: "Typography Redlines".to_owned(),
                            style: TextStyle {
                                size: 20.0,
                                ..TextStyle::default()
                            },
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let _ = core.draw(
            Size {
                width: 300.0,
                height: 100.0,
            },
            &mut text,
        );
        let tm = core.text_metrics(1, &text).expect("text metrics");
        assert!(tm.baseline > 6.0, "expected baseline offset by top padding: {tm:?}");
        assert!((tm.first_line_x - 10.0).abs() < 0.1);
        assert!(tm.ascent > 0.0 && tm.descent > 0.0 && tm.cap_height > 0.0 && tm.x_height > 0.0);
    }

    #[test]
    fn focus_visible_tracks_pointer_vs_keyboard_modality() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let focusable_box = |x_pos| RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(80.0),
                height: Length::Px(32.0),
                position: crate::types::Position::Absolute,
                inset: crate::types::Inset {
                    left: Length::Px(x_pos),
                    ..crate::types::Inset::default()
                },
                ..OwnBox::default()
            },
            focusable: true,
            style: NodeStyle::Fill(BoxStyle::default()),
            ..RenderNodeDef::default()
        };
        let editable_text = RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(120.0),
                height: Length::Px(28.0),
                position: crate::types::Position::Absolute,
                inset: crate::types::Inset {
                    left: Length::Px(200.0),
                    ..crate::types::Inset::default()
                },
                ..OwnBox::default()
            },
            focusable: true,
            editable: true,
            style: NodeStyle::Text(TextContent {
                content: String::new(),
                style: TextStyle::default(),
            }),
            ..RenderNodeDef::default()
        };
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: box_def(Length::Px(400.0), Length::Px(100.0), Color::rgb(1.0, 1.0, 1.0)),
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: focusable_box(10.0),
                }),
                RenderOp::Create(CreateOp {
                    id: 3,
                    def: focusable_box(100.0),
                }),
                RenderOp::Create(CreateOp {
                    id: 4,
                    def: editable_text,
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2, 3, 4],
                }),
                RenderOp::SetRoot(Some(1)),
                RenderOp::SetWatched(WatchedOp {
                    id: 2,
                    watched: WatchFlags::FOCUSED | WatchFlags::FOCUS_VISIBLE,
                }),
                RenderOp::SetWatched(WatchedOp {
                    id: 3,
                    watched: WatchFlags::FOCUSED | WatchFlags::FOCUS_VISIBLE,
                }),
                RenderOp::SetWatched(WatchedOp {
                    id: 4,
                    watched: WatchFlags::FOCUSED | WatchFlags::FOCUS_VISIBLE,
                }),
            ],
            &mut text,
        );
        let _ = core.draw(Size { width: 400.0, height: 100.0 }, &mut text);

        // Keyboard focus shows focus-visible.
        let evs = core.move_focus(false);
        assert_eq!(core.focused(), Some(2));
        assert!(core.focus_visible());
        assert!(evs.contains(&CoreEvent::FocusVisible(true)));

        // Pointer click on node 3 focuses it and clears focus-visible.
        let out = core.pointer_at(
            PointerInput::Button {
                x: 120.0,
                y: 16.0,
                button: 0,
                down: true,
            },
            &text,
            10.0,
        );
        assert_eq!(core.focused(), Some(3));
        assert!(!core.focus_visible());
        assert!(out.events.contains(&CoreEvent::FocusVisible(false)));

        // Simulated async onDown handler calling core.focus(Some(3)) stays non-visible.
        let async_evs = core.focus(Some(3));
        assert!(!core.focus_visible());
        assert!(!async_evs.contains(&CoreEvent::FocusVisible(true)));

        // Non-modifier key press switches modality back to keyboard, so subsequent
        // focus() enables focus-visible.
        core.notice_key(&crate::events::KeyEvent {
            key: "Tab".to_owned(),
            code: "Tab".to_owned(),
            text: None,
            down: true,
            repeat: false,
            modifiers: crate::events::Modifiers::default(),
        });
        let kb_evs = core.focus(Some(2));
        assert!(core.focus_visible());
        assert!(kb_evs.contains(&CoreEvent::FocusVisible(true)));

        // Clicking an editable node preserves focus-visible = true.
        let ed_out = core.pointer_at(
            PointerInput::Button {
                x: 210.0,
                y: 14.0,
                button: 0,
                down: true,
            },
            &text,
            20.0,
        );
        assert_eq!(core.focused(), Some(4));
        assert!(core.focus_visible());
        assert!(ed_out.events.contains(&CoreEvent::FocusTarget(Some(4))));

        // Blur clears both focused and focus_visible.
        let blur_evs = core.focus(None);
        assert_eq!(core.focused(), None);
        assert!(!core.focus_visible());
        assert!(blur_evs.contains(&CoreEvent::FocusVisible(false)));
    }

    #[test]
    fn empty_editable_text_inside_hidden_overflow_emits_caret_quad() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                RenderOp::Create(CreateOp {
                    id: 1,
                    def: RenderNodeDef {
                        own_box: OwnBox {
                            width: Length::Px(160.0),
                            height: Length::Px(28.0),
                            padding: Edges {
                                top: 4.0,
                                right: 8.0,
                                bottom: 4.0,
                                left: 8.0,
                            },
                            overflow_x: Overflow::Hidden,
                            ..OwnBox::default()
                        },
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(Color::rgb(1.0, 1.0, 1.0)),
                            ..BoxStyle::default()
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::Create(CreateOp {
                    id: 2,
                    def: RenderNodeDef {
                        focusable: true,
                        editable: true,
                        style: NodeStyle::Text(TextContent {
                            content: String::new(),
                            style: TextStyle::default(),
                        }),
                        ..RenderNodeDef::default()
                    },
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetRoot(Some(1)),
                RenderOp::SetTextCarets(TextCaretsOp {
                    id: 2,
                    carets: vec![crate::types::TextCaret {
                        offset: 0,
                        style: crate::types::CaretStyle::Bar,
                        color: Color::rgb(0.1, 0.2, 0.9),
                    }],
                }),
            ],
            &mut text,
        );
        let _ = core.focus(Some(2));
        let cmds = core.draw(Size { width: 160.0, height: 28.0 }, &mut text);
        let carets: Vec<Quad> = cmds
            .iter()
            .filter_map(|c| match c {
                Command::Quad(q)
                    if (q.bounds.width - CARET_WIDTH).abs() < 0.1 && q.bounds.height > 8.0 =>
                {
                    Some(*q)
                }
                _ => None,
            })
            .collect();
        assert_eq!(carets.len(), 1, "expected caret quad for empty editable text in hidden overflow: {cmds:?}");
    }

    #[test]
    fn overflow_hidden_rounded_border_with_opaque_bottom_child_preserves_bottom_border() {
        use crate::paint::Painter;
        use crate::types::BorderColors;

        for overflow in [Overflow::Hidden, Overflow::Scroll] {
            for (scale, y_spacer) in [
                (1.0_f32, 0.0_f32),
                (1.0, 20.3),
                (1.0, 20.5),
                (1.0, 20.8),
                (1.5, 20.5),
                (2.0, 0.0),
                (2.0, 20.8),
            ] {
                let mut core = RenderCore::new();
                let mut text = TextEngine::new();
                let border = Color::rgba(229.0 / 255.0, 231.0 / 255.0, 235.0 / 255.0, 1.0);
                let white = Color::rgb(1.0, 1.0, 1.0);
                let chrome = Color::rgba(249.0 / 255.0, 250.0 / 255.0, 251.0 / 255.0, 1.0);
                let card_h = 80.0_f32;
                core.apply(
                    &[
                        RenderOp::Create(CreateOp {
                            id: 1,
                            def: RenderNodeDef {
                                own_box: OwnBox {
                                    width: Length::Px(300.0),
                                    height: Length::Px(200.0),
                                    ..OwnBox::default()
                                },
                                layout: Layout::Flex(Flex {
                                    align_items: Align::Stretch,
                                    ..Flex::default()
                                }),
                                style: NodeStyle::Fill(BoxStyle {
                                    background: Some(white),
                                    ..BoxStyle::default()
                                }),
                                ..RenderNodeDef::default()
                            },
                        }),
                        RenderOp::Create(CreateOp {
                            id: 2,
                            def: RenderNodeDef {
                                own_box: OwnBox {
                                    height: Length::Px(y_spacer),
                                    ..OwnBox::default()
                                },
                                ..RenderNodeDef::default()
                            },
                        }),
                        RenderOp::Create(CreateOp {
                            id: 3,
                            def: RenderNodeDef {
                                own_box: OwnBox {
                                    width: Length::Px(260.0),
                                    height: Length::Px(card_h),
                                    overflow_x: overflow,
                                    overflow_y: overflow,
                                    ..OwnBox::default()
                                },
                                layout: Layout::Flex(Flex {
                                    align_items: Align::Stretch,
                                    ..Flex::default()
                                }),
                                style: NodeStyle::Fill(BoxStyle {
                                    background: Some(white),
                                    border_color: Some(border),
                                    border_width: 1.0,
                                    corner_radius: 8.0,
                                    ..BoxStyle::default()
                                }),
                                ..RenderNodeDef::default()
                            },
                        }),
                        RenderOp::Create(CreateOp {
                            id: 4,
                            def: RenderNodeDef {
                                own_box: OwnBox {
                                    height: Length::Px(40.0),
                                    ..OwnBox::default()
                                },
                                ..RenderNodeDef::default()
                            },
                        }),
                        RenderOp::Create(CreateOp {
                            id: 5,
                            def: RenderNodeDef {
                                own_box: OwnBox {
                                    height: Length::Px(40.0),
                                    ..OwnBox::default()
                                },
                                style: NodeStyle::Fill(BoxStyle {
                                    background: Some(chrome),
                                    border_colors: Some(BorderColors {
                                        top: Some(border),
                                        right: None,
                                        bottom: None,
                                        left: None,
                                    }),
                                    border_widths: Some(Edges {
                                        top: 1.0,
                                        right: 0.0,
                                        bottom: 0.0,
                                        left: 0.0,
                                    }),
                                    ..BoxStyle::default()
                                }),
                                ..RenderNodeDef::default()
                            },
                        }),
                        RenderOp::SetChildren(ChildrenOp {
                            parent: 3,
                            children: vec![4, 5],
                        }),
                        RenderOp::SetChildren(ChildrenOp {
                            parent: 1,
                            children: vec![2, 3],
                        }),
                        RenderOp::SetRoot(Some(1)),
                    ],
                    &mut text,
                );
                let cmds = core.draw(
                    Size {
                        width: 300.0,
                        height: 200.0,
                    },
                    &mut text,
                );
                let pw = (300.0 * scale) as u16;
                let ph = (200.0 * scale) as u16;
                let mut painter = Painter::new(pw, ph);
                painter.set_scale(scale);
                painter.draw(&cmds, white, &text);
                let rgba = painter.pixels();
                let bottom_y = ((y_spacer + card_h) * scale).round() as usize;
                let x = (130.0 * scale) as usize;
                let mut min_luma = 255u32;
                for py in (bottom_y.saturating_sub(3))..=bottom_y.min(ph as usize - 1) {
                    let p = rgba[py * pw as usize + x];
                    let luma = (p.r as u32 + p.g as u32 + p.b as u32) / 3;
                    min_luma = min_luma.min(luma);
                }
                assert!(
                    min_luma < 245,
                    "bottom border vanished for {overflow:?} scale={scale} y_spacer={y_spacer}: min_luma={min_luma}"
                );
                if overflow == Overflow::Hidden {
                    let corner_px =
                        rgba[((y_spacer + card_h - 1.0) * scale) as usize * pw as usize];
                    assert_eq!(
                        (corner_px.r, corner_px.g, corner_px.b),
                        (255, 255, 255),
                        "outer rounded corner should stay clear of clipped chrome child"
                    );
                }
            }
        }
    }

    fn create(id: u32, def: RenderNodeDef) -> RenderOp {
        RenderOp::Create(CreateOp { id, def })
    }

    fn children(parent: u32, children: &[u32]) -> RenderOp {
        RenderOp::SetChildren(ChildrenOp {
            parent,
            children: children.to_vec(),
        })
    }

    /// A flow container with no size of its own, which is how a span is
    /// written.
    fn flow_def() -> RenderNodeDef {
        RenderNodeDef {
            layout: Layout::Flow(Flow::default()),
            ..RenderNodeDef::default()
        }
    }

    fn flow_of_width(width: f32) -> RenderNodeDef {
        RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(width),
                ..OwnBox::default()
            },
            ..flow_def()
        }
    }

    fn window() -> Size {
        Size {
            width: 400.0,
            height: 300.0,
        }
    }

    /// The nodes of "Read the docs now.": the flow container 1 holds the
    /// text 2, the span 3 and the text 6, and the span holds the texts 4
    /// and 5. Nothing is a child of anything yet.
    fn read_the_docs(span: RenderNodeDef) -> Vec<RenderOp> {
        vec![
            create(1, flow_of_width(300.0)),
            create(2, text_def("Read ")),
            create(3, span),
            create(4, text_def("the ")),
            create(5, text_def("docs")),
            create(6, text_def(" now.")),
        ]
    }

    fn all_text(core: &mut RenderCore) -> Option<String> {
        core.select_all_text();
        core.selected_text()
    }

    fn glyph_runs(commands: &[Command]) -> usize {
        commands
            .iter()
            .filter(|c| matches!(c, Command::Glyphs(_)))
            .count()
    }

    fn centre(rect: Rect) -> (f32, f32) {
        (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
    }

    /// A flow container inside a flow container is a span. Its texts are
    /// part of the lines of the container round it, so the sentence is one
    /// run. The span is where its texts are, and a point in one of them is
    /// in that text first.
    #[test]
    fn a_flow_container_in_a_flow_container_is_a_span() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut ops = read_the_docs(RenderNodeDef {
            cursor: Cursor::Pointer,
            focusable: true,
            ..flow_def()
        });
        ops.extend([
            children(3, &[4, 5]),
            children(1, &[2, 3, 6]),
            RenderOp::SetRoot(Some(1)),
        ]);
        core.apply(&ops, &mut text);
        let drawn = core.draw(window(), &mut text);

        assert_eq!(glyph_runs(&drawn), 1, "one run for the sentence");
        assert_eq!(all_text(&mut core).as_deref(), Some("Read the docs now."));

        let (the, docs) = (core.bounds(4).unwrap(), core.bounds(5).unwrap());
        let span = core.bounds(3).expect("a span has bounds");
        assert!(the.width > 0.0 && docs.width > 0.0, "{the:?} {docs:?}");
        assert!((span.x - the.x).abs() < 0.5, "{span:?} starts at {the:?}");
        assert!(
            (span.x + span.width - (docs.x + docs.width)).abs() < 0.5,
            "{span:?} ends with {docs:?}"
        );

        let (x, y) = centre(docs);
        assert_eq!(core.hit(x, y), Some(5), "the text, which is in the span");
        core.pointer_at(PointerInput::Moved { x, y }, &text, 10.0);
        assert_eq!(core.cursor(), Cursor::Pointer, "the span's cursor");
        core.move_focus(false);
        assert_eq!(core.focused(), Some(3));
    }

    /// A span that is a child of its container before it has children of
    /// its own comes to the same as one that is filled first.
    #[test]
    fn a_span_can_be_filled_before_or_after_it_is_placed() {
        let placed = |filled_first: bool| {
            let mut core = RenderCore::new();
            let mut text = TextEngine::new();
            let mut ops = read_the_docs(flow_def());
            if filled_first {
                ops.extend([children(3, &[4, 5]), children(1, &[2, 3, 6])]);
            } else {
                ops.extend([children(1, &[2, 3, 6]), children(3, &[4, 5])]);
            }
            ops.push(RenderOp::SetRoot(Some(1)));
            core.apply(&ops, &mut text);
            let drawn = core.draw(window(), &mut text);
            (glyph_runs(&drawn), all_text(&mut core), core.bounds(5))
        };

        let first = placed(true);
        assert_eq!(first.0, 1);
        assert_eq!(first.1.as_deref(), Some("Read the docs now."));
        assert_eq!(placed(false), first);
    }

    /// A span in a span: the text of the inner one is part of the same
    /// lines, and both spans are where that text is.
    #[test]
    fn a_span_holds_spans() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                create(1, flow_of_width(300.0)),
                create(2, flow_def()),
                create(3, text_def("a ")),
                create(4, flow_def()),
                create(5, text_def("b")),
                create(6, text_def(" c")),
                children(4, &[5]),
                children(2, &[3, 4, 6]),
                children(1, &[2]),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let drawn = core.draw(window(), &mut text);

        assert_eq!(glyph_runs(&drawn), 1);
        assert_eq!(all_text(&mut core).as_deref(), Some("a b c"));
        assert_eq!(core.bounds(4), core.bounds(5));
        let (x, y) = centre(core.bounds(5).unwrap());
        assert_eq!(core.hit(x, y), Some(5));
        let outer = core.bounds(2).unwrap();
        let last = core.bounds(6).unwrap();
        assert!((outer.x + outer.width - (last.x + last.width)).abs() < 0.5);
    }

    /// A span on two lines has a rectangle for each, and its fill is drawn
    /// for each, under the text.
    #[test]
    fn a_spans_fill_is_drawn_for_each_line_it_is_on() {
        let green = Color::rgb(0.0, 1.0, 0.0);
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                create(1, flow_of_width(120.0)),
                create(2, text_def("Before ")),
                create(
                    3,
                    RenderNodeDef {
                        style: NodeStyle::Fill(BoxStyle {
                            background: Some(green),
                            opacity: 1.0,
                            ..BoxStyle::default()
                        }),
                        ..flow_def()
                    },
                ),
                create(4, text_def("a span long enough to be on several lines")),
                children(3, &[4]),
                children(1, &[2, 3]),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let drawn = core.draw(window(), &mut text);

        let fills: Vec<(usize, Rect)> = drawn
            .iter()
            .enumerate()
            .filter_map(|(at, c)| match c {
                Command::Quad(q) if q.background == Some(green) => Some((at, q.bounds)),
                _ => None,
            })
            .collect();
        assert!(fills.len() >= 2, "a fill for each line: {fills:?}");
        let glyphs = drawn
            .iter()
            .position(|c| matches!(c, Command::Glyphs(_)))
            .expect("the text");
        assert!(fills.iter().all(|(at, _)| *at < glyphs), "under the text");
        let tops: Vec<f32> = fills.iter().map(|(_, r)| r.y).collect();
        assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");

        // A point in the second line's rectangle is in the span's text.
        let (x, y) = centre(fills[1].1);
        assert_eq!(core.hit(x, y), Some(4));
    }

    /// A new fill on a span is painted without the text being laid out
    /// again, which is what a link's hovered background costs.
    #[test]
    fn a_spans_new_fill_is_painted_without_a_solve() {
        let fill = |colour| {
            NodeStyle::Fill(BoxStyle {
                background: Some(colour),
                opacity: 1.0,
                ..BoxStyle::default()
            })
        };
        let (plain, hovered) = (Color::rgb(0.0, 1.0, 0.0), Color::rgb(0.0, 0.0, 1.0));
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut ops = read_the_docs(RenderNodeDef {
            style: fill(plain),
            ..flow_def()
        });
        ops.extend([
            children(3, &[4, 5]),
            children(1, &[2, 3, 6]),
            RenderOp::SetRoot(Some(1)),
        ]);
        core.apply(&ops, &mut text);
        core.draw(window(), &mut text);
        let solves = core.solves;

        core.apply(
            &[RenderOp::SetStyle(StyleOp {
                id: 3,
                style: fill(hovered),
            })],
            &mut text,
        );
        let drawn = core.draw(window(), &mut text);

        assert_eq!(core.solves, solves, "nothing was laid out again");
        assert!(
            drawn
                .iter()
                .any(|c| matches!(c, Command::Quad(q) if q.background == Some(hovered))),
            "the new fill is drawn"
        );
    }

    /// A flow container with lines of its own keeps them when its fill
    /// changes, as a link by itself does when the pointer comes over it.
    #[test]
    fn a_flow_containers_new_fill_keeps_its_text() {
        let fill = |colour| {
            NodeStyle::Fill(BoxStyle {
                background: Some(colour),
                opacity: 1.0,
                ..BoxStyle::default()
            })
        };
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                create(
                    1,
                    RenderNodeDef {
                        style: fill(Color::rgb(0.0, 1.0, 0.0)),
                        ..flow_of_width(300.0)
                    },
                ),
                create(2, text_def("a link by itself")),
                children(1, &[2]),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        assert_eq!(glyph_runs(&core.draw(window(), &mut text)), 1);
        let solves = core.solves;

        core.apply(
            &[RenderOp::SetStyle(StyleOp {
                id: 1,
                style: fill(Color::rgb(0.0, 0.0, 1.0)),
            })],
            &mut text,
        );
        let drawn = core.draw(window(), &mut text);

        assert_eq!(glyph_runs(&drawn), 1, "the text is still drawn");
        assert_eq!(all_text(&mut core).as_deref(), Some("a link by itself"));
        assert_eq!(core.solves, solves, "and was not laid out again");
    }

    /// A flow container that is not inside another lays out lines of its
    /// own, whether it began there or was a span and has been moved.
    #[test]
    fn a_span_taken_out_of_a_flow_container_has_lines_of_its_own() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut ops = read_the_docs(flow_def());
        ops.extend([
            create(10, RenderNodeDef::default()),
            children(3, &[4, 5]),
            children(1, &[2, 3, 6]),
            children(10, &[1]),
            RenderOp::SetRoot(Some(10)),
        ]);
        core.apply(&ops, &mut text);
        core.draw(window(), &mut text);

        // The span leaves the sentence and goes beneath it in the column.
        core.apply(&[children(1, &[2, 6]), children(10, &[1, 3])], &mut text);
        let drawn = core.draw(window(), &mut text);

        assert_eq!(glyph_runs(&drawn), 2, "the sentence and the span");
        assert_eq!(
            all_text(&mut core).as_deref(),
            Some("Read  now.\nthe docs"),
            "the span's text is no longer in the sentence"
        );
        let (sentence, span) = (core.bounds(1).unwrap(), core.bounds(3).unwrap());
        assert!(span.width > 0.0 && span.y >= sentence.y + sentence.height);
        let (x, y) = centre(core.bounds(5).unwrap());
        assert_eq!(core.hit(x, y), Some(5));
    }

    /// A text taken out of a flow container and put in a column is shaped
    /// by itself again.
    #[test]
    fn a_text_taken_out_of_a_flow_container_is_shaped_by_itself() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        core.apply(
            &[
                create(10, RenderNodeDef::default()),
                create(1, flow_of_width(300.0)),
                create(2, text_def("one ")),
                create(3, text_def("two")),
                children(1, &[2, 3]),
                children(10, &[1]),
                RenderOp::SetRoot(Some(10)),
            ],
            &mut text,
        );
        core.draw(window(), &mut text);

        core.apply(&[children(1, &[2]), children(10, &[1, 3])], &mut text);
        let drawn = core.draw(window(), &mut text);

        assert_eq!(glyph_runs(&drawn), 2);
        let moved = core.bounds(3).unwrap();
        assert!(moved.width > 0.0 && moved.height > 0.0, "{moved:?}");
    }

    /// A span that goes away takes its text out of the sentence, and one
    /// that stops being a flow container is no longer shown in it.
    #[test]
    fn a_span_that_goes_takes_its_text_with_it() {
        let sentence = |op: RenderOp| {
            let mut core = RenderCore::new();
            let mut text = TextEngine::new();
            let mut ops = read_the_docs(flow_def());
            ops.extend([
                children(3, &[4, 5]),
                children(1, &[2, 3, 6]),
                RenderOp::SetRoot(Some(1)),
            ]);
            core.apply(&ops, &mut text);
            core.draw(window(), &mut text);
            core.apply(&[op], &mut text);
            core.draw(window(), &mut text);
            all_text(&mut core)
        };

        assert_eq!(sentence(RenderOp::Remove(3)).as_deref(), Some("Read  now."));
        let as_a_box = RenderOp::SetLayout(LayoutOp {
            id: 3,
            layout: Layout::default(),
        });
        assert_eq!(sentence(as_a_box).as_deref(), Some("Read  now."));
    }

    #[test]
    fn wheel_over_inline_flow_child_scrolls_ancestor_container() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let scroller = RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(200.0),
                height: Length::Px(60.0),
                overflow_y: Overflow::Scroll,
                ..OwnBox::default()
            },
            layout: Layout::Flex(Flex {
                axis: Axis::Column,
                ..Flex::default()
            }),
            watched: WatchFlags::SCROLL,
            ..RenderNodeDef::default()
        };
        let mut flow = flow_of_width(200.0);
        flow.own_box.height = Length::Px(30.0);
        flow.own_box.shrink = 0.0;
        let mut spacer = box_def(Length::Px(200.0), Length::Px(180.0), Color::rgb(0.9, 0.9, 0.9));
        spacer.own_box.shrink = 0.0;

        core.apply(
            &[
                create(1, scroller),
                create(2, flow),
                create(3, text_def("Read ")),
                create(
                    4,
                    RenderNodeDef {
                        cursor: Cursor::Pointer,
                        ..text_def("the docs")
                    },
                ),
                create(5, spacer),
                children(2, &[3, 4]),
                children(1, &[2, 5]),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let _ = core.draw(
            Size {
                width: 200.0,
                height: 60.0,
            },
            &mut text,
        );
        let _ = core.take_events();

        let link_bounds = core.bounds(4).expect("inline flow child bounds");
        let (cx, cy) = centre(link_bounds);
        assert_eq!(core.hit(cx, cy), Some(4));

        let out = core.pointer(
            PointerInput::Wheel {
                x: cx,
                y: cy,
                dx: 0.0,
                dy: 32.0,
            },
            &text,
        );
        assert!(out.needs_redraw, "wheel over inline span must scroll ancestor");
        assert!(
            matches!(
                out.events.as_slice(),
                [CoreEvent::ScrollChanged(changes)] if changes[0].id == 1 && changes[0].scroll_y > 0.0
            ),
            "expected scroll change on ancestor container 1, got {:?}",
            out.events
        );
    }

    #[test]
    fn diagonal_wheel_chains_remaining_axis_to_outer_scroller() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let outer = RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(120.0),
                height: Length::Px(100.0),
                overflow_y: Overflow::Scroll,
                ..OwnBox::default()
            },
            watched: WatchFlags::SCROLL,
            ..RenderNodeDef::default()
        };
        let inner = RenderNodeDef {
            own_box: OwnBox {
                width: Length::Px(120.0),
                height: Length::Px(240.0),
                shrink: 0.0,
                overflow_x: Overflow::Scroll,
                ..OwnBox::default()
            },
            watched: WatchFlags::SCROLL,
            ..RenderNodeDef::default()
        };
        let mut wide = box_def(Length::Px(300.0), Length::Px(240.0), Color::rgb(0.2, 0.4, 0.6));
        wide.own_box.shrink = 0.0;

        core.apply(
            &[
                create(1, outer),
                create(2, inner),
                create(3, wide),
                children(2, &[3]),
                children(1, &[2]),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let _ = core.draw(
            Size {
                width: 120.0,
                height: 100.0,
            },
            &mut text,
        );
        let _ = core.take_events();

        let out = core.pointer(
            PointerInput::Wheel {
                x: 40.0,
                y: 40.0,
                dx: 24.0,
                dy: 36.0,
            },
            &text,
        );
        assert!(out.needs_redraw);
        let changes = match out.events.as_slice() {
            [CoreEvent::ScrollChanged(c)] => c,
            other => panic!("expected ScrollChanged, got {other:?}"),
        };
        let inner_sc = changes.iter().find(|c| c.id == 2).expect("inner x scroll");
        let outer_sc = changes.iter().find(|c| c.id == 1).expect("outer y scroll");
        assert_eq!(inner_sc.scroll_x, 24.0);
        assert_eq!(outer_sc.scroll_y, 36.0);
    }

    #[test]
    fn text_geometry_after_set_content_breaks_lines_before_layout() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut tdef = text_def("Line 1");
        tdef.own_box.width = Length::Px(200.0);
        core.apply(
            &[create(1, tdef), RenderOp::SetRoot(Some(1))],
            &mut text,
        );
        let _ = core.draw(
            Size {
                width: 200.0,
                height: 120.0,
            },
            &mut text,
        );

        // Update text to three lines WITHOUT running draw() yet.
        let multi = "Line 1\nLine 2\nLine 3";
        core.apply(
            &[RenderOp::SetContent(ContentOp {
                id: 1,
                content: multi.to_owned(),
            })],
            &mut text,
        );

        let end_caret = core
            .text_caret_rect(1, multi.len() as u32, &mut text)
            .expect("caret rect at end of multi-line text");
        let start_caret = core
            .text_caret_rect(1, 0, &mut text)
            .expect("caret rect at start of multi-line text");
        assert!(
            end_caret.height > 0.0,
            "caret height must be positive, got {end_caret:?}"
        );
        assert!(
            end_caret.y > start_caret.y + start_caret.height,
            "line 3 caret ({end_caret:?}) must sit below line 1 ({start_caret:?})"
        );
        assert!(!core.text_range_rects(1, 0, multi.len() as u32, &mut text).is_empty());
    }

    #[test]
    fn pointer_focus_and_capture_do_not_jump_editable_to_eof() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut outer = box_def(Length::Px(200.0), Length::Px(80.0), Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        outer.focusable = true;

        let mut scroll = box_def(Length::Px(200.0), Length::Px(80.0), Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        scroll.own_box.overflow_y = Overflow::Scroll;
        scroll.watched = WatchFlags::SCROLL;

        let body: String = (1..=30)
            .map(|i| format!("Line {i:02} editable markdown text"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut editable = text_def(&body);
        editable.editable = true;
        editable.own_box.width = Length::Px(180.0);

        core.apply(
            &[
                create(1, outer),
                create(2, scroll),
                create(3, editable),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 2,
                    children: vec![3],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let avail = Size {
            width: 200.0,
            height: 80.0,
        };
        let _ = core.draw(avail, &mut text);
        assert!(core.reaches[&2].height > 100.0, "text should overflow scroll box");

        // Click near line 1 while unfocused, then simulate async guest `Answer::Capture`.
        let _ = core.pointer(
            PointerInput::Button {
                x: 20.0,
                y: 10.0,
                button: 0,
                down: true,
            },
            &text,
        );
        assert!(core.capture_pointer(Some(2)));
        let _ = core.draw(avail, &mut text);
        assert_eq!(
            core.nodes[&2].scroll.1, 0.0,
            "pointer press + capture must not jump scroll to EOF"
        );
        assert!(
            core.selection_in(3)
                .is_none_or(|s| s.focus < body.len() as u32),
            "host selection must not jump to EOF"
        );

        // Release mouse button, then verify late `capture_pointer` is rejected.
        let _ = core.pointer(
            PointerInput::Button {
                x: 20.0,
                y: 10.0,
                button: 0,
                down: false,
            },
            &text,
        );
        assert_eq!(core.captured(), None);
        assert!(
            !core.capture_pointer(Some(2)),
            "capture_pointer must reject capture after mouse button is already up"
        );
        assert_eq!(core.captured(), None);
    }

    #[test]
    fn guest_select_is_preserved_across_capture_pointer() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut outer = box_def(Length::Px(200.0), Length::Px(80.0), Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        outer.focusable = true;

        let mut editable = text_def("Hello world from ZenaFX");
        editable.editable = true;

        core.apply(
            &[
                create(1, outer),
                create(2, editable),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let _ = core.draw(
            Size {
                width: 200.0,
                height: 80.0,
            },
            &mut text,
        );
        let _ = core.pointer(
            PointerInput::Button {
                x: 20.0,
                y: 10.0,
                button: 0,
                down: true,
            },
            &text,
        );
        assert!(core.select(2, TextSelection { anchor: 6, focus: 11 }));
        assert!(core.capture_pointer(Some(1)));
        assert_eq!(
            core.selection_in(2),
            Some(TextSelection { anchor: 6, focus: 11 })
        );
    }

    #[test]
    fn scrollbar_thumb_drag_and_track_click_scroll_without_selecting_text() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let mut scroll = box_def(Length::Px(200.0), Length::Px(100.0), Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 });
        scroll.own_box.overflow_y = Overflow::Scroll;
        scroll.cursor = Cursor::Text;
        scroll.watched = WatchFlags::SCROLL;

        let body: String = (1..=30)
            .map(|i| format!("Row {i:02} selectable preview content"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut content = text_def(&body);
        content.own_box.width = Length::Px(180.0);

        core.apply(
            &[
                create(1, scroll),
                create(2, content),
                RenderOp::SetChildren(ChildrenOp {
                    parent: 1,
                    children: vec![2],
                }),
                RenderOp::SetRoot(Some(1)),
            ],
            &mut text,
        );
        let avail = Size {
            width: 200.0,
            height: 100.0,
        };
        let _ = core.draw(avail, &mut text);
        let _ = core.take_events();
        let reach_y = core.reaches[&1].height;
        assert!(reach_y > 100.0);

        // Hover over the vertical scrollbar strip on the right edge (x = 195).
        let mv = core.pointer(PointerInput::Moved { x: 195.0, y: 12.0 }, &text);
        assert!(mv.needs_redraw);
        assert_eq!(mv.target, None);
        assert_eq!(core.cursor(), Cursor::Default);

        // Press on thumb near top and drag downward.
        let down = core.pointer(
            PointerInput::Button {
                x: 195.0,
                y: 12.0,
                button: 0,
                down: true,
            },
            &text,
        );
        assert!(down.needs_redraw);
        assert_eq!(down.target, None);

        let drag = core.pointer(PointerInput::Moved { x: 195.0, y: 70.0 }, &text);
        assert!(drag.needs_redraw);
        assert_eq!(drag.target, None);
        let after_drag = core.nodes[&1].scroll.1;
        assert!(
            after_drag > 50.0,
            "thumb drag should scroll container, got {after_drag}"
        );
        assert!(
            drag.events
                .iter()
                .any(|e| matches!(e, CoreEvent::ScrollChanged(_))),
            "scrollbar drag should emit CoreEvent::ScrollChanged"
        );
        assert_eq!(
            core.selection_in(2),
            None,
            "scrollbar drag must not select text underneath"
        );

        let up = core.pointer(
            PointerInput::Button {
                x: 195.0,
                y: 70.0,
                button: 0,
                down: false,
            },
            &text,
        );
        assert_eq!(up.target, None);

        // Track click near the top should jump-scroll back up toward 0.
        let _ = core.draw(avail, &mut text);
        let track_down = core.pointer(
            PointerInput::Button {
                x: 195.0,
                y: 5.0,
                button: 0,
                down: true,
            },
            &text,
        );
        assert!(track_down.needs_redraw);
        assert_eq!(track_down.target, None);
        assert!(
            core.nodes[&1].scroll.1 < after_drag,
            "track click above thumb should jump-scroll up ({} vs {after_drag})",
            core.nodes[&1].scroll.1
        );
        let _ = core.pointer(
            PointerInput::Button {
                x: 195.0,
                y: 5.0,
                button: 0,
                down: false,
            },
            &text,
        );
        assert_eq!(core.selection_in(2), None);
    }

    #[test]
    fn split_pane_touching_sibling_and_shared_clip_scroll_view_fires_scroll_blit() {
        let mut core = RenderCore::new();
        let mut text = TextEngine::new();
        let white = Color { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
        let pane_bg = Color { r: 0.96, g: 0.96, b: 0.98, a: 1.0 };
        let bar_bg = Color { r: 0.90, g: 0.90, b: 0.93, a: 1.0 };
        let code_bg = Color { r: 0.14, g: 0.16, b: 0.20, a: 1.0 };

        // Root column (300x200):
        //   - top touching sibling bar (300x30) BEFORE split row
        //   - middle split row (300x150):
        //       left touching sibling pane (100x150) BEFORE scroll
        //       middle Overflow::Hidden wrapper (150x150) sharing the EXACT same
        //         clip_rect as its child ScrollView (150x150) with fragmented
        //         rounded Overflow::Hidden inner clips (tables/code blocks)
        //       right touching sibling pane (50x150) AFTER scroll
        //   - bottom touching status bar (300x20) AFTER split row
        let mut root = box_def(Length::Px(300.0), Length::Px(200.0), white);
        root.layout = Layout::Flex(Flex {
            axis: Axis::Column,
            ..Flex::default()
        });
        let mut top_bar = box_def(Length::Px(300.0), Length::Px(30.0), bar_bg);
        top_bar.own_box.shrink = 0.0;
        let mut split_row = box_def(Length::Px(300.0), Length::Px(150.0), white);
        split_row.own_box.shrink = 0.0;
        split_row.layout = Layout::Flex(Flex {
            axis: Axis::Row,
            ..Flex::default()
        });
        let mut left_pane = box_def(Length::Px(100.0), Length::Px(150.0), bar_bg);
        left_pane.own_box.shrink = 0.0;
        let mut mid_wrapper = box_def(Length::Px(150.0), Length::Px(150.0), pane_bg);
        mid_wrapper.own_box.shrink = 0.0;
        mid_wrapper.own_box.overflow_x = Overflow::Hidden;
        mid_wrapper.own_box.overflow_y = Overflow::Hidden;
        let mut scroll = box_def(Length::Px(150.0), Length::Px(150.0), pane_bg);
        scroll.own_box.shrink = 0.0;
        scroll.own_box.overflow_y = Overflow::Scroll;
        scroll.layout = Layout::Flex(Flex {
            axis: Axis::Column,
            ..Flex::default()
        });
        let mut right_pane = box_def(Length::Px(50.0), Length::Px(150.0), bar_bg);
        right_pane.own_box.shrink = 0.0;
        let mut status_bar = box_def(Length::Px(300.0), Length::Px(20.0), bar_bg);
        status_bar.own_box.shrink = 0.0;

        let mut ops = vec![
            create(1, root),
            create(2, top_bar),
            create(3, split_row),
            create(4, left_pane),
            create(5, mid_wrapper),
            create(6, scroll),
            create(7, right_pane),
            create(8, status_bar),
        ];
        let mut child_ids = Vec::new();
        for i in 0..20u32 {
            let cid = 20 + i * 2;
            let mut item = box_def(
                Length::Px(130.0),
                Length::Px(28.0),
                Color {
                    r: 0.2 + (i % 4) as f32 * 0.15,
                    g: 0.35,
                    b: 0.65,
                    a: 1.0,
                },
            );
            item.own_box.shrink = 0.0;
            // Every 3rd item is a rounded Overflow::Hidden container with a child
            // (mimicking code blocks / tables that fragment the clip stack).
            if i % 3 == 0 {
                item.own_box.overflow_x = Overflow::Hidden;
                item.own_box.overflow_y = Overflow::Hidden;
                item.style = NodeStyle::Fill(BoxStyle {
                    background: Some(code_bg),
                    corner_radius: 6.0,
                    ..BoxStyle::default()
                });
                let inner_id = cid + 1;
                let mut inner = box_def(
                    Length::Px(110.0),
                    Length::Px(16.0),
                    Color { r: 0.85, g: 0.90, b: 0.98, a: 1.0 },
                );
                inner.own_box.shrink = 0.0;
                ops.push(create(cid, item));
                ops.push(create(inner_id, inner));
                ops.push(RenderOp::SetChildren(ChildrenOp {
                    parent: cid,
                    children: vec![inner_id],
                }));
            } else {
                ops.push(create(cid, item));
            }
            child_ids.push(cid);
        }
        ops.push(RenderOp::SetChildren(ChildrenOp {
            parent: 1,
            children: vec![2, 3, 8],
        }));
        ops.push(RenderOp::SetChildren(ChildrenOp {
            parent: 3,
            children: vec![4, 5, 7],
        }));
        ops.push(RenderOp::SetChildren(ChildrenOp {
            parent: 5,
            children: vec![6],
        }));
        ops.push(RenderOp::SetChildren(ChildrenOp {
            parent: 6,
            children: child_ids,
        }));
        ops.push(RenderOp::SetRoot(Some(1)));
        core.apply(&ops, &mut text);

        let avail = Size {
            width: 300.0,
            height: 200.0,
        };
        text.set_scale(2.0);
        let mut inc = crate::paint::Painter::new(600, 400);
        inc.set_scale(2.0);

        // Initial render at scroll_y = 0.
        let cmds0 = core.draw(avail, &mut text);
        let blits0 = core.take_scroll_blits();
        let scrollers0 = core.take_cmd_scrollers();
        let _ = inc.draw_with_scrollers_timed(&cmds0, white, &text, &[], &blits0, &scrollers0);

        // Step 1: scroll down by 80px to place the scrollbar thumb near the middle
        // of the track, then step 2: scroll down by 24.5px (49 physical px at 2x),
        // then step 3: scroll back up by 18.5px (37 physical px at 2x).
        // Every step must fire scroll-blit with tiny damage_px and match full-frame
        // rasterization pixel-for-pixel (no ghost scrollbar thumb, no sibling bleed).
        let pane_phys_px = (150 * 2) * (150 * 2); // 90_000 px
        for (step_idx, dy) in [(1, 80.0_f32), (2, 24.5_f32), (3, -18.5_f32)] {
            let out = core.pointer(
                PointerInput::Wheel {
                    x: 175.0,
                    y: 100.0,
                    dx: 0.0,
                    dy,
                },
                &text,
            );
            assert!(out.needs_redraw);
            let cmds = core.draw(avail, &mut text);
            let blits = core.take_scroll_blits();
            let scrollers = core.take_cmd_scrollers();
            assert_eq!(blits.len(), 1, "step {step_idx} must emit one ScrollBlit");
            assert_eq!(blits[0].node_id, 6);
            let _ = inc.draw_with_scrollers_timed(&cmds, white, &text, &[], &blits, &scrollers);
            assert_eq!(
                inc.last_scroll_blits(),
                1,
                "step {step_idx} (dy={dy}): ScrollView inside SplitView with touching siblings and shared clip_rect must fire scroll-blit"
            );
            if step_idx >= 2 {
                assert!(
                    (inc.last_damage_px() as usize) < pane_phys_px * 45 / 100,
                    "step {step_idx} (dy={dy}): expected tiny damage_px (<45% of pane), got {} vs pane {}",
                    inc.last_damage_px(),
                    pane_phys_px
                );
            }
            let mut fresh = crate::paint::Painter::new(600, 400);
            fresh.set_scale(2.0);
            fresh.draw(&cmds, white, &text);
            assert_eq!(
                inc.pixels(),
                fresh.pixels(),
                "step {step_idx} (dy={dy}): scroll-blitted frame must match full-frame render pixel-for-pixel"
            );
        }
    }
}
