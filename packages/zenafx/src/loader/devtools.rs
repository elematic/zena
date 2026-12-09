//! Host implementation of `zenafx:host/devtools@0.1.0`, shared by windowed
//! DevTools (`GuestScene`) and headless test drivers (`zfx --test`).

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{SystemTime, UNIX_EPOCH};

use tokio::sync::mpsc;
use wasmtime::StoreContextMut;
use wasmtime::component::{ComponentType, Lift, Lower, StreamProducer, StreamReader, StreamResult};
use wasmtime::component::Destination;

use super::link::UiHostState;
use super::listeners::Listeners;
use super::platform::{PlatformInspectNodeStyles, PlatformRuntime};
use crate::driver::format_color;
use crate::ui::paint::Painter;
use crate::ui::surface::Wake;
use crate::ui::text::TextEngine;
use zenafx_render::core::{DrawStats, InspectOverlayState, RenderCore, RenderNodeInspect};
use zenafx_render::scene::NodeStyle;
use zenafx_render::types::{Color, Corners, Edges, Overflow, Rect, Role, Size};

static SCREENSHOT_SEQ: AtomicU64 = AtomicU64::new(1);

/// DevTools panel or window placement (`zenafx:host/devtools.dock-mode`).
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
#[repr(u8)]
pub enum DevToolsDockMode {
    #[default]
    #[component(name = "right")]
    Right,
    #[component(name = "bottom")]
    Bottom,
    #[component(name = "window")]
    Window,
}

impl DevToolsDockMode {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "right" | "side" => Ok(Self::Right),
            "bottom" => Ok(Self::Bottom),
            "window" | "floating" => Ok(Self::Window),
            other => Err(format!(
                "invalid --devtools-dock value {other:?} (expected right, bottom, or window)"
            )),
        }
    }
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectDecl {
    pub property: String,
    pub value: String,
    #[component(name = "is-default")]
    pub is_default: bool,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsMatchedRule {
    #[component(name = "stylesheet-id")]
    pub stylesheet_id: u32,
    pub reach: String,
    #[component(name = "rule-index")]
    pub rule_index: u32,
    pub condition: String,
    pub declarations: Vec<DevToolsInspectDecl>,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsResolvedProperty {
    pub property: String,
    pub value: String,
    pub origin: String,
    #[component(name = "is-default")]
    pub is_default: bool,
    pub inherits: bool,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectFlag {
    pub name: String,
    pub value: bool,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectNumber {
    pub name: String,
    pub value: f32,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectNodeInfo {
    pub id: u32,
    #[component(name = "logical-id")]
    pub logical_id: Option<u32>,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub kind: String,
    pub bounds: Option<Rect>,
    pub clip: Option<Rect>,
    pub padding: Edges,
    pub margin: Edges,
    #[component(name = "border-widths")]
    pub border_widths: Edges,
    #[component(name = "corner-radii")]
    pub corner_radii: Corners,
    #[component(name = "scroll-x")]
    pub scroll_x: f32,
    #[component(name = "scroll-y")]
    pub scroll_y: f32,
    #[component(name = "reach-width")]
    pub reach_width: f32,
    #[component(name = "reach-height")]
    pub reach_height: f32,
    #[component(name = "overflow-x")]
    pub overflow_x: String,
    #[component(name = "overflow-y")]
    pub overflow_y: String,
    pub opacity: f32,
    pub background: Option<String>,
    #[component(name = "border-color")]
    pub border_color: Option<String>,
    pub text: Option<String>,
    pub cursor: String,
    pub focusable: bool,
    pub editable: bool,
    pub unselectable: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub spilled: bool,
    pub role: Option<String>,
    #[component(name = "a11y-name")]
    pub a11y_name: Option<String>,
    #[component(name = "a11y-description")]
    pub a11y_description: Option<String>,
    #[component(name = "a11y-level")]
    pub a11y_level: Option<u8>,
    #[component(name = "a11y-live")]
    pub a11y_live: Option<String>,
    #[component(name = "a11y-value-now")]
    pub a11y_value_now: Option<f32>,
    #[component(name = "a11y-value-min")]
    pub a11y_value_min: Option<f32>,
    #[component(name = "a11y-value-max")]
    pub a11y_value_max: Option<f32>,
    #[component(name = "a11y-value-text")]
    pub a11y_value_text: Option<String>,
    #[component(name = "a11y-states")]
    pub a11y_states: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectNodeDetail {
    pub node: DevToolsInspectNodeInfo,
    #[component(name = "logical-parent")]
    pub logical_parent: Option<u32>,
    #[component(name = "logical-children")]
    pub logical_children: Vec<u32>,
    #[component(name = "is-slot")]
    pub is_slot: bool,
    #[component(name = "interior-owner")]
    pub interior_owner: Option<u32>,
    #[component(name = "scope-owner")]
    pub scope_owner: Option<u32>,
    #[component(name = "attached-stylesheets")]
    pub attached_stylesheets: Vec<u32>,
    #[component(name = "matched-rules")]
    pub matched_rules: Vec<DevToolsMatchedRule>,
    #[component(name = "inline-declarations")]
    pub inline_declarations: Vec<DevToolsInspectDecl>,
    #[component(name = "resolved-properties")]
    pub resolved_properties: Vec<DevToolsResolvedProperty>,
    #[component(name = "active-flags")]
    pub active_flags: Vec<DevToolsInspectFlag>,
    pub numbers: Vec<DevToolsInspectNumber>,
    #[component(name = "a11y-parent")]
    pub a11y_parent: Option<u32>,
    #[component(name = "a11y-children")]
    pub a11y_children: Vec<u32>,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsFrameTimings {
    #[component(name = "frame-index")]
    pub frame_index: u64,
    #[component(name = "guest-ms")]
    pub guest_ms: f64,
    #[component(name = "style-ms")]
    pub style_ms: f64,
    #[component(name = "layout-ms")]
    pub layout_ms: f64,
    #[component(name = "display-list-ms")]
    pub display_list_ms: f64,
    #[component(name = "raster-ms")]
    pub raster_ms: f64,
    #[component(name = "present-ms")]
    pub present_ms: f64,
    #[component(name = "total-ms")]
    pub total_ms: f64,
    #[component(name = "total-nodes")]
    pub total_nodes: u32,
    #[component(name = "visible-nodes")]
    pub visible_nodes: u32,
    pub quads: u32,
    #[component(name = "glyph-runs")]
    pub glyph_runs: u32,
    pub solves: u32,
    #[component(name = "dirty-rects")]
    pub dirty_rects: u32,
    #[component(name = "scroll-blits")]
    pub scroll_blits: u32,
    #[component(name = "paint-cache-hits")]
    pub paint_cache_hits: u64,
    #[component(name = "guest-entries")]
    pub guest_entries: u32,
    pub writes: u32,
    #[component(name = "events-delivered")]
    pub events_delivered: u32,
}

#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectSnapshot {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    #[component(name = "focused-node")]
    pub focused_node: Option<u32>,
    #[component(name = "selected-node")]
    pub selected_node: Option<u32>,
    #[component(name = "hovered-node")]
    pub hovered_node: Option<u32>,
    #[component(name = "inspect-enabled")]
    pub inspect_enabled: bool,
    #[component(name = "measure-enabled")]
    pub measure_enabled: bool,
    pub nodes: Vec<DevToolsInspectNodeInfo>,
    pub stats: DevToolsFrameTimings,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DevToolsInspectEvent {
    pub enabled: bool,
    pub measure: bool,
    #[component(name = "hovered-node")]
    pub hovered_node: Option<u32>,
    #[component(name = "selected-node")]
    pub selected_node: Option<u32>,
    #[component(name = "tree-changed")]
    pub tree_changed: bool,
}

/// Latest presented viewport dimensions and raster/present telemetry.
#[derive(Copy, Clone, Debug)]
pub struct ViewportTelemetry {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub frame_index: u64,
    pub guest_us: u64,
    pub style_us: u64,
    pub raster_us: u64,
    pub present_us: u64,
    pub dirty_rects: u32,
    pub scroll_blits: u32,
    pub paint_cache_hits: u64,
}

impl Default for ViewportTelemetry {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            scale: 1.0,
            frame_index: 0,
            guest_us: 0,
            style_us: 0,
            raster_us: 0,
            present_us: 0,
            dirty_rects: 0,
            scroll_blits: 0,
            paint_cache_hits: 0,
        }
    }
}

/// Host capability backing `zenafx:host/devtools@0.1.0`.
pub trait DevToolsHost: Send + Sync {
    fn inspect_tree(&self) -> DevToolsInspectSnapshot;
    fn inspect_node(&self, id: u32) -> Option<DevToolsInspectNodeDetail>;
    fn frame_stats(&self) -> DevToolsFrameTimings;
    fn set_inspect_mode(&self, enabled: bool, measure: bool);
    fn pick_node(&self, x: f32, y: f32) -> Option<u32>;
    fn select_node(&self, id: Option<u32>);
    fn hover_node(&self, id: Option<u32>);
    fn selected_node(&self) -> Option<u32>;
    fn hovered_node(&self) -> Option<u32>;
    fn focus_node(&self, id: u32) -> bool;
    fn watch_inspect_in_store(
        &self,
        store: StoreContextMut<'_, UiHostState>,
    ) -> wasmtime::Result<StreamReader<DevToolsInspectEvent>>;
    fn set_dock_mode(&self, mode: DevToolsDockMode);
    fn get_dock_mode(&self) -> DevToolsDockMode;
    fn capture_screenshot(
        &self,
        node_id: Option<u32>,
        path: Option<&str>,
    ) -> std::result::Result<String, String>;
}

/// Registry of active `watch-inspect` streams.
#[derive(Clone, Default)]
pub struct InspectSubscribers {
    next_id: Arc<AtomicU64>,
    channels: Arc<Mutex<HashMap<u64, mpsc::UnboundedSender<DevToolsInspectEvent>>>>,
}

impl InspectSubscribers {
    pub fn subscribe(&self) -> (u64, mpsc::UnboundedReceiver<DevToolsInspectEvent>) {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::unbounded_channel();
        self.channels.lock().unwrap().insert(id, tx);
        (id, rx)
    }

    pub fn notify(&self, event: DevToolsInspectEvent) {
        let mut channels = self.channels.lock().unwrap();
        channels.retain(|_, tx| tx.send(event).is_ok());
    }

    fn remove(&self, id: u64) {
        self.channels.lock().unwrap().remove(&id);
    }
}

pub struct InspectEventStream {
    id: u64,
    rx: mpsc::UnboundedReceiver<DevToolsInspectEvent>,
    subscribers: InspectSubscribers,
}

impl InspectEventStream {
    pub fn open(
        mut store: StoreContextMut<'_, UiHostState>,
        subscribers: InspectSubscribers,
        initial: Option<DevToolsInspectEvent>,
    ) -> wasmtime::Result<StreamReader<DevToolsInspectEvent>> {
        let (id, rx) = subscribers.subscribe();
        if let Some(ev) = initial {
            if let Some(tx) = subscribers.channels.lock().unwrap().get(&id) {
                let _ = tx.send(ev);
            }
        }
        StreamReader::new(
            &mut store,
            Self {
                id,
                rx,
                subscribers,
            },
        )
    }
}

impl StreamProducer<UiHostState> for InspectEventStream {
    type Item = DevToolsInspectEvent;
    type Buffer = Option<DevToolsInspectEvent>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _store: StoreContextMut<'a, UiHostState>,
        mut destination: Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        match self.rx.poll_recv(cx) {
            Poll::Pending if finish => Poll::Ready(Ok(StreamResult::Cancelled)),
            Poll::Pending => Poll::Pending,
            Poll::Ready(Some(mut ev)) => {
                while let Ok(newer) = self.rx.try_recv() {
                    ev.tree_changed |= newer.tree_changed;
                    ev.enabled = newer.enabled;
                    ev.measure = newer.measure;
                    ev.hovered_node = newer.hovered_node;
                    ev.selected_node = newer.selected_node;
                }
                destination.set_buffer(Some(ev));
                Poll::Ready(Ok(StreamResult::Completed))
            }
            Poll::Ready(None) => Poll::Ready(Ok(StreamResult::Dropped)),
        }
    }
}

impl Drop for InspectEventStream {
    fn drop(&mut self) {
        self.subscribers.remove(self.id);
    }
}

fn overflow_label(o: Overflow) -> String {
    match o {
        Overflow::Clip => "clip".to_owned(),
        Overflow::Hidden => "hidden".to_owned(),
        Overflow::Scroll => "scroll".to_owned(),
    }
}

pub fn build_inspect_node_info(
    n: &RenderNodeInspect,
    logical_id: Option<u32>,
) -> DevToolsInspectNodeInfo {
    let (
        background,
        border_color,
        border_widths,
        corner_radii,
        opacity,
    ) = match &n.style {
        NodeStyle::Fill(bs) => (
            bs.background.map(format_color),
            bs.border_color.map(format_color),
            bs.border_widths.unwrap_or(Edges::all(bs.border_width)),
            bs.corner_radii.unwrap_or(Corners::all(bs.corner_radius)),
            bs.opacity,
        ),
        NodeStyle::Vector(vg) => (None, None, Edges::default(), Corners::default(), vg.opacity),
        NodeStyle::Image(ic) => (
            None,
            None,
            Edges::default(),
            Corners::all(ic.corner_radius),
            ic.opacity,
        ),
        _ => (None, None, Edges::default(), Corners::default(), 1.0),
    };
    let reach = n.reach.unwrap_or(Size {
        width: 0.0,
        height: 0.0,
    });
    let (
        role,
        a11y_name,
        a11y_description,
        a11y_level,
        a11y_live,
        a11y_value_now,
        a11y_value_min,
        a11y_value_max,
        a11y_value_text,
    ) = match &n.semantics {
        Some(s) => (
            (s.role != Role::None).then(|| s.role.as_aria_str().to_owned()),
            s.name.clone(),
            s.description.clone(),
            s.level,
            (s.live != zenafx_render::types::LiveRegion::Off)
                .then(|| s.live.as_str().to_owned()),
            s.value_now,
            s.value_min,
            s.value_max,
            s.value_text.clone(),
        ),
        None => (None, None, None, None, None, None, None, None, None),
    };
    DevToolsInspectNodeInfo {
        id: n.id,
        logical_id,
        parent: n.parent,
        children: n.children.clone(),
        kind: n.kind.to_owned(),
        bounds: n.bounds,
        clip: n.clip,
        padding: n.padding,
        margin: n.margin,
        border_widths,
        corner_radii,
        scroll_x: n.scroll.0,
        scroll_y: n.scroll.1,
        reach_width: reach.width,
        reach_height: reach.height,
        overflow_x: overflow_label(n.overflow_x),
        overflow_y: overflow_label(n.overflow_y),
        opacity,
        background,
        border_color,
        text: n.text.clone(),
        cursor: format!("{:?}", n.cursor).to_ascii_lowercase(),
        focusable: n.focusable,
        editable: n.editable,
        unselectable: n.unselectable,
        hovered: n.hovered,
        pressed: n.pressed,
        focused: n.focused,
        spilled: n.spilled,
        role,
        a11y_name,
        a11y_description,
        a11y_level,
        a11y_live,
        a11y_value_now,
        a11y_value_min,
        a11y_value_max,
        a11y_value_text,
        a11y_states: n.states.to_names().into_iter().map(str::to_owned).collect(),
    }
}

fn is_a11y_significant(n: &RenderNodeInspect) -> bool {
    n.semantics.as_ref().is_some_and(|s| {
        s.role != Role::None || s.name.is_some() || s.description.is_some()
    }) || n.focusable
        || n.editable
        || !n.states.to_names().is_empty()
}

/// Compute nearest meaningful accessibility ancestor (`a11y_parent`) and semantic
/// descendants (`a11y_children`) across anonymous layout containers.
pub fn compute_a11y_relations(
    nodes: &[RenderNodeInspect],
    id: u32,
) -> (Option<u32>, Vec<u32>) {
    let by_id: HashMap<u32, &RenderNodeInspect> = nodes.iter().map(|n| (n.id, n)).collect();
    let Some(target) = by_id.get(&id) else {
        return (None, Vec::new());
    };

    let mut a11y_parent = None;
    let mut cur = target.parent;
    while let Some(pid) = cur {
        let Some(pnode) = by_id.get(&pid) else {
            break;
        };
        if is_a11y_significant(pnode) || pnode.parent.is_none() {
            a11y_parent = Some(pid);
            break;
        }
        cur = pnode.parent;
    }

    let mut a11y_children = Vec::new();
    let mut stack: Vec<u32> = target.children.iter().rev().copied().collect();
    while let Some(cid) = stack.pop() {
        let Some(cnode) = by_id.get(&cid) else {
            continue;
        };
        if is_a11y_significant(cnode) {
            a11y_children.push(cid);
        } else {
            for &gc in cnode.children.iter().rev() {
                stack.push(gc);
            }
        }
    }

    (a11y_parent, a11y_children)
}

pub fn build_frame_timings(
    telem: ViewportTelemetry,
    stats: DrawStats,
    solves: u32,
    guest_entries: u32,
    writes: u32,
    events_delivered: u32,
) -> DevToolsFrameTimings {
    let guest_ms = (telem.guest_us as f64) / 1000.0;
    let style_ms = (telem.style_us as f64) / 1000.0;
    let layout_ms = (stats.solve_us as f64) / 1000.0;
    let display_list_ms = (stats.display_list_us as f64) / 1000.0;
    let raster_ms = (telem.raster_us as f64) / 1000.0;
    let present_ms = (telem.present_us as f64) / 1000.0;
    let total_ms = guest_ms + style_ms + layout_ms + display_list_ms + raster_ms + present_ms;
    DevToolsFrameTimings {
        frame_index: telem.frame_index,
        guest_ms,
        style_ms,
        layout_ms,
        display_list_ms,
        raster_ms,
        present_ms,
        total_ms,
        total_nodes: stats.total_nodes,
        visible_nodes: stats.visible_nodes,
        quads: stats.quads,
        glyph_runs: stats.glyph_runs,
        solves,
        dirty_rects: telem.dirty_rects,
        scroll_blits: telem.scroll_blits,
        paint_cache_hits: telem.paint_cache_hits,
        guest_entries,
        writes,
        events_delivered,
    }
}

pub fn build_inspect_node_detail(
    render_nodes: &[RenderNodeInspect],
    id: u32,
    styles: Option<PlatformInspectNodeStyles>,
) -> Option<DevToolsInspectNodeDetail> {
    let raw = render_nodes.iter().find(|n| n.id == id)?;
    let (a11y_parent, a11y_children) = compute_a11y_relations(render_nodes, id);
    let logical_id = styles.as_ref().map(|s| s.logical_id);
    let node = build_inspect_node_info(raw, logical_id);
    match styles {
        Some(st) => Some(DevToolsInspectNodeDetail {
            node,
            logical_parent: st.logical_parent,
            logical_children: st.logical_children,
            is_slot: st.is_slot,
            interior_owner: st.interior_owner,
            scope_owner: st.scope_owner,
            attached_stylesheets: st.attached_stylesheets,
            matched_rules: st
                .matched_rules
                .into_iter()
                .map(|r| DevToolsMatchedRule {
                    stylesheet_id: r.stylesheet_id,
                    reach: r.reach,
                    rule_index: r.rule_index,
                    condition: r.condition,
                    declarations: r
                        .declarations
                        .into_iter()
                        .map(|d| DevToolsInspectDecl {
                            property: d.property,
                            value: d.value,
                            is_default: d.is_default,
                        })
                        .collect(),
                })
                .collect(),
            inline_declarations: st
                .inline_declarations
                .into_iter()
                .map(|d| DevToolsInspectDecl {
                    property: d.property,
                    value: d.value,
                    is_default: d.is_default,
                })
                .collect(),
            resolved_properties: st
                .resolved_properties
                .into_iter()
                .map(|p| DevToolsResolvedProperty {
                    property: p.property,
                    value: p.value,
                    origin: p.origin,
                    is_default: p.is_default,
                    inherits: p.inherits,
                })
                .collect(),
            active_flags: st
                .active_flags
                .into_iter()
                .map(|f| DevToolsInspectFlag {
                    name: f.name,
                    value: f.value,
                })
                .collect(),
            numbers: st
                .numbers
                .into_iter()
                .map(|num| DevToolsInspectNumber {
                    name: num.name,
                    value: num.value,
                })
                .collect(),
            a11y_parent,
            a11y_children,
        }),
        None => Some(DevToolsInspectNodeDetail {
            node,
            logical_parent: None,
            logical_children: Vec::new(),
            is_slot: false,
            interior_owner: None,
            scope_owner: None,
            attached_stylesheets: Vec::new(),
            matched_rules: Vec::new(),
            inline_declarations: Vec::new(),
            resolved_properties: Vec::new(),
            active_flags: Vec::new(),
            numbers: Vec::new(),
            a11y_parent,
            a11y_children,
        }),
    }
}

/// Generate a timestamped screenshot filename (`zenafx-screenshot-<ts>-<n>.png`).
pub fn default_screenshot_path() -> PathBuf {
    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = SCREENSHOT_SEQ.fetch_add(1, Ordering::Relaxed);
    PathBuf::from(format!("zenafx-screenshot-{ts}-{seq}.png"))
}

/// Rasterize the current frame of `(platform, core, text)` without forcing any
/// inspect overlay into the pixels, optionally cropping to `node_id`'s bounds,
/// and save as a PNG file.
#[allow(clippy::too_many_arguments)]
pub fn capture_scene_png_to_file(
    platform: &Arc<Mutex<PlatformRuntime>>,
    core: &Arc<Mutex<RenderCore>>,
    text: &Arc<Mutex<TextEngine>>,
    background: Color,
    width: u32,
    height: u32,
    scale: f32,
    node_id: Option<u32>,
    path: Option<&str>,
) -> std::result::Result<String, String> {
    let w = width.max(1);
    let h = height.max(1);
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let size = Size {
        width: w as f32,
        height: h as f32,
    };

    let mut painter = Painter::new(
        (w as f32 * scale).round().clamp(1.0, u16::MAX as f32) as u16,
        (h as f32 * scale).round().clamp(1.0, u16::MAX as f32) as u16,
    );
    painter.set_scale(scale);

    let crop_rect = {
        let mut rt = platform.lock().unwrap();
        let saved_inspect = {
            let mut c = core.lock().unwrap();
            let prev = c.inspect_state();
            if prev != InspectOverlayState::default() {
                c.set_inspect_state(InspectOverlayState::default());
            }
            prev
        };
        let (commands, _, _, _) = rt
            .draw_with_owed(size)
            .map_err(|e| format!("platform draw failed: {e:?}"))?;
        let crop_rect = if let Some(nid) = node_id {
            let c = core.lock().unwrap();
            let bounds = c
                .inspect_node(nid)
                .and_then(|n| n.bounds)
                .ok_or_else(|| format!("node {nid} not found or has no layout bounds"))?;
            Some(bounds)
        } else {
            None
        };
        {
            let t = text.lock().unwrap();
            painter.draw(&commands, background, &t);
        }
        if saved_inspect != InspectOverlayState::default() {
            core.lock().unwrap().set_inspect_state(saved_inspect);
        }
        crop_rect
    };

    let png_bytes = painter.to_png(crop_rect, scale)?;
    let out_path: PathBuf = match path {
        Some(p) if !p.trim().is_empty() => PathBuf::from(p),
        _ => default_screenshot_path(),
    };
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create directory {}: {e}", parent.display()))?;
    }
    std::fs::write(&out_path, png_bytes)
        .map_err(|e| format!("failed to write {}: {e}", out_path.display()))?;
    Ok(out_path.display().to_string())
}

/// Live DevTools host controller bound to one inspected `GuestScene`.
pub struct SceneDevToolsController {
    pub platform: Arc<Mutex<PlatformRuntime>>,
    pub core: Arc<Mutex<RenderCore>>,
    pub text: Arc<Mutex<TextEngine>>,
    pub writes: Arc<AtomicU32>,
    pub guest_entries: Arc<AtomicU32>,
    pub listeners: Listeners,
    pub background: Color,
    pub telemetry: Arc<Mutex<ViewportTelemetry>>,
    pub inspect_enabled: Arc<AtomicBool>,
    pub measure_enabled: Arc<AtomicBool>,
    pub dock_mode: Arc<Mutex<DevToolsDockMode>>,
    pub target_wake: Arc<Mutex<Option<Wake>>>,
    pub host_relayout: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    pub subscribers: InspectSubscribers,
}

impl SceneDevToolsController {
    pub fn notify_state(&self, tree_changed: bool) {
        let state = self.core.lock().unwrap().inspect_state();
        self.subscribers.notify(DevToolsInspectEvent {
            enabled: self.inspect_enabled.load(Ordering::Relaxed),
            measure: self.measure_enabled.load(Ordering::Relaxed) || state.measure,
            hovered_node: state.hovered,
            selected_node: state.selected,
            tree_changed,
        });
    }

    pub fn update_telemetry(&self, telem: ViewportTelemetry) {
        *self.telemetry.lock().unwrap() = telem;
    }

    pub fn wake_target(&self) {
        let wake = self.target_wake.lock().unwrap().clone();
        if let Some(wake) = wake {
            wake();
        }
        let relayout = self.host_relayout.lock().unwrap().clone();
        if let Some(cb) = relayout {
            cb();
        }
    }

    pub fn set_target_hover(&self, x: f32, y: f32, alt_measure: bool) -> bool {
        let target = self.core.lock().unwrap().hit_test(x, y);
        let measure = self.measure_enabled.load(Ordering::Relaxed) || alt_measure;
        let changed = {
            let mut core = self.core.lock().unwrap();
            let mut next = core.inspect_state();
            next.hovered = target;
            next.measure = measure;
            core.set_inspect_state(next)
        };
        if changed {
            self.notify_state(false);
        }
        changed
    }

    pub fn click_target(&self, x: f32, y: f32) -> Option<u32> {
        let target = self.core.lock().unwrap().hit_test(x, y);
        if let Some(id) = target {
            let measure = self.measure_enabled.load(Ordering::Relaxed);
            {
                let mut core = self.core.lock().unwrap();
                let mut next = core.inspect_state();
                next.selected = Some(id);
                next.hovered = Some(id);
                next.measure = measure;
                core.set_inspect_state(next);
            }
            self.notify_state(false);
        }
        target
    }

    pub fn set_host_relayout(&self, cb: Box<dyn Fn() + Send + Sync>) {
        *self.host_relayout.lock().unwrap() = Some(Arc::from(cb));
    }
}

impl DevToolsHost for SceneDevToolsController {
    fn inspect_tree(&self) -> DevToolsInspectSnapshot {
        let telem = *self.telemetry.lock().unwrap();
        let (raw, focused, state, solves, stats) = {
            let core = self.core.lock().unwrap();
            (
                core.inspect_tree(),
                core.focused(),
                core.inspect_state(),
                core.solves,
                core.last_draw_stats(),
            )
        };
        let mut nodes = Vec::with_capacity(raw.len());
        {
            let mut rt = self.platform.lock().unwrap();
            for n in &raw {
                let lid = rt.logical_id_for_render(n.id).ok().flatten();
                nodes.push(build_inspect_node_info(n, lid));
            }
        }
        DevToolsInspectSnapshot {
            width: telem.width,
            height: telem.height,
            scale: telem.scale,
            focused_node: focused,
            selected_node: state.selected,
            hovered_node: state.hovered,
            inspect_enabled: self.inspect_enabled.load(Ordering::Relaxed),
            measure_enabled: self.measure_enabled.load(Ordering::Relaxed) || state.measure,
            nodes,
            stats: build_frame_timings(
                telem,
                stats,
                solves,
                self.guest_entries.load(Ordering::Relaxed),
                self.writes.load(Ordering::Relaxed),
                self.listeners.offered(),
            ),
        }
    }

    fn inspect_node(&self, id: u32) -> Option<DevToolsInspectNodeDetail> {
        let raw = self.core.lock().unwrap().inspect_tree();
        let styles = self
            .platform
            .lock()
            .unwrap()
            .inspect_styles(id, false)
            .ok()
            .flatten();
        build_inspect_node_detail(&raw, id, styles)
    }

    fn frame_stats(&self) -> DevToolsFrameTimings {
        let telem = *self.telemetry.lock().unwrap();
        let (solves, stats) = {
            let core = self.core.lock().unwrap();
            (core.solves, core.last_draw_stats())
        };
        build_frame_timings(
            telem,
            stats,
            solves,
            self.guest_entries.load(Ordering::Relaxed),
            self.writes.load(Ordering::Relaxed),
            self.listeners.offered(),
        )
    }

    fn set_inspect_mode(&self, enabled: bool, measure: bool) {
        self.inspect_enabled.store(enabled, Ordering::Relaxed);
        self.measure_enabled.store(measure, Ordering::Relaxed);
        {
            let mut core = self.core.lock().unwrap();
            let mut next = core.inspect_state();
            next.measure = measure;
            if !enabled {
                next.hovered = None;
                next.selected = None;
            }
            core.set_inspect_state(next);
        }
        self.notify_state(false);
        self.wake_target();
    }

    fn pick_node(&self, x: f32, y: f32) -> Option<u32> {
        let id = self.core.lock().unwrap().hit_test(x, y);
        if let Some(nid) = id {
            let measure = self.measure_enabled.load(Ordering::Relaxed);
            let mut core = self.core.lock().unwrap();
            let mut next = core.inspect_state();
            next.selected = Some(nid);
            next.hovered = Some(nid);
            next.measure = measure;
            core.set_inspect_state(next);
        }
        self.notify_state(false);
        self.wake_target();
        id
    }

    fn select_node(&self, id: Option<u32>) {
        {
            let mut core = self.core.lock().unwrap();
            let mut next = core.inspect_state();
            next.selected = id;
            next.measure = self.measure_enabled.load(Ordering::Relaxed);
            core.set_inspect_state(next);
        }
        self.notify_state(false);
        self.wake_target();
    }

    fn hover_node(&self, id: Option<u32>) {
        {
            let mut core = self.core.lock().unwrap();
            let mut next = core.inspect_state();
            next.hovered = id;
            next.measure = self.measure_enabled.load(Ordering::Relaxed);
            core.set_inspect_state(next);
        }
        self.notify_state(false);
        self.wake_target();
    }

    fn selected_node(&self) -> Option<u32> {
        self.core.lock().unwrap().inspect_state().selected
    }

    fn hovered_node(&self) -> Option<u32> {
        self.core.lock().unwrap().inspect_state().hovered
    }

    fn focus_node(&self, id: u32) -> bool {
        let (focused, events) = {
            let mut core = self.core.lock().unwrap();
            let events = core.focus(Some(id));
            (core.focused() == Some(id), events)
        };
        if !events.is_empty() {
            let mut rt = self.platform.lock().unwrap();
            let _ = rt.on_core_events(events);
        }
        self.wake_target();
        focused
    }

    fn watch_inspect_in_store(
        &self,
        store: StoreContextMut<'_, UiHostState>,
    ) -> wasmtime::Result<StreamReader<DevToolsInspectEvent>> {
        let state = self.core.lock().unwrap().inspect_state();
        let initial = Some(DevToolsInspectEvent {
            enabled: self.inspect_enabled.load(Ordering::Relaxed),
            measure: self.measure_enabled.load(Ordering::Relaxed) || state.measure,
            hovered_node: state.hovered,
            selected_node: state.selected,
            tree_changed: true,
        });
        InspectEventStream::open(store, self.subscribers.clone(), initial)
    }

    fn set_dock_mode(&self, mode: DevToolsDockMode) {
        *self.dock_mode.lock().unwrap() = mode;
        self.wake_target();
    }

    fn get_dock_mode(&self) -> DevToolsDockMode {
        *self.dock_mode.lock().unwrap()
    }

    fn capture_screenshot(
        &self,
        node_id: Option<u32>,
        path: Option<&str>,
    ) -> std::result::Result<String, String> {
        let telem = *self.telemetry.lock().unwrap();
        capture_scene_png_to_file(
            &self.platform,
            &self.core,
            &self.text,
            self.background,
            telem.width,
            telem.height,
            telem.scale,
            node_id,
            path,
        )
    }
}
