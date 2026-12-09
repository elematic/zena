//! Headless ZenaFX driver (`DriverSession`), PNG screenshot capture/diffing,
//! WebDriver-style HTTP server, and console DevTools / Perf formatters.
//!
//! Shared by:
//! - `zfx screenshot <app.wasm> -o out.png`
//! - `zfx driver <app.wasm> [--port 0]`
//! - `zfx --test <test_component.wasm>` (in-process `zenafx:host/driver@0.1.0`)
//! - Rust integration tests and Zena `TestHost` / `DriverClient` suites

pub mod devtools;
pub mod http;
pub mod png_io;

use std::collections::VecDeque;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, anyhow};
use wasmtime::Engine;

use crate::loader::{Capabilities, GuestScene};
use crate::ui::events::{KeyEvent, Modifiers, PointerInput};
use crate::ui::paint::Painter;
use crate::ui::surface::Scene;
use crate::ui::types::{Command, FrameEvent};
use zenafx_render::core::RenderNodeInspect;
use zenafx_render::scene::NodeStyle;

pub use devtools::{
    CaretSnapshot, FramePerf, FramePerfExtras, LatencyDistribution, PerfHistory, PerfSummary,
    ScrollSnapshot, SelectionSnapshot, StateSnapshot, current_rss_kb, format_color,
    format_node_inspection, format_perf_line, format_scene_snapshot,
};
pub use png_io::{ScreenshotDiff, compare_painter_to_golden, decode_rgba_png, diff_rgba, encode_rgba_png, painter_to_png};

/// Default settle timeout for headless driver actions.
pub const DEFAULT_SETTLE_TIMEOUT: Duration = Duration::from_secs(5);
/// Maximum number of recent [`FramePerf`] samples kept in [`DriverSession`].
pub const PERF_HISTORY_CAP: usize = 512;

/// JSON-serializable bounding rectangle.
#[derive(Copy, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct JsonRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl From<zenafx_render::types::Rect> for JsonRect {
    fn from(r: zenafx_render::types::Rect) -> Self {
        Self {
            x: r.x,
            y: r.y,
            width: r.width,
            height: r.height,
        }
    }
}

/// JSON-serializable edge insets.
#[derive(Copy, Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct JsonEdges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl From<zenafx_render::types::Edges> for JsonEdges {
    fn from(e: zenafx_render::types::Edges) -> Self {
        Self {
            top: e.top,
            right: e.right,
            bottom: e.bottom,
            left: e.left,
        }
    }
}

/// JSON-serializable inspection snapshot of one render node.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct InspectNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub children: Vec<u32>,
    pub kind: String,
    pub bounds: Option<JsonRect>,
    pub padding: JsonEdges,
    pub margin: JsonEdges,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub reach_x: f32,
    pub reach_y: f32,
    pub text: Option<String>,
    pub background: Option<String>,
    pub border_color: Option<String>,
    pub border_width: f32,
    pub corner_radius: f32,
    pub opacity: f32,
    pub focusable: bool,
    pub editable: bool,
    pub unselectable: bool,
    pub hovered: bool,
    pub pressed: bool,
    pub focused: bool,
    pub spilled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub live: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_now: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_min: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_max: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub states: Vec<String>,
}

impl InspectNode {
    pub fn from_render(n: &RenderNodeInspect) -> Self {
        let (background, border_color, border_width, corner_radius, opacity) = match &n.style {
            NodeStyle::Fill(bs) => (
                bs.background.map(format_color),
                bs.border_color.map(format_color),
                bs.border_width,
                bs.corner_radius,
                bs.opacity,
            ),
            NodeStyle::Vector(vg) => (None, None, 0.0, 0.0, vg.opacity),
            NodeStyle::Image(ic) => (None, None, 0.0, ic.corner_radius, ic.opacity),
            _ => (None, None, 0.0, 0.0, 1.0),
        };
        let reach = n.reach.unwrap_or(zenafx_render::types::Size {
            width: 0.0,
            height: 0.0,
        });
        let (role, name, description, level, live, value_now, value_min, value_max, value_text) =
            match &n.semantics {
                Some(s) => (
                    (s.role != zenafx_render::types::Role::None)
                        .then(|| s.role.as_aria_str().to_owned()),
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
        let states: Vec<String> = n.states.to_names().into_iter().map(str::to_owned).collect();
        Self {
            id: n.id,
            parent: n.parent,
            children: n.children.clone(),
            kind: n.kind.to_owned(),
            bounds: n.bounds.map(JsonRect::from),
            padding: JsonEdges::from(n.padding),
            margin: JsonEdges::from(n.margin),
            scroll_x: n.scroll.0,
            scroll_y: n.scroll.1,
            reach_x: reach.width,
            reach_y: reach.height,
            text: n.text.clone(),
            background,
            border_color,
            border_width,
            corner_radius,
            opacity,
            focusable: n.focusable,
            editable: n.editable,
            unselectable: n.unselectable,
            hovered: n.hovered,
            pressed: n.pressed,
            focused: n.focused,
            spilled: n.spilled,
            role,
            name,
            description,
            level,
            live,
            value_now,
            value_min,
            value_max,
            value_text,
            states,
        }
    }
}

/// JSON-serializable tree inspection payload.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct InspectTree {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub nodes: Vec<InspectNode>,
}

/// Scriptable action used by `zfx screenshot --actions <file.json>`.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum DriverAction {
    Resize {
        width: u32,
        height: u32,
        scale: Option<f32>,
    },
    Move {
        x: f32,
        y: f32,
    },
    Click {
        x: f32,
        y: f32,
    },
    ClickText {
        text: String,
        exact: Option<bool>,
    },
    DoubleClick {
        x: f32,
        y: f32,
    },
    Drag {
        x: f32,
        y: f32,
        x2: f32,
        y2: f32,
        steps: Option<u32>,
    },
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    Key {
        key: String,
        code: Option<String>,
        shift: Option<bool>,
        control: Option<bool>,
        alt: Option<bool>,
        meta: Option<bool>,
    },
    Type {
        text: String,
    },
    WaitMs {
        ms: u64,
    },
    InspectHighlight {
        x: f32,
        y: f32,
    },
    InspectState {
        hovered: Option<u32>,
        selected: Option<u32>,
        measure: bool,
    },
    InspectMeasure {
        selected_x: f32,
        selected_y: f32,
        hovered_x: f32,
        hovered_y: f32,
    },
    Screenshot {
        path: String,
    },
}

/// Headless driver session over one [`GuestScene`] and software [`Painter`].
pub struct DriverSession {
    scene: GuestScene,
    painter: Painter,
    width: u32,
    height: u32,
    scale: f32,
    started: Instant,
    frame_index: u64,
    last_perf: FramePerf,
    perf_history: VecDeque<FramePerf>,
    last_commands: Vec<Command>,
}

fn blit_rgba_rect(
    dst: &mut [u8],
    dst_stride: usize,
    dst_h: usize,
    dst_x: usize,
    dst_y: usize,
    src_w: usize,
    src_h: usize,
    src: &[u8],
) {
    let copy_w = src_w.min(dst_stride.saturating_sub(dst_x));
    let copy_h = src_h.min(dst_h.saturating_sub(dst_y));
    if copy_w == 0 || copy_h == 0 {
        return;
    }
    let row_bytes = copy_w * 4;
    for row in 0..copy_h {
        let src_start = row * src_w * 4;
        let dst_start = ((dst_y + row) * dst_stride + dst_x) * 4;
        if src_start + row_bytes <= src.len() && dst_start + row_bytes <= dst.len() {
            dst[dst_start..dst_start + row_bytes]
                .copy_from_slice(&src[src_start..src_start + row_bytes]);
        }
    }
}

fn fill_rgba_rect(
    dst: &mut [u8],
    dst_stride: usize,
    dst_h: usize,
    rect: crate::ui::types::Rect,
    rgba: [u8; 4],
) {
    if rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let x0 = (rect.x.max(0.0) as usize).min(dst_stride);
    let y0 = (rect.y.max(0.0) as usize).min(dst_h);
    let x1 = ((rect.x + rect.width).ceil().max(0.0) as usize).min(dst_stride);
    let y1 = ((rect.y + rect.height).ceil().max(0.0) as usize).min(dst_h);
    for y in y0..y1 {
        for x in x0..x1 {
            let idx = (y * dst_stride + x) * 4;
            dst[idx..idx + 4].copy_from_slice(&rgba);
        }
    }
}

fn physical_surface_size(width: u32, height: u32, scale: f32) -> (u16, u16) {
    let s = if scale.is_finite() && scale > 0.0 {
        scale.max(0.25)
    } else {
        1.0
    };
    let pw = ((width as f32) * s).round().clamp(1.0, u16::MAX as f32) as u16;
    let ph = ((height as f32) * s).round().clamp(1.0, u16::MAX as f32) as u16;
    (pw, ph)
}

impl DriverSession {
    /// Wrap an already-loaded [`GuestScene`] in a headless driver session.
    ///
    /// `width` and `height` are logical DIPs; the backing [`Painter`] is
    /// sized to `round(width * scale) x round(height * scale)` physical pixels.
    pub fn from_scene(scene: GuestScene, width: u32, height: u32, scale: f32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let scale = if scale.is_finite() && scale > 0.0 {
            scale.max(0.25)
        } else {
            1.0
        };
        let (pw, ph) = physical_surface_size(width, height, scale);
        let mut painter = Painter::new(pw, ph);
        painter.set_scale(scale);
        Self {
            scene,
            painter,
            width,
            height,
            scale,
            started: Instant::now(),
            frame_index: 0,
            last_perf: FramePerf::default(),
            perf_history: VecDeque::with_capacity(PERF_HISTORY_CAP),
            last_commands: Vec::new(),
        }
    }

    /// Load a standalone ZenaFX `.wasm` component into a headless session.
    pub fn load(
        engine: &Engine,
        app_path: &Path,
        platform_path: Option<&Path>,
        capabilities: Capabilities,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<Self> {
        let scene = GuestScene::load_with_options(engine, app_path, platform_path, capabilities)?;
        Ok(Self::from_scene(scene, width, height, scale))
    }

    /// Register all `.ttf`/`.otf` font files from `dir` for deterministic rendering.
    pub fn register_font_dir(&mut self, dir: &Path) -> Result<usize> {
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .with_context(|| format!("failed to read font directory {}", dir.display()))?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
            })
            .collect();
        entries.sort();
        let mut faces = 0usize;
        let text = self.scene.text();
        let mut guard = text.lock().unwrap();
        for path in entries {
            let bytes = std::fs::read(&path)
                .with_context(|| format!("failed to read font file {}", path.display()))?;
            faces += guard.register_font(bytes);
        }
        Ok(faces)
    }

    pub fn scene(&self) -> &GuestScene {
        &self.scene
    }

    pub fn scene_mut(&mut self) -> &mut GuestScene {
        &mut self.scene
    }

    pub fn viewport(&self) -> (u32, u32, f32) {
        (self.width, self.height, self.scale)
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: Option<f32>) {
        self.width = width.max(1);
        self.height = height.max(1);
        if let Some(s) = scale
            && s.is_finite()
            && s > 0.0
        {
            self.scale = s.max(0.25);
        }
        let (pw, ph) = physical_surface_size(self.width, self.height, self.scale);
        self.painter.resize(pw, ph);
        self.painter.set_scale(self.scale);
    }

    /// Run one frame: solve/display-list in `GuestScene` + rasterize via `vello_cpu`.
    pub fn frame(&mut self) -> FramePerf {
        let ev = FrameEvent {
            time_ms: self.started.elapsed().as_secs_f64() * 1000.0,
            width: self.width,
            height: self.height,
            scale: self.scale,
        };
        let bg = self.scene.background();
        let painter = &mut self.painter;
        let (raster_us, commands) =
            self.scene
                .with_frame_blits(ev, |commands, blits, cmd_scrollers, text| {
                    let raster_us = painter.draw_with_scrollers_timed(
                        commands,
                        bg,
                        text,
                        &[],
                        blits,
                        cmd_scrollers,
                    );
                    (raster_us, commands.to_vec())
                });
        self.frame_index += 1;
        let (solves, stats) = self.scene.render_stats();
        let extras = self.scene.take_frame_extras(
            self.painter.last_dirty_rects(),
            self.painter.last_scroll_blits(),
            self.painter.last_damage_px(),
            self.painter.last_tile_reallocs(),
            self.painter.cache_hits(),
        );
        let perf = FramePerf::from_parts(
            self.frame_index,
            self.width,
            self.height,
            self.scale,
            solves,
            stats,
            raster_us,
            0,
            self.scene.guest_entries(),
            self.scene.writes(),
            self.scene.events_delivered(),
            extras,
        );
        self.last_commands = commands;
        self.last_perf = perf;
        if self.perf_history.len() >= PERF_HISTORY_CAP {
            self.perf_history.pop_front();
        }
        self.perf_history.push_back(perf);
        perf
    }

    /// Pump frames and wait until all in-flight input events have been delivered
    /// and the scene settles with no dirty tree mutations remaining.
    pub fn settle(&mut self, timeout: Duration) -> Result<FramePerf> {
        let deadline = Instant::now() + timeout;
        let mut perf = self.frame();
        loop {
            while self.scene.undelivered() > 0 {
                if Instant::now() > deadline {
                    return Err(anyhow!(
                        "timed out waiting for {} undelivered input event(s)",
                        self.scene.undelivered()
                    ));
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            if self.scene.wants_another_frame() {
                perf = self.frame();
                continue;
            }
            // Brief quiescence check for async guest updates triggered by a reply.
            let writes_before = self.scene.writes();
            std::thread::sleep(Duration::from_millis(2));
            if self.scene.undelivered() == 0
                && !self.scene.wants_another_frame()
                && self.scene.writes() == writes_before
            {
                return Ok(perf);
            }
            if Instant::now() > deadline {
                return Ok(perf);
            }
            perf = self.frame();
        }
    }

    pub fn last_perf(&self) -> FramePerf {
        self.last_perf
    }

    pub fn perf_history(&self) -> PerfHistory {
        PerfHistory::from_frames(self.perf_history.iter().copied().collect())
    }

    pub fn reset_perf_history(&mut self) {
        self.perf_history.clear();
    }

    pub fn state_snapshot(&self) -> StateSnapshot {
        self.scene.state_snapshot()
    }

    pub fn last_commands(&self) -> &[Command] {
        &self.last_commands
    }

    /// Inject a pointer move without running `settle()` (for burst testing).
    pub fn pointer_move_raw(&mut self, x: f32, y: f32) -> bool {
        self.scene.pointer(PointerInput::Moved { x, y })
    }

    /// Inject a pointer button press without running `settle()`.
    pub fn pointer_down_raw(&mut self, x: f32, y: f32, button: u8) -> bool {
        self.scene.pointer(PointerInput::Button {
            x,
            y,
            button,
            down: true,
        })
    }

    /// Inject a pointer button release without running `settle()`.
    pub fn pointer_up_raw(&mut self, x: f32, y: f32, button: u8) -> bool {
        self.scene.pointer(PointerInput::Button {
            x,
            y,
            button,
            down: false,
        })
    }

    /// Inject a wheel event without running `settle()` (for 120Hz burst testing).
    pub fn wheel_raw(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> bool {
        self.scene.pointer(PointerInput::Wheel { x, y, dx, dy })
    }

    pub fn pointer_move(&mut self, x: f32, y: f32) -> Result<FramePerf> {
        self.scene.pointer(PointerInput::Moved { x, y });
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn pointer_down(&mut self, x: f32, y: f32, button: u8) -> Result<FramePerf> {
        self.scene.pointer(PointerInput::Button {
            x,
            y,
            button,
            down: true,
        });
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn pointer_up(&mut self, x: f32, y: f32, button: u8) -> Result<FramePerf> {
        self.scene.pointer(PointerInput::Button {
            x,
            y,
            button,
            down: false,
        });
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn click(&mut self, x: f32, y: f32) -> Result<FramePerf> {
        self.pointer_move(x, y)?;
        self.pointer_down(x, y, 0)?;
        self.pointer_up(x, y, 0)
    }

    pub fn double_click(&mut self, x: f32, y: f32) -> Result<FramePerf> {
        self.click(x, y)?;
        self.click(x, y)
    }

    pub fn drag(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        steps: u32,
    ) -> Result<FramePerf> {
        let steps = steps.max(1);
        self.pointer_move(x0, y0)?;
        self.pointer_down(x0, y0, 0)?;
        for i in 1..=steps {
            let t = (i as f32) / (steps as f32);
            let x = x0 + (x1 - x0) * t;
            let y = y0 + (y1 - y0) * t;
            self.pointer_move(x, y)?;
        }
        self.pointer_up(x1, y1, 0)
    }

    pub fn wheel(&mut self, x: f32, y: f32, dx: f32, dy: f32) -> Result<FramePerf> {
        self.scene.pointer(PointerInput::Wheel { x, y, dx, dy });
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn key_down(
        &mut self,
        key: &str,
        code: &str,
        modifiers: Modifiers,
        text: Option<String>,
    ) -> Result<FramePerf> {
        self.scene.key(KeyEvent {
            down: true,
            key: key.to_owned(),
            code: code.to_owned(),
            modifiers,
            repeat: false,
            text,
        });
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn key_up(&mut self, key: &str, code: &str, modifiers: Modifiers) -> Result<FramePerf> {
        self.scene.key(KeyEvent {
            down: false,
            key: key.to_owned(),
            code: code.to_owned(),
            modifiers,
            repeat: false,
            text: None,
        });
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn press_key(&mut self, key: &str, code: &str, modifiers: Modifiers) -> Result<FramePerf> {
        let typed = if key.chars().count() == 1 && !modifiers.control && !modifiers.meta {
            Some(key.to_owned())
        } else {
            None
        };
        self.key_down(key, code, modifiers, typed)?;
        self.key_up(key, code, modifiers)
    }

    pub fn type_text(&mut self, text: &str) -> Result<FramePerf> {
        let mut perf = self.last_perf;
        for ch in text.chars() {
            let s = ch.to_string();
            let mods = Modifiers {
                shift: ch.is_uppercase(),
                ..Modifiers::default()
            };
            let _ = self.key_down(&s, "", mods, Some(s.clone()))?;
            perf = self.key_up(&s, "", mods)?;
        }
        Ok(perf)
    }

    pub fn inspect_tree(&self) -> InspectTree {
        let raw = self.scene.inspect_render_tree();
        InspectTree {
            width: self.width,
            height: self.height,
            scale: self.scale,
            nodes: raw.iter().map(InspectNode::from_render).collect(),
        }
    }

    pub fn inspect_node(&self, id: u32) -> Option<InspectNode> {
        self.scene
            .inspect_render_node(id)
            .map(|n| InspectNode::from_render(&n))
    }

    pub fn inspect_at(&self, x: f32, y: f32) -> Option<InspectNode> {
        let id = self.scene.hit_test(x, y)?;
        self.inspect_node(id)
    }

    pub fn format_inspect_at(&self, x: f32, y: f32) -> Option<String> {
        let id = self.scene.hit_test(x, y)?;
        self.scene.format_inspect_node(id)
    }

    pub fn set_inspect_highlight(&mut self, id: Option<u32>) -> bool {
        self.scene.set_inspect_highlight(id)
    }

    pub fn set_inspect_state(
        &mut self,
        hovered: Option<u32>,
        selected: Option<u32>,
        measure: bool,
    ) -> bool {
        self.scene.set_inspect_state(zenafx_render::core::InspectOverlayState {
            hovered,
            selected,
            measure,
        })
    }

    pub fn devtools_controller(&self) -> std::sync::Arc<crate::loader::devtools::SceneDevToolsController> {
        let ctrl = self.scene.devtools_controller();
        ctrl.update_telemetry(crate::loader::devtools::ViewportTelemetry {
            width: self.width,
            height: self.height,
            scale: self.scale,
            frame_index: self.frame_index,
            guest_us: 0,
            style_us: self.last_perf.style_us(),
            raster_us: self.last_perf.raster_us,
            present_us: 0,
            dirty_rects: self.painter.last_dirty_rects() as u32,
            scroll_blits: self.painter.last_scroll_blits() as u32,
            paint_cache_hits: self.painter.cache_hits(),
        });
        ctrl
    }

    /// Load a `devtools.wasm` component bound to this session's
    /// [`SceneDevToolsController`] into its own headless [`DriverSession`].
    pub fn open_devtools(
        &self,
        devtools_path: &Path,
        width: u32,
        height: u32,
        scale: f32,
    ) -> Result<DriverSession> {
        let eng = crate::loader::engine(false)?;
        let ctrl = self.devtools_controller();
        let scene = GuestScene::load_devtools(&eng, devtools_path, ctrl)?;
        Ok(Self::from_scene(scene, width, height, scale))
    }

    /// Composite this session and a docked `devtools` session into a single
    /// RGBA PNG matching [`crate::ui::surface::compute_docked_layout`].
    pub fn composite_docked_devtools_png(
        &mut self,
        devtools: &mut DriverSession,
        total_w: u32,
        total_h: u32,
        scale: f32,
        mode: crate::loader::devtools::DevToolsDockMode,
    ) -> Result<Vec<u8>> {
        let (total_pw, total_ph) = physical_surface_size(total_w, total_h, scale);
        let Some(dp) = crate::ui::surface::compute_docked_layout(
            total_pw as u32,
            total_ph as u32,
            scale,
            mode,
        ) else {
            self.resize(total_w, total_h, Some(scale));
            let _ = self.settle(DEFAULT_SETTLE_TIMEOUT)?;
            self.frame();
            return self.screenshot_png();
        };

        self.resize(dp.app_log_w, dp.app_log_h, Some(scale));
        let _ = self.settle(DEFAULT_SETTLE_TIMEOUT)?;
        devtools.resize(dp.dev_log_w, dp.dev_log_h, Some(scale));
        let _ = devtools.settle(DEFAULT_SETTLE_TIMEOUT)?;

        let total_pw = total_pw as usize;
        let total_ph = total_ph as usize;
        let mut out_rgba = vec![0u8; total_pw * total_ph * 4];

        self.painter.resize(dp.app_px_w as u16, dp.app_px_h as u16);
        self.painter.set_scale(scale);
        let app_ev = FrameEvent {
            time_ms: self.started.elapsed().as_secs_f64() * 1000.0,
            width: dp.app_log_w,
            height: dp.app_log_h,
            scale,
        };
        let app_bg = self.scene.background();
        let app_painter = &mut self.painter;
        self.scene.with_frame(app_ev, |cmds, text| {
            app_painter.draw(cmds, app_bg, text);
        });
        let (aw, ah) = self.painter.size();
        let mut app_rgba = vec![0u8; (aw as usize) * (ah as usize) * 4];
        self.painter.blit_rgba_unpremul(&mut app_rgba);
        blit_rgba_rect(
            &mut out_rgba,
            total_pw,
            total_ph,
            0,
            0,
            aw as usize,
            ah as usize,
            &app_rgba,
        );

        fill_rgba_rect(&mut out_rgba, total_pw, total_ph, dp.div_px, [0x2d, 0x33, 0x3b, 0xff]);

        devtools.painter.resize(dp.dev_px_w as u16, dp.dev_px_h as u16);
        devtools.painter.set_scale(scale);
        let dev_ev = FrameEvent {
            time_ms: devtools.started.elapsed().as_secs_f64() * 1000.0,
            width: dp.dev_log_w,
            height: dp.dev_log_h,
            scale,
        };
        let dev_bg = devtools.scene.background();
        let dev_painter = &mut devtools.painter;
        devtools.scene.with_frame(dev_ev, |cmds, text| {
            dev_painter.draw(cmds, dev_bg, text);
        });
        let (dw, dh) = devtools.painter.size();
        let mut dev_rgba = vec![0u8; (dw as usize) * (dh as usize) * 4];
        devtools.painter.blit_rgba_unpremul(&mut dev_rgba);
        blit_rgba_rect(
            &mut out_rgba,
            total_pw,
            total_ph,
            dp.dev_px_x,
            dp.dev_px_y,
            dw as usize,
            dh as usize,
            &dev_rgba,
        );

        encode_rgba_png(total_pw as u32, total_ph as u32, &out_rgba)
    }

    /// Save a composited docked DevTools PNG to `path`.
    pub fn save_docked_devtools_screenshot(
        &mut self,
        devtools: &mut DriverSession,
        total_w: u32,
        total_h: u32,
        scale: f32,
        mode: crate::loader::devtools::DevToolsDockMode,
        path: &Path,
    ) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = self.composite_docked_devtools_png(devtools, total_w, total_h, scale, mode)?;
        std::fs::write(path, bytes)
            .with_context(|| format!("failed to write docked screenshot to {}", path.display()))
    }

    /// Save a PNG screenshot of the full viewport or cropped cleanly to `node_id`'s
    /// layout bounds.
    pub fn capture_screenshot(&mut self, node_id: Option<u32>, path: Option<&Path>) -> Result<std::path::PathBuf> {
        let path_str = path.and_then(|p| p.to_str());
        let ctrl = self.devtools_controller();
        let saved = crate::loader::devtools::DevToolsHost::capture_screenshot(
            ctrl.as_ref(),
            node_id,
            path_str,
        )
        .map_err(|e| anyhow!("{e}"))?;
        Ok(std::path::PathBuf::from(saved))
    }

    pub fn query_by_text(&self, needle: &str, exact: bool) -> Vec<InspectNode> {
        self.inspect_tree()
            .nodes
            .into_iter()
            .filter(|n| {
                n.text.as_deref().is_some_and(|t| {
                    if exact {
                        t == needle
                    } else {
                        t.contains(needle)
                    }
                })
            })
            .collect()
    }

    pub fn query_by_role(&self, role: &str) -> Vec<InspectNode> {
        self.inspect_tree()
            .nodes
            .into_iter()
            .filter(|n| n.role.as_deref() == Some(role))
            .collect()
    }

    pub fn env(&self) -> crate::ui::types::HostEnv {
        self.scene.env()
    }

    pub fn set_env(&mut self, env: crate::ui::types::HostEnv) -> Result<FramePerf> {
        self.scene.set_env(env);
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.scene.set_modifiers(modifiers);
    }

    pub fn pointer_cancel(&mut self) -> Result<FramePerf> {
        self.scene.pointer(PointerInput::Cancel);
        self.settle(DEFAULT_SETTLE_TIMEOUT)
    }

    pub fn scene_snapshot(&self) -> String {
        let raw = self.scene.inspect_render_tree();
        format_scene_snapshot(&raw)
    }

    pub fn screenshot_png(&self) -> Result<Vec<u8>> {
        painter_to_png(&self.painter)
    }

    pub fn save_screenshot(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = self.screenshot_png()?;
        std::fs::write(path, bytes)
            .with_context(|| format!("failed to write screenshot to {}", path.display()))
    }

    pub fn compare_screenshot(
        &self,
        golden_path: &Path,
        max_diff_ratio: f32,
        update: bool,
    ) -> Result<ScreenshotDiff> {
        compare_painter_to_golden(&self.painter, golden_path, max_diff_ratio, 1, update)
    }

    /// Execute a list of scripted [`DriverAction`]s in order.
    pub fn run_actions(&mut self, actions: &[DriverAction]) -> Result<()> {
        for action in actions {
            match action {
                DriverAction::Resize {
                    width,
                    height,
                    scale,
                } => {
                    self.resize(*width, *height, *scale);
                    self.settle(DEFAULT_SETTLE_TIMEOUT)?;
                }
                DriverAction::Move { x, y } => {
                    self.pointer_move(*x, *y)?;
                }
                DriverAction::Click { x, y } => {
                    self.click(*x, *y)?;
                }
                DriverAction::ClickText { text, exact } => {
                    let matches = self.query_by_text(text, exact.unwrap_or(false));
                    let first = matches
                        .iter()
                        .find(|n| n.bounds.is_some())
                        .ok_or_else(|| anyhow!("no placed node found matching text {text:?}"))?;
                    let b = first.bounds.unwrap();
                    self.click(b.x + b.width / 2.0, b.y + b.height / 2.0)?;
                }
                DriverAction::DoubleClick { x, y } => {
                    self.double_click(*x, *y)?;
                }
                DriverAction::Drag {
                    x,
                    y,
                    x2,
                    y2,
                    steps,
                } => {
                    self.drag(*x, *y, *x2, *y2, steps.unwrap_or(8))?;
                }
                DriverAction::Wheel { x, y, dx, dy } => {
                    self.wheel(*x, *y, *dx, *dy)?;
                }
                DriverAction::Key {
                    key,
                    code,
                    shift,
                    control,
                    alt,
                    meta,
                } => {
                    let mods = Modifiers {
                        shift: shift.unwrap_or(false),
                        control: control.unwrap_or(false),
                        alt: alt.unwrap_or(false),
                        meta: meta.unwrap_or(false),
                    };
                    self.press_key(key, code.as_deref().unwrap_or(""), mods)?;
                }
                DriverAction::Type { text } => {
                    self.type_text(text)?;
                }
                DriverAction::WaitMs { ms } => {
                    std::thread::sleep(Duration::from_millis(*ms));
                    self.settle(DEFAULT_SETTLE_TIMEOUT)?;
                }
                DriverAction::InspectHighlight { x, y } => {
                    let id = self.scene.hit_test(*x, *y);
                    self.set_inspect_highlight(id);
                    self.frame();
                }
                DriverAction::InspectState {
                    hovered,
                    selected,
                    measure,
                } => {
                    self.set_inspect_state(*hovered, *selected, *measure);
                    self.frame();
                }
                DriverAction::InspectMeasure {
                    selected_x,
                    selected_y,
                    hovered_x,
                    hovered_y,
                } => {
                    let sel = self.scene.hit_test(*selected_x, *selected_y);
                    let hov = self.scene.hit_test(*hovered_x, *hovered_y);
                    self.set_inspect_state(hov, sel, true);
                    self.frame();
                }
                DriverAction::Screenshot { path } => {
                    self.frame();
                    self.save_screenshot(Path::new(path))?;
                }
            }
        }
        Ok(())
    }
}
