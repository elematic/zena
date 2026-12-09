//! `zenafx:host/surface`: the window, its input, and when a frame happens.
//!
//! A frame event is produced when a redraw was requested, and at no other
//! time. The loop runs under [`ControlFlow::Wait`], so an idle application
//! costs nothing — which is why ZenaFX does not sit on `wasi-gfx:surface`,
//! whose runtime wakes every surface 60 times a second whether or not
//! anything was invalidated. "Surface, frames and demand-driven redraw" in
//! `docs/design/zenafx-ui.md`.

use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context as _, Result};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, KeyCode, NamedKey, PhysicalKey};
use winit::window::{CursorIcon, Theme, Window, WindowId};

use super::a11y::{A11ySnapshot, AccessKitBridge};
use super::events::{KeyEvent, Modifiers, PointerInput};
use super::scene::Cursor;
use super::paint::Painter;
use super::text::TextEngine;
use super::types::{Color, Command, FrameEvent, HostEnv, Rect};
use crate::loader::devtools::DevToolsDockMode;

/// How far one notch of a mouse wheel scrolls, in physical pixels. Three
/// lines of body text, near enough, which is what desktops default to.
const WHEEL_NOTCH: f32 = 48.0;

/// Asks the window for a frame. Callable from any thread, any number of
/// times: requests made before the next frame become one frame.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

/// What the window shows.
///
/// This is the seam the loader will sit behind: today [`super::demo`]
/// implements it in Rust, and a guest component implements it once the
/// loader exists. Either way the host owns the frame clock and asks for a
/// display list when a frame is due.
pub trait Scene {
    /// Produce the display list for one frame.
    fn frame(&mut self, frame: FrameEvent) -> Vec<Command>;

    /// Produce the display list for one frame and pass it together with a
    /// consistent [`TextEngine`] snapshot to `f`.
    ///
    /// Scenes whose text engine can be mutated concurrently by a guest worker
    /// override this to hold their platform and text locks across draw and `f`,
    /// guaranteeing every `TextRunId` in the display list stays live while `f`
    /// inspects or rasterizes it.
    fn with_frame_text(&mut self, frame: FrameEvent, f: &mut dyn FnMut(&[Command], &TextEngine)) {
        let commands = self.frame(frame);
        let text = self.text();
        let guard = text.lock().unwrap();
        f(&commands, &guard);
    }

    /// Produce the display list plus explicit scroll-blit hints for one frame.
    fn with_frame_blits_text(
        &mut self,
        frame: FrameEvent,
        f: &mut dyn FnMut(
            &[Command],
            &[zenafx_render::paint::ScrollBlit],
            &[Option<u32>],
            &TextEngine,
        ),
    ) {
        self.with_frame_text(frame, &mut |commands, text| f(commands, &[], &[], text));
    }

    /// The runs this scene's display list refers to.
    ///
    /// A scene owns its text engine: the ids in a `Glyphs` command mean
    /// nothing without the engine that minted them. It is shared rather
    /// than borrowed because a guest scene's engine is also written from
    /// inside the component's store, whose task holds the store for as
    /// long as it is parked.
    fn text(&self) -> Arc<Mutex<TextEngine>>;

    /// What to clear to before drawing.
    fn background(&self) -> Color {
        Color::rgb(1.0, 1.0, 1.0)
    }

    /// Returns whether the scene changed and wants another frame.
    fn pointer(&mut self, _input: PointerInput) -> bool {
        false
    }

    /// Take the means to ask for a frame from outside the window's thread.
    ///
    /// Called once, before the first frame. A scene that only changes in
    /// answer to the calls above has no use for it. A scene whose content is
    /// written from another thread calls it when that content changes, since
    /// the window is otherwise asleep until its next input.
    fn woken_by(&mut self, _wake: Wake) {}

    /// Returns whether the scene changed and wants another frame.
    fn key(&mut self, _event: KeyEvent) -> bool {
        false
    }

    /// Update the live keyboard modifier state for subsequent pointer events.
    fn set_modifiers(&mut self, _modifiers: Modifiers) {}

    /// Update host/OS environment facts (dark mode, reduced motion, contrast, text scale).
    /// Returns whether styles or layout changed and a redraw is needed.
    fn set_env(&mut self, _env: HostEnv) -> bool {
        false
    }

    /// The cursor to show, given what the pointer is over. Asked after every
    /// input and every frame, since either can change it.
    fn cursor(&self) -> Cursor {
        Cursor::Default
    }

    /// Whether the scene has work that needs one more frame. Asked after
    /// each frame; a scene that always answers `true` runs the window flat
    /// out, which is what `ControlFlow::Wait` otherwise avoids.
    fn wants_another_frame(&self) -> bool {
        false
    }

    /// Optional per-frame performance telemetry for `--perf` output.
    #[allow(clippy::too_many_arguments)]
    fn perf_snapshot(
        &self,
        _frame_index: u64,
        _width: u32,
        _height: u32,
        _scale: f32,
        _raster_us: u64,
        _present_us: u64,
        _dirty_rects: usize,
        _scroll_blits: usize,
        _damage_px: u64,
        _tile_reallocs: usize,
        _paint_cache_hits: u64,
    ) -> Option<crate::driver::FramePerf> {
        None
    }

    /// Update the live DevTools inspect highlight while Inspect Mode is active.
    /// Returns whether a redraw is needed.
    fn inspect_hover(&mut self, _x: f32, _y: f32) -> bool {
        false
    }

    /// Update the live DevTools inspect highlight with optional Alt measurement mode.
    fn inspect_hover_measure(&mut self, x: f32, y: f32, _measure: bool) -> bool {
        self.inspect_hover(x, y)
    }

    /// Lock Inspect Mode onto the node at `(x, y)` and return a console report.
    fn inspect_click(&mut self, _x: f32, _y: f32) -> Option<String> {
        None
    }

    /// Clear any active DevTools inspect highlight. Returns whether a redraw is needed.
    fn clear_inspect(&mut self) -> bool {
        false
    }

    /// Toggle inspect mode and measurement guide visibility on this scene.
    fn set_inspect_mode(&mut self, _enabled: bool, _measure: bool) {}

    /// Whether inspect mode was enabled via host or DevTools API.
    fn is_inspect_enabled(&self) -> bool {
        false
    }

    /// Record frame presentation and damage telemetry for DevTools `frame-stats`.
    #[allow(clippy::too_many_arguments)]
    fn record_frame_telemetry(
        &self,
        _frame_index: u64,
        _width: u32,
        _height: u32,
        _scale: f32,
        _raster_us: u64,
        _present_us: u64,
        _dirty_rects: usize,
        _scroll_blits: usize,
        _cache_hits: u64,
    ) {
    }

    /// Open a DevTools UI component scene attached to this scene's host state.
    fn open_devtools(
        &mut self,
        _devtools_path: &Path,
        _dock_mode: DevToolsDockMode,
    ) -> Result<Option<Box<dyn Scene>>> {
        Ok(None)
    }

    /// Current DevTools dock mode (`right`, `bottom`, or `window`).
    fn devtools_dock_mode(&self) -> DevToolsDockMode {
        DevToolsDockMode::Right
    }

    /// Register a callback fired when DevTools mutates host inspect/dock state.
    fn set_devtools_host_relayout(&mut self, _cb: Box<dyn Fn() + Send + Sync>) {}

    /// Snapshot the accessibility tree for AccessKit.
    fn a11y_snapshot(&self, _window_title: &str) -> Option<A11ySnapshot> {
        None
    }

    /// Dispatch an AccessKit action request. Returns whether a redraw is needed.
    fn a11y_action(&mut self, _request: &accesskit::ActionRequest) -> bool {
        false
    }
}

#[derive(Debug)]
enum SurfaceEvent {
    Wake,
    DevToolsWake,
    HostRelayout,
    AccessKit(accesskit_winit::Event),
}

impl From<accesskit_winit::Event> for SurfaceEvent {
    fn from(event: accesskit_winit::Event) -> Self {
        Self::AccessKit(event)
    }
}

/// How the window is opened.
#[derive(Clone, Debug)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub inspect: bool,
    pub perf: bool,
    pub devtools: Option<PathBuf>,
    pub devtools_dock: DevToolsDockMode,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "ZenaFX".to_owned(),
            width: 800,
            height: 600,
            inspect: false,
            perf: false,
            devtools: None,
            devtools_dock: DevToolsDockMode::Right,
        }
    }
}

/// Split geometry for a docked DevTools panel (`right` or `bottom`).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DevToolsSplit {
    pub app_rect: Rect,
    pub divider_rect: Rect,
    pub devtools_rect: Rect,
}

/// Divide `(total_w, total_h)` into inspected app and docked DevTools panel
/// rects with a 1px divider between them.
pub fn split_devtools_viewport(
    total_w: u32,
    total_h: u32,
    mode: DevToolsDockMode,
) -> DevToolsSplit {
    let fw = total_w as f32;
    let fh = total_h as f32;
    match mode {
        DevToolsDockMode::Right => {
            let max_dev = total_w.saturating_sub(240);
            let dev_w = if max_dev == 0 {
                0
            } else {
                ((fw * 0.36).round() as u32).clamp(240.min(max_dev), 460.min(max_dev))
            };
            let app_w = total_w.saturating_sub(dev_w);
            let panel_x = (app_w + 1).min(total_w) as f32;
            let panel_w = total_w.saturating_sub(app_w + 1) as f32;
            DevToolsSplit {
                app_rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: app_w as f32,
                    height: fh,
                },
                divider_rect: Rect {
                    x: app_w as f32,
                    y: 0.0,
                    width: if panel_w > 0.0 { 1.0 } else { 0.0 },
                    height: fh,
                },
                devtools_rect: Rect {
                    x: panel_x,
                    y: 0.0,
                    width: panel_w,
                    height: fh,
                },
            }
        }
        DevToolsDockMode::Bottom => {
            let max_dev = total_h.saturating_sub(180);
            let dev_h = if max_dev == 0 {
                0
            } else {
                ((fh * 0.36).round() as u32).clamp(180.min(max_dev), 360.min(max_dev))
            };
            let app_h = total_h.saturating_sub(dev_h);
            let panel_y = (app_h + 1).min(total_h) as f32;
            let panel_h = total_h.saturating_sub(app_h + 1) as f32;
            DevToolsSplit {
                app_rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: fw,
                    height: app_h as f32,
                },
                divider_rect: Rect {
                    x: 0.0,
                    y: app_h as f32,
                    width: fw,
                    height: if panel_h > 0.0 { 1.0 } else { 0.0 },
                },
                devtools_rect: Rect {
                    x: 0.0,
                    y: panel_y,
                    width: fw,
                    height: panel_h,
                },
            }
        }
        DevToolsDockMode::Window => {
            let zero = Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            };
            DevToolsSplit {
                app_rect: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: fw,
                    height: fh,
                },
                divider_rect: zero,
                devtools_rect: zero,
            }
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DevToolsShortcut {
    ToggleDevTools,
    ToggleInspectPicker,
}

/// Classify a keyboard shortcut press for DevTools toggle or element picker.
pub fn classify_devtools_shortcut(key: &str, modifiers: Modifiers) -> Option<DevToolsShortcut> {
    let primary = modifiers.control || modifiers.meta;
    if key == "F12" && !modifiers.shift && !modifiers.alt && !primary {
        return Some(DevToolsShortcut::ToggleDevTools);
    }
    if primary && key.eq_ignore_ascii_case("i") && (modifiers.shift ^ modifiers.alt) {
        return Some(DevToolsShortcut::ToggleDevTools);
    }
    if primary && modifiers.shift && !modifiers.alt && key.eq_ignore_ascii_case("c") {
        return Some(DevToolsShortcut::ToggleInspectPicker);
    }
    None
}

/// Physical and logical geometry for a docked DevTools split.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct DockedLayout {
    pub app_log_w: u32,
    pub app_log_h: u32,
    pub app_px_w: u32,
    pub app_px_h: u32,
    pub dev_log_w: u32,
    pub dev_log_h: u32,
    pub div_px: Rect,
    pub dev_px_x: usize,
    pub dev_px_y: usize,
    pub dev_px_w: u32,
    pub dev_px_h: u32,
}

/// Compute logical and physical pane bounds for a docked DevTools panel inside
/// a `(total_px_w, total_px_h)` framebuffer at `scale`.
pub fn compute_docked_layout(
    total_px_w: u32,
    total_px_h: u32,
    scale: f32,
    mode: DevToolsDockMode,
) -> Option<DockedLayout> {
    let scale = normalized_scale(scale);
    let logical_w = ((total_px_w as f32) / scale).round().max(1.0) as u32;
    let logical_h = ((total_px_h as f32) / scale).round().max(1.0) as u32;
    let s = split_devtools_viewport(logical_w, logical_h, mode);
    if s.devtools_rect.width <= 0.0 || s.devtools_rect.height <= 0.0 {
        return None;
    }
    let app_log_w = (s.app_rect.width.round() as u32).max(1);
    let app_log_h = (s.app_rect.height.round() as u32).max(1);
    let dev_log_w = (s.devtools_rect.width.round() as u32).max(1);
    let dev_log_h = (s.devtools_rect.height.round() as u32).max(1);
    if s.devtools_rect.x > 0.0 {
        let apw = ((s.app_rect.width * scale).round() as u32).clamp(1, total_px_w);
        let div_w = (s.divider_rect.width * scale).round().max(1.0) as u32;
        let dev_x = (apw + div_w).min(total_px_w);
        let dev_w = total_px_w.saturating_sub(dev_x).max(1);
        Some(DockedLayout {
            app_log_w,
            app_log_h,
            app_px_w: apw,
            app_px_h: total_px_h,
            dev_log_w,
            dev_log_h,
            div_px: Rect {
                x: apw as f32,
                y: 0.0,
                width: div_w.min(total_px_w.saturating_sub(apw)) as f32,
                height: total_px_h as f32,
            },
            dev_px_x: dev_x as usize,
            dev_px_y: 0,
            dev_px_w: dev_w,
            dev_px_h: total_px_h,
        })
    } else {
        let aph = ((s.app_rect.height * scale).round() as u32).clamp(1, total_px_h);
        let div_h = (s.divider_rect.height * scale).round().max(1.0) as u32;
        let dev_y = (aph + div_h).min(total_px_h);
        let dev_h = total_px_h.saturating_sub(dev_y).max(1);
        Some(DockedLayout {
            app_log_w,
            app_log_h,
            app_px_w: total_px_w,
            app_px_h: aph,
            dev_log_w,
            dev_log_h,
            div_px: Rect {
                x: 0.0,
                y: aph as f32,
                width: total_px_w as f32,
                height: div_h.min(total_px_h.saturating_sub(aph)) as f32,
            },
            dev_px_x: 0,
            dev_px_y: dev_y as usize,
            dev_px_w: total_px_w,
            dev_px_h: dev_h,
        })
    }
}

/// Copy a `0RGB` framebuffer `src` (`src_w x src_h`) into `dst` (`dst_stride` wide)
/// at `(dst_x, dst_y)`, clipping safely to `dst` height/stride.
pub fn blit_0rgb_rect(
    dst: &mut [u32],
    dst_stride: usize,
    dst_x: usize,
    dst_y: usize,
    src_w: usize,
    src_h: usize,
    src: &[u32],
) {
    if dst_stride == 0 || src_w == 0 || src_h == 0 {
        return;
    }
    let dst_h = dst.len() / dst_stride;
    let copy_w = src_w.min(dst_stride.saturating_sub(dst_x));
    let copy_h = src_h.min(dst_h.saturating_sub(dst_y));
    if copy_w == 0 || copy_h == 0 {
        return;
    }
    for row in 0..copy_h {
        let src_start = row * src_w;
        let dst_start = (dst_y + row) * dst_stride + dst_x;
        if src_start + copy_w <= src.len() && dst_start + copy_w <= dst.len() {
            dst[dst_start..dst_start + copy_w]
                .copy_from_slice(&src[src_start..src_start + copy_w]);
        }
    }
}

fn fill_0rgb_rect(dst: &mut [u32], dst_stride: usize, rect: Rect, color_0rgb: u32) {
    if dst_stride == 0 || rect.width <= 0.0 || rect.height <= 0.0 {
        return;
    }
    let dst_h = dst.len() / dst_stride;
    let x0 = (rect.x.max(0.0) as usize).min(dst_stride);
    let y0 = (rect.y.max(0.0) as usize).min(dst_h);
    let x1 = ((rect.x + rect.width).ceil().max(0.0) as usize).min(dst_stride);
    let y1 = ((rect.y + rect.height).ceil().max(0.0) as usize).min(dst_h);
    for y in y0..y1 {
        let row = y * dst_stride;
        dst[row + x0..row + x1].fill(color_0rgb);
    }
}

pub fn resolve_devtools_path(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = configured
        && !p.as_os_str().is_empty()
    {
        return Some(p.to_path_buf());
    }
    if let Ok(env_path) = std::env::var("ZENAFX_DEVTOOLS_WASM")
        && !env_path.trim().is_empty()
    {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }
    let default_path = crate::loader::platform::repo_package_dir().join("out/devtools.wasm");
    default_path.is_file().then_some(default_path)
}

/// Open a window and run `scene` in it until it is closed.
///
/// This takes over the calling thread, and on macOS must be called from the
/// main one.
pub fn run(config: WindowConfig, mut scene: impl Scene + 'static) -> Result<()> {
    let event_loop = EventLoop::<SurfaceEvent>::with_user_event()
        .build()
        .context("failed to create the winit event loop")?;
    event_loop.set_control_flow(ControlFlow::Wait);

    // A wake is a user event, which is what brings a loop under
    // `ControlFlow::Wait` round when no input has arrived. The loop has gone
    // once the window closes, and a wake sent after that has nothing to do.
    let proxy = event_loop.create_proxy();
    let wake_proxy = proxy.clone();
    scene.woken_by(Arc::new(move || {
        let _ = wake_proxy.send_event(SurfaceEvent::Wake);
    }));

    let inspect_mode = config.inspect;
    let perf_mode = config.perf;
    let devtools_dock = config.devtools_dock;
    let initial_devtools = config.devtools.clone();
    if inspect_mode {
        eprintln!(
            "[zfx inspect] Inspect Mode active (hover to highlight, Alt to measure, click to select, Ctrl/Cmd+Shift+C or Ctrl/Cmd+Shift+I to toggle)"
        );
    }
    let relayout_proxy = proxy.clone();
    scene.set_devtools_host_relayout(Box::new(move || {
        let _ = relayout_proxy.send_event(SurfaceEvent::HostRelayout);
    }));
    let mut app = App {
        config,
        scene: Box::new(scene),
        proxy,
        window: None,
        started: Instant::now(),
        frames: 0,
        prefers_dark: false,
        inspect_mode,
        perf_mode,
        devtools_open: initial_devtools.is_some(),
        devtools_dock,
        devtools_scene: None,
        devtools_painter: None,
        devtools_window: None,
        devtools_focused: false,
    };
    if initial_devtools.is_some() {
        app.ensure_devtools_loaded();
    }
    event_loop.run_app(&mut app).context("the window loop failed")
}

/// The window and everything that had to wait for it to exist.
struct Live {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    painter: Painter,
    a11y_adapter: accesskit_winit::Adapter,
    a11y: AccessKitBridge,
    /// The last pointer position, so a button event can carry one.
    cursor: (f32, f32),
    /// The cursor the window was last told to show.
    shown: Cursor,
    /// The modifier keys held, which winit reports apart from the keys they
    /// are held with.
    modifiers: Modifiers,
    /// Coalesced wheel delta `(x, y, dx, dy)` accumulated between redraws so
    /// high-rate trackpad events do not stall the event loop one-by-one.
    pending_wheel: Option<(f32, f32, f32, f32)>,
}

struct App {
    config: WindowConfig,
    scene: Box<dyn Scene>,
    proxy: EventLoopProxy<SurfaceEvent>,
    window: Option<Live>,
    started: Instant,
    frames: u64,
    prefers_dark: bool,
    inspect_mode: bool,
    perf_mode: bool,
    devtools_open: bool,
    devtools_dock: DevToolsDockMode,
    devtools_scene: Option<Box<dyn Scene>>,
    devtools_painter: Option<Painter>,
    devtools_window: Option<Live>,
    devtools_focused: bool,
}

impl App {
    fn sync_env(&mut self, prefers_dark: bool) -> (bool, bool) {
        self.prefers_dark = prefers_dark;
        let env = HostEnv {
            prefers_dark,
            ..HostEnv::default()
        };
        let app_changed = self.scene.set_env(env);
        let dev_changed = self
            .devtools_scene
            .as_mut()
            .is_some_and(|dev| dev.set_env(env));
        (app_changed, dev_changed)
    }

    fn ensure_devtools_loaded(&mut self) -> bool {
        if self.devtools_scene.is_some() {
            return true;
        }
        let Some(path) = resolve_devtools_path(self.config.devtools.as_deref()) else {
            return false;
        };
        match self.scene.open_devtools(&path, self.devtools_dock) {
            Ok(Some(mut dev_scene)) => {
                let wake_proxy = self.proxy.clone();
                dev_scene.woken_by(Arc::new(move || {
                    let _ = wake_proxy.send_event(SurfaceEvent::DevToolsWake);
                }));
                let prefers_dark = self
                    .window
                    .as_ref()
                    .and_then(|l| l.window.theme())
                    .map(|t| t == Theme::Dark)
                    .unwrap_or(self.prefers_dark);
                let _ = dev_scene.set_env(HostEnv {
                    prefers_dark,
                    ..HostEnv::default()
                });
                self.devtools_scene = Some(dev_scene);
                self.devtools_painter = Some(Painter::new(360, 600));
                true
            }
            Ok(None) => false,
            Err(e) => {
                log::error!("failed to load devtools component {}: {e:?}", path.display());
                eprintln!("[zfx devtools] failed to load {}: {e}", path.display());
                false
            }
        }
    }

    fn sync_devtools_window(&mut self, event_loop: &ActiveEventLoop) {
        self.devtools_dock = self.scene.devtools_dock_mode();
        let wants_separate = self.devtools_open
            && self.devtools_scene.is_some()
            && self.devtools_dock == DevToolsDockMode::Window;
        if wants_separate && self.devtools_window.is_none() {
            let attrs = Window::default_attributes()
                .with_title("ZenaFX DevTools")
                .with_inner_size(winit::dpi::LogicalSize::new(920, 620))
                .with_visible(false);
            if let Ok(win) = event_loop.create_window(attrs) {
                let win = Arc::new(win);
                let a11y_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
                    event_loop,
                    &win,
                    self.proxy.clone(),
                );
                win.set_visible(true);
                let prefers_dark = win
                    .theme()
                    .map(|t| t == Theme::Dark)
                    .unwrap_or(self.prefers_dark);
                if let Some(dev_scene) = self.devtools_scene.as_mut() {
                    let _ = dev_scene.set_env(HostEnv {
                        prefers_dark,
                        ..HostEnv::default()
                    });
                }
                if let Ok(ctx) = softbuffer::Context::new(win.clone())
                    && let Ok(surface) = softbuffer::Surface::new(&ctx, win.clone())
                {
                    let sz = win.inner_size();
                    let scale = normalized_scale(win.scale_factor() as f32);
                    let mut dev_painter = Painter::new(sz.width as u16, sz.height as u16);
                    dev_painter.set_scale(scale);
                    win.request_redraw();
                    self.devtools_window = Some(Live {
                        window: win,
                        surface,
                        painter: dev_painter,
                        a11y_adapter,
                        a11y: AccessKitBridge::new(),
                        cursor: (0.0, 0.0),
                        shown: Cursor::Default,
                        modifiers: Modifiers::default(),
                        pending_wheel: None,
                    });
                }
            }
        } else if !wants_separate && self.devtools_window.is_some() {
            self.devtools_window = None;
        }
    }

    fn toggle_inspect_mode(&mut self, alt_held: bool, cursor: (f32, f32)) {
        self.inspect_mode = !self.inspect_mode;
        self.scene.set_inspect_mode(self.inspect_mode, alt_held);
        if self.inspect_mode {
            eprintln!(
                "[zfx inspect] Inspect Mode ON (hover to highlight, Alt to measure, click to select)"
            );
            let _ = self
                .scene
                .inspect_hover_measure(cursor.0, cursor.1, alt_held);
        } else {
            eprintln!("[zfx inspect] Inspect Mode OFF");
            let _ = self.scene.clear_inspect();
        }
    }

    fn toggle_devtools(&mut self, event_loop: &ActiveEventLoop) {
        if !self.devtools_open {
            if self.ensure_devtools_loaded() {
                self.devtools_open = true;
                self.sync_devtools_window(event_loop);
            } else {
                // Fallback when no devtools.wasm is present on disk yet.
                if let Some(live) = self.window.as_ref() {
                    let cursor = live.cursor;
                    let alt = live.modifiers.alt;
                    self.toggle_inspect_mode(alt, cursor);
                }
            }
        } else {
            self.devtools_open = false;
            self.devtools_focused = false;
            self.sync_devtools_window(event_loop);
        }
        if let Some(live) = self.window.as_ref() {
            live.window.request_redraw();
        }
    }

    fn docked_split(&self, total_w: u32, total_h: u32) -> Option<DevToolsSplit> {
        if self.devtools_open
            && self.devtools_scene.is_some()
            && self.devtools_dock != DevToolsDockMode::Window
        {
            Some(split_devtools_viewport(total_w, total_h, self.devtools_dock))
        } else {
            None
        }
    }

    fn handle_devtools_window_event(&mut self, event: WindowEvent) {
        enum DevWinAction {
            None,
            CloseDevTools,
            ToggleInspectPicker { alt: bool },
        }
        let mut action = DevWinAction::None;
        if let (Some(live), Some(dev_scene)) =
            (self.devtools_window.as_mut(), self.devtools_scene.as_mut())
        {
            live.a11y_adapter.process_event(&live.window, &event);
            match event {
                WindowEvent::CloseRequested => {
                    action = DevWinAction::CloseDevTools;
                }
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    let scale = normalized_scale(live.window.scale_factor() as f32);
                    live.painter.set_scale(scale);
                    live.window.request_redraw();
                }
                WindowEvent::CursorMoved { position, .. } => {
                    let scale = normalized_scale(live.window.scale_factor() as f32);
                    live.cursor = (position.x as f32 / scale, position.y as f32 / scale);
                    if dev_scene.pointer(PointerInput::Moved {
                        x: live.cursor.0,
                        y: live.cursor.1,
                    }) {
                        live.window.request_redraw();
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    if dev_scene.pointer(PointerInput::Left) {
                        live.window.request_redraw();
                    }
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    let scale = normalized_scale(live.window.scale_factor() as f32);
                    let (dx, dy) = match delta {
                        MouseScrollDelta::LineDelta(x, y) => (-x * WHEEL_NOTCH, -y * WHEEL_NOTCH),
                        MouseScrollDelta::PixelDelta(by) => {
                            (-by.x as f32 / scale, -by.y as f32 / scale)
                        }
                    };
                    if dev_scene.pointer(PointerInput::Wheel {
                        x: live.cursor.0,
                        y: live.cursor.1,
                        dx,
                        dy,
                    }) {
                        live.window.request_redraw();
                    }
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    if dev_scene.pointer(PointerInput::Button {
                        x: live.cursor.0,
                        y: live.cursor.1,
                        button: button_code(button),
                        down: state == ElementState::Pressed,
                    }) {
                        live.window.request_redraw();
                    }
                }
                WindowEvent::ModifiersChanged(modifiers) => {
                    let held = modifiers.state();
                    live.modifiers = Modifiers {
                        shift: held.shift_key(),
                        control: held.control_key(),
                        alt: held.alt_key(),
                        meta: held.super_key(),
                    };
                    dev_scene.set_modifiers(live.modifiers);
                }
                WindowEvent::ThemeChanged(theme) => {
                    let prefers_dark = theme == Theme::Dark;
                    if dev_scene.set_env(HostEnv {
                        prefers_dark,
                        ..HostEnv::default()
                    }) {
                        live.window.request_redraw();
                    }
                }
                WindowEvent::KeyboardInput { event, .. } => {
                    let down = event.state == ElementState::Pressed;
                    let key = key_name(&event.logical_key);
                    if down && !event.repeat {
                        match classify_devtools_shortcut(&key, live.modifiers) {
                            Some(DevToolsShortcut::ToggleDevTools) => {
                                action = DevWinAction::CloseDevTools;
                            }
                            Some(DevToolsShortcut::ToggleInspectPicker) => {
                                action = DevWinAction::ToggleInspectPicker {
                                    alt: live.modifiers.alt,
                                };
                            }
                            None => {}
                        }
                    }
                    if matches!(action, DevWinAction::None)
                        && dev_scene.key(KeyEvent {
                            down,
                            key,
                            code: code_name(event.physical_key),
                            modifiers: live.modifiers,
                            repeat: event.repeat,
                            text: typed(down, event.text.as_deref(), live.modifiers),
                        })
                    {
                        live.window.request_redraw();
                    }
                }
                WindowEvent::RedrawRequested => {
                    let size = live.window.inner_size();
                    let (Some(w), Some(h)) =
                        (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                    else {
                        return;
                    };
                    let scale = normalized_scale(live.window.scale_factor() as f32);
                    let logical_w = ((size.width as f32) / scale).round().max(1.0) as u32;
                    let logical_h = ((size.height as f32) / scale).round().max(1.0) as u32;
                    let frame = FrameEvent {
                        time_ms: self.started.elapsed().as_secs_f64() * 1000.0,
                        width: logical_w,
                        height: logical_h,
                        scale,
                    };
                    live.painter.resize(size.width as u16, size.height as u16);
                    live.painter.set_scale(scale);
                    let bg = dev_scene.background();
                    dev_scene.with_frame_text(frame, &mut |commands, text| {
                        live.painter.draw(commands, bg, text);
                    });
                    if live.surface.resize(w, h).is_ok()
                        && let Ok(mut buf) = live.surface.buffer_mut()
                    {
                        live.painter.blit_to(&mut buf);
                        let _ = buf.present();
                    }
                    if dev_scene.wants_another_frame() {
                        live.window.request_redraw();
                    }
                }
                _ => {}
            }
            if matches!(action, DevWinAction::None) {
                let cursor = dev_scene.cursor();
                if cursor != live.shown {
                    live.window.set_cursor(icon(cursor));
                    live.shown = cursor;
                }
            }
        }
        match action {
            DevWinAction::None => {}
            DevWinAction::CloseDevTools => {
                self.devtools_open = false;
                self.devtools_focused = false;
                self.devtools_window = None;
                if let Some(main_live) = self.window.as_ref() {
                    main_live.window.request_redraw();
                }
            }
            DevWinAction::ToggleInspectPicker { alt } => {
                let main_cursor = self.window.as_ref().map(|w| w.cursor).unwrap_or((0.0, 0.0));
                self.toggle_inspect_mode(alt, main_cursor);
                if let Some(main_live) = self.window.as_ref() {
                    main_live.window.request_redraw();
                }
                if let Some(dev_live) = self.devtools_window.as_ref() {
                    dev_live.window.request_redraw();
                }
            }
        }
    }
}

impl ApplicationHandler<SurfaceEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        // `accesskit_winit::Adapter` must be created while the window is hidden
        // so assistive technology hooks attach before the window is first shown.
        let attrs = Window::default_attributes()
            .with_title(self.config.title.clone())
            .with_inner_size(winit::dpi::LogicalSize::new(
                self.config.width,
                self.config.height,
            ))
            .with_visible(false);
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("could not open a window: {e}");
                event_loop.exit();
                return;
            }
        };
        let a11y_adapter = accesskit_winit::Adapter::with_event_loop_proxy(
            event_loop,
            &window,
            self.proxy.clone(),
        );
        window.set_visible(true);
        let context = match softbuffer::Context::new(window.clone()) {
            Ok(c) => c,
            Err(e) => {
                log::error!("could not create a softbuffer context: {e}");
                event_loop.exit();
                return;
            }
        };
        let surface = match softbuffer::Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(e) => {
                log::error!("could not create a softbuffer surface: {e}");
                event_loop.exit();
                return;
            }
        };
        let size = window.inner_size();
        let scale = normalized_scale(window.scale_factor() as f32);
        let mut painter = Painter::new(size.width as u16, size.height as u16);
        painter.set_scale(scale);
        let prefers_dark = window.theme() == Some(Theme::Dark);
        let _ = self.sync_env(prefers_dark);
        self.window = Some(Live {
            window: window.clone(),
            surface,
            painter,
            a11y_adapter,
            a11y: AccessKitBridge::new(),
            cursor: (0.0, 0.0),
            shown: Cursor::Default,
            modifiers: Modifiers::default(),
            pending_wheel: None,
        });
        self.started = Instant::now();
        self.sync_devtools_window(event_loop);
        window.request_redraw();
    }

    /// A [`Wake`], DevTools relayout, or AccessKit event routed through the event loop proxy.
    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: SurfaceEvent) {
        match event {
            SurfaceEvent::Wake => {
                if let Some(live) = self.window.as_ref() {
                    live.window.request_redraw();
                }
            }
            SurfaceEvent::DevToolsWake => {
                if let Some(dev_live) = self.devtools_window.as_ref() {
                    dev_live.window.request_redraw();
                } else if let Some(live) = self.window.as_ref() {
                    live.window.request_redraw();
                }
            }
            SurfaceEvent::HostRelayout => {
                self.inspect_mode = self.scene.is_inspect_enabled();
                self.sync_devtools_window(event_loop);
                if let Some(live) = self.window.as_ref() {
                    live.window.request_redraw();
                }
                if let Some(dev_live) = self.devtools_window.as_ref() {
                    dev_live.window.request_redraw();
                }
            }
            SurfaceEvent::AccessKit(ak_event) => {
                let Some(live) = self.window.as_mut() else {
                    return;
                };
                if ak_event.window_id != live.window.id() {
                    return;
                }
                match ak_event.window_event {
                    accesskit_winit::WindowEvent::InitialTreeRequested => {
                        live.a11y.activate();
                        let snapshot = self
                            .scene
                            .a11y_snapshot(&self.config.title)
                            .unwrap_or_else(|| A11ySnapshot::empty(&self.config.title));
                        let update = live.a11y.build_full_update(&snapshot);
                        live.a11y_adapter.update_if_active(|| update);
                    }
                    accesskit_winit::WindowEvent::ActionRequested(request) => {
                        if self.scene.a11y_action(&request) {
                            live.window.request_redraw();
                        }
                    }
                    accesskit_winit::WindowEvent::AccessibilityDeactivated => {
                        live.a11y.deactivate();
                    }
                }
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        id: WindowId,
        event: WindowEvent,
    ) {
        if self
            .devtools_window
            .as_ref()
            .is_some_and(|dw| dw.window.id() == id)
        {
            self.handle_devtools_window_event(event);
            return;
        }
        let scale = self
            .window
            .as_ref()
            .map(|l| normalized_scale(l.window.scale_factor() as f32))
            .unwrap_or(1.0);
        self.inspect_mode = self.scene.is_inspect_enabled();
        let split = self.window.as_ref().and_then(|l| {
            let sz = l.window.inner_size();
            let lw = ((sz.width as f32) / scale).round().max(1.0) as u32;
            let lh = ((sz.height as f32) / scale).round().max(1.0) as u32;
            self.docked_split(lw, lh)
        });
        let Some(live) = self.window.as_mut() else {
            return;
        };
        live.a11y_adapter.process_event(&live.window, &event);
        let point_in_devtools = |x: f32, y: f32| -> Option<(f32, f32)> {
            let s = split?;
            let r = s.devtools_rect;
            (x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height)
                .then_some((x - r.x, y - r.y))
        };
        match event {
            WindowEvent::CloseRequested => {
                event_loop.exit();
                return;
            }

            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                let scale = normalized_scale(live.window.scale_factor() as f32);
                live.painter.set_scale(scale);
                if let Some(dev_painter) = self.devtools_painter.as_mut() {
                    dev_painter.set_scale(scale);
                }
                live.window.request_redraw();
            }

            WindowEvent::CursorMoved { position, .. } => {
                if let Some((wx, wy, dx, dy)) = live.pending_wheel.take() {
                    let _ = self.scene.pointer(PointerInput::Wheel {
                        x: wx,
                        y: wy,
                        dx,
                        dy,
                    });
                }
                let scale = normalized_scale(live.window.scale_factor() as f32);
                live.cursor = (position.x as f32 / scale, position.y as f32 / scale);
                if let Some((dx, dy)) = point_in_devtools(live.cursor.0, live.cursor.1)
                    && let Some(dev_scene) = self.devtools_scene.as_mut()
                {
                    if dev_scene.pointer(PointerInput::Moved { x: dx, y: dy }) {
                        live.window.request_redraw();
                    }
                } else if self.inspect_mode {
                    if self.scene.inspect_hover_measure(
                        live.cursor.0,
                        live.cursor.1,
                        live.modifiers.alt,
                    ) {
                        live.window.request_redraw();
                    }
                } else {
                    let wants = self.scene.pointer(PointerInput::Moved {
                        x: live.cursor.0,
                        y: live.cursor.1,
                    });
                    if wants {
                        live.window.request_redraw();
                    }
                }
            }

            WindowEvent::CursorLeft { .. } => {
                if let Some((wx, wy, dx, dy)) = live.pending_wheel.take() {
                    let _ = self.scene.pointer(PointerInput::Wheel {
                        x: wx,
                        y: wy,
                        dx,
                        dy,
                    });
                }
                if let Some(dev_scene) = self.devtools_scene.as_mut() {
                    let _ = dev_scene.pointer(PointerInput::Left);
                }
                if self.inspect_mode {
                    if self
                        .scene
                        .inspect_hover_measure(-1.0, -1.0, live.modifiers.alt)
                    {
                        live.window.request_redraw();
                    }
                } else if self.scene.pointer(PointerInput::Left) {
                    live.window.request_redraw();
                }
            }

            WindowEvent::MouseWheel { delta, .. } => {
                // winit says which way the wheel or the fingers moved, and
                // the content follows them: fingers moving up bring the
                // content up, which is scrolling further down. A wheel
                // reports notches, and a touchpad the distance itself.
                let scale = normalized_scale(live.window.scale_factor() as f32);
                let (dx, dy) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (-x * WHEEL_NOTCH, -y * WHEEL_NOTCH),
                    MouseScrollDelta::PixelDelta(by) => {
                        (-by.x as f32 / scale, -by.y as f32 / scale)
                    }
                };
                if let Some((lx, ly)) = point_in_devtools(live.cursor.0, live.cursor.1)
                    && let Some(dev_scene) = self.devtools_scene.as_mut()
                {
                    if dev_scene.pointer(PointerInput::Wheel {
                        x: lx,
                        y: ly,
                        dx,
                        dy,
                    }) {
                        live.window.request_redraw();
                    }
                } else {
                    // Coalesce consecutive MouseWheel deltas at the current pointer
                    // position and flush once before RedrawRequested so 120Hz
                    // trackpad bursts never build an event-loop backlog.
                    match &mut live.pending_wheel {
                        Some((wx, wy, acc_dx, acc_dy)) => {
                            *wx = live.cursor.0;
                            *wy = live.cursor.1;
                            *acc_dx += dx;
                            *acc_dy += dy;
                        }
                        None => {
                            live.pending_wheel = Some((live.cursor.0, live.cursor.1, dx, dy));
                        }
                    }
                    live.window.request_redraw();
                }
            }

            WindowEvent::MouseInput { state, button, .. } => {
                if let Some((wx, wy, dx, dy)) = live.pending_wheel.take() {
                    let _ = self.scene.pointer(PointerInput::Wheel {
                        x: wx,
                        y: wy,
                        dx,
                        dy,
                    });
                }
                if let Some((dx, dy)) = point_in_devtools(live.cursor.0, live.cursor.1)
                    && let Some(dev_scene) = self.devtools_scene.as_mut()
                {
                    if state == ElementState::Pressed {
                        self.devtools_focused = true;
                    }
                    if dev_scene.pointer(PointerInput::Button {
                        x: dx,
                        y: dy,
                        button: button_code(button),
                        down: state == ElementState::Pressed,
                    }) {
                        live.window.request_redraw();
                    }
                } else {
                    if state == ElementState::Pressed {
                        self.devtools_focused = false;
                    }
                    if self.inspect_mode {
                        if state == ElementState::Pressed && button == MouseButton::Left {
                            if let Some(report) =
                                self.scene.inspect_click(live.cursor.0, live.cursor.1)
                            {
                                eprint!("{report}");
                            }
                            live.window.request_redraw();
                        }
                    } else {
                        let wants = self.scene.pointer(PointerInput::Button {
                            x: live.cursor.0,
                            y: live.cursor.1,
                            button: button_code(button),
                            down: state == ElementState::Pressed,
                        });
                        if wants {
                            live.window.request_redraw();
                        }
                    }
                }
            }

            WindowEvent::ModifiersChanged(modifiers) => {
                let held = modifiers.state();
                let alt_changed = live.modifiers.alt != held.alt_key();
                live.modifiers = Modifiers {
                    shift: held.shift_key(),
                    control: held.control_key(),
                    alt: held.alt_key(),
                    meta: held.super_key(),
                };
                self.scene.set_modifiers(live.modifiers);
                if let Some(dev_scene) = self.devtools_scene.as_mut() {
                    dev_scene.set_modifiers(live.modifiers);
                }
                if self.inspect_mode && alt_changed {
                    let _ = self.scene.inspect_hover_measure(
                        live.cursor.0,
                        live.cursor.1,
                        live.modifiers.alt,
                    );
                    live.window.request_redraw();
                }
            }

            WindowEvent::ThemeChanged(theme) => {
                let prefers_dark = theme == Theme::Dark;
                let (app_changed, dev_changed) = self.sync_env(prefers_dark);
                if app_changed || (dev_changed && self.devtools_dock != DevToolsDockMode::Window) {
                    if let Some(main_live) = self.window.as_ref() {
                        main_live.window.request_redraw();
                    }
                }
                if dev_changed
                    && self.devtools_dock == DevToolsDockMode::Window
                    && let Some(dev_live) = self.devtools_window.as_ref()
                {
                    dev_live.window.request_redraw();
                }
            }

            WindowEvent::Focused(false) => {
                if self.scene.pointer(PointerInput::Cancel) {
                    live.window.request_redraw();
                }
            }

            WindowEvent::KeyboardInput { event, .. } => {
                let down = event.state == ElementState::Pressed;
                let key = key_name(&event.logical_key);
                if down && !event.repeat {
                    match classify_devtools_shortcut(&key, live.modifiers) {
                        Some(DevToolsShortcut::ToggleDevTools) => {
                            self.toggle_devtools(event_loop);
                            return;
                        }
                        Some(DevToolsShortcut::ToggleInspectPicker) => {
                            let cursor = live.cursor;
                            let alt = live.modifiers.alt;
                            self.toggle_inspect_mode(alt, cursor);
                            if let Some(main_live) = self.window.as_ref() {
                                main_live.window.request_redraw();
                            }
                            if let Some(dev_live) = self.devtools_window.as_ref() {
                                dev_live.window.request_redraw();
                            }
                            return;
                        }
                        None => {}
                    }
                }
                let key_event = KeyEvent {
                    down,
                    key,
                    code: code_name(event.physical_key),
                    modifiers: live.modifiers,
                    repeat: event.repeat,
                    text: typed(down, event.text.as_deref(), live.modifiers),
                };
                let wants = if self.devtools_focused && self.devtools_open
                    && let Some(dev_scene) = self.devtools_scene.as_mut()
                {
                    dev_scene.key(key_event)
                } else {
                    self.scene.key(key_event)
                };
                if wants {
                    live.window.request_redraw();
                }
            }

            WindowEvent::RedrawRequested => {
                if let Some((wx, wy, dx, dy)) = live.pending_wheel.take() {
                    let _ = self.scene.pointer(PointerInput::Wheel {
                        x: wx,
                        y: wy,
                        dx,
                        dy,
                    });
                }
                let size = live.window.inner_size();
                let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else {
                    return;
                };

                let scale = normalized_scale(live.window.scale_factor() as f32);
                let logical_w = ((size.width as f32) / scale).round().max(1.0) as u32;
                let logical_h = ((size.height as f32) / scale).round().max(1.0) as u32;

                let docked = if self.devtools_open
                    && self.devtools_scene.is_some()
                    && self.devtools_dock != DevToolsDockMode::Window
                {
                    compute_docked_layout(size.width, size.height, scale, self.devtools_dock)
                } else {
                    None
                };
                let (app_log_w, app_log_h, app_px_w, app_px_h) = match docked.as_ref() {
                    Some(dp) => (dp.app_log_w, dp.app_log_h, dp.app_px_w, dp.app_px_h),
                    None => (logical_w, logical_h, size.width, size.height),
                };

                let frame = FrameEvent {
                    time_ms: self.started.elapsed().as_secs_f64() * 1000.0,
                    width: app_log_w,
                    height: app_log_h,
                    scale,
                };
                live.painter.resize(app_px_w as u16, app_px_h as u16);
                live.painter.set_scale(scale);
                let background = self.scene.background();
                let mut raster_us = 0;
                let mut command_count = 0;
                self.scene.with_frame_blits_text(
                    frame,
                    &mut |commands, scroll_blits, cmd_scrollers, text| {
                        command_count = commands.len();
                        raster_us = live.painter.draw_with_scrollers_timed(
                            commands,
                            background,
                            text,
                            &[],
                            scroll_blits,
                            cmd_scrollers,
                        );
                    },
                );
                if live.a11y.is_active()
                    && let Some(snapshot) = self.scene.a11y_snapshot(&self.config.title)
                    && let Some(update) = live.a11y.build_incremental_update(&snapshot)
                {
                    live.a11y_adapter.update_if_active(|| update);
                }

                if let (Some(dp), Some(dev_scene), Some(dev_painter)) = (
                    docked.as_ref(),
                    self.devtools_scene.as_mut(),
                    self.devtools_painter.as_mut(),
                ) {
                    dev_painter.resize(dp.dev_px_w as u16, dp.dev_px_h as u16);
                    dev_painter.set_scale(scale);
                    let dev_frame = FrameEvent {
                        time_ms: frame.time_ms,
                        width: dp.dev_log_w,
                        height: dp.dev_log_h,
                        scale,
                    };
                    let dbg = dev_scene.background();
                    dev_scene.with_frame_text(dev_frame, &mut |cmds, text| {
                        dev_painter.draw(cmds, dbg, text);
                    });
                }

                let present_start = Instant::now();
                if let Err(e) = live.surface.resize(w, h) {
                    log::error!("could not resize the surface: {e}");
                    return;
                }
                match live.surface.buffer_mut() {
                    Ok(mut buffer) => {
                        if let Some(dp) = docked.as_ref() {
                            let app_stride = app_px_w as usize;
                            let mut app_buf = vec![0u32; app_stride * (app_px_h as usize)];
                            live.painter.blit_to(&mut app_buf);
                            blit_0rgb_rect(
                                &mut buffer,
                                size.width as usize,
                                0,
                                0,
                                app_stride,
                                app_px_h as usize,
                                &app_buf,
                            );
                            fill_0rgb_rect(&mut buffer, size.width as usize, dp.div_px, 0x002d_333b);
                            if let Some(dev_painter) = self.devtools_painter.as_ref() {
                                let (dw, dh) = dev_painter.size();
                                let mut dev_buf = vec![0u32; (dw as usize) * (dh as usize)];
                                dev_painter.blit_to(&mut dev_buf);
                                blit_0rgb_rect(
                                    &mut buffer,
                                    size.width as usize,
                                    dp.dev_px_x,
                                    dp.dev_px_y,
                                    dw as usize,
                                    dh as usize,
                                    &dev_buf,
                                );
                            }
                        } else {
                            live.painter.blit_to(&mut buffer);
                        }
                        if let Err(e) = buffer.present() {
                            log::error!("could not present a frame: {e}");
                        } else {
                            let present_us = present_start.elapsed().as_micros() as u64;
                            self.frames += 1;
                            self.scene.record_frame_telemetry(
                                self.frames,
                                app_log_w,
                                app_log_h,
                                scale,
                                raster_us,
                                present_us,
                                live.painter.last_dirty_rects(),
                                live.painter.last_scroll_blits(),
                                live.painter.cache_hits(),
                            );
                            if self.perf_mode
                                && let Some(perf) = self.scene.perf_snapshot(
                                    self.frames,
                                    app_log_w,
                                    app_log_h,
                                    scale,
                                    raster_us,
                                    present_us,
                                    live.painter.last_dirty_rects(),
                                    live.painter.last_scroll_blits(),
                                    live.painter.last_damage_px(),
                                    live.painter.last_tile_reallocs(),
                                    live.painter.cache_hits(),
                                )
                            {
                                eprintln!("{}", crate::driver::format_perf_line(&perf));
                            }
                            if self.scene.wants_another_frame()
                                || (docked.is_some()
                                    && self
                                        .devtools_scene
                                        .as_ref()
                                        .is_some_and(|d| d.wants_another_frame()))
                            {
                                live.window.request_redraw();
                            }
                            let level = if self.frames == 1 {
                                log::Level::Info
                            } else {
                                log::Level::Trace
                            };
                            log::log!(
                                level,
                                "presented frame {} at {}x{}, {} commands",
                                self.frames,
                                size.width,
                                size.height,
                                command_count
                            );
                        }
                    }
                    Err(e) => log::error!("could not acquire a frame buffer: {e}"),
                }
            }

            _ => {}
        }

        let live = self.window.as_mut().unwrap();
        let cursor = if let Some((_dx, _dy)) = point_in_devtools(live.cursor.0, live.cursor.1)
            && let Some(dev_scene) = self.devtools_scene.as_ref()
        {
            dev_scene.cursor()
        } else if self.inspect_mode {
            Cursor::Crosshair
        } else {
            self.scene.cursor()
        };
        if cursor != live.shown {
            live.window.set_cursor(icon(cursor));
            live.shown = cursor;
        }
    }
}

fn normalized_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 {
        scale.max(0.25)
    } else {
        1.0
    }
}

/// What a key means, as the W3C's keyboard events name it: the character it
/// types, or the name of a key that types none.
///
/// winit names its keys after the same specification, so a named key's name
/// is the one wanted, with two exceptions: the space bar's value is the space
/// it types, and the key winit calls Super is `Meta`.
pub fn key_name(key: &Key) -> String {
    match key {
        Key::Character(typed) => typed.to_string(),
        Key::Named(NamedKey::Space) => " ".to_owned(),
        Key::Named(NamedKey::Super) => "Meta".to_owned(),
        Key::Named(named) => format!("{named:?}"),
        Key::Dead(_) => "Dead".to_owned(),
        Key::Unidentified(_) => "Unidentified".to_owned(),
    }
}

/// The text a key press types, from the text the platform says it produced.
///
/// The platform reports text for keys that type none: a carriage return for
/// `Enter`, a tab, a backspace character, and a control character for a
/// letter pressed with `Control`. None of those is typing. A letter pressed
/// with `Control` or `Meta` is a shortcut whatever the platform makes of it.
pub fn typed(down: bool, produced: Option<&str>, held: Modifiers) -> Option<String> {
    let produced = produced?;
    let types = down
        && !held.control
        && !held.meta
        && !produced.is_empty()
        && !produced.chars().any(char::is_control);
    types.then(|| produced.to_owned())
}

/// Which key it is on the keyboard, as the W3C's keyboard events name it:
/// `KeyA`, `Space`, `Enter`. winit's names are the specification's, but for
/// the two it calls Super.
pub fn code_name(key: PhysicalKey) -> String {
    match key {
        PhysicalKey::Code(KeyCode::SuperLeft) => "MetaLeft".to_owned(),
        PhysicalKey::Code(KeyCode::SuperRight) => "MetaRight".to_owned(),
        PhysicalKey::Code(code) => format!("{code:?}"),
        PhysicalKey::Unidentified(_) => "Unidentified".to_owned(),
    }
}

/// The platform cursor for a cursor. winit names its cursors after CSS's
/// keywords, as the interface does, so each is the one of the same name.
/// The platform draws it.
pub fn icon(cursor: Cursor) -> CursorIcon {
    match cursor {
        Cursor::Default => CursorIcon::Default,
        Cursor::ContextMenu => CursorIcon::ContextMenu,
        Cursor::Help => CursorIcon::Help,
        Cursor::Pointer => CursorIcon::Pointer,
        Cursor::Progress => CursorIcon::Progress,
        Cursor::Wait => CursorIcon::Wait,
        Cursor::Cell => CursorIcon::Cell,
        Cursor::Crosshair => CursorIcon::Crosshair,
        Cursor::Text => CursorIcon::Text,
        Cursor::VerticalText => CursorIcon::VerticalText,
        Cursor::Alias => CursorIcon::Alias,
        Cursor::Copy => CursorIcon::Copy,
        Cursor::Move => CursorIcon::Move,
        Cursor::NoDrop => CursorIcon::NoDrop,
        Cursor::NotAllowed => CursorIcon::NotAllowed,
        Cursor::Grab => CursorIcon::Grab,
        Cursor::Grabbing => CursorIcon::Grabbing,
        Cursor::EResize => CursorIcon::EResize,
        Cursor::NResize => CursorIcon::NResize,
        Cursor::NeResize => CursorIcon::NeResize,
        Cursor::NwResize => CursorIcon::NwResize,
        Cursor::SResize => CursorIcon::SResize,
        Cursor::SeResize => CursorIcon::SeResize,
        Cursor::SwResize => CursorIcon::SwResize,
        Cursor::WResize => CursorIcon::WResize,
        Cursor::EwResize => CursorIcon::EwResize,
        Cursor::NsResize => CursorIcon::NsResize,
        Cursor::NeswResize => CursorIcon::NeswResize,
        Cursor::NwseResize => CursorIcon::NwseResize,
        Cursor::ColResize => CursorIcon::ColResize,
        Cursor::RowResize => CursorIcon::RowResize,
        Cursor::AllScroll => CursorIcon::AllScroll,
        Cursor::ZoomIn => CursorIcon::ZoomIn,
        Cursor::ZoomOut => CursorIcon::ZoomOut,
    }
}

fn button_code(button: MouseButton) -> u8 {
    match button {
        MouseButton::Left => 0,
        MouseButton::Middle => 1,
        MouseButton::Right => 2,
        MouseButton::Back => 3,
        MouseButton::Forward => 4,
        MouseButton::Other(n) => n.min(u8::MAX as u16) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each cursor is the platform's cursor of the same name. The two sets
    /// of names are both CSS's, so the names agree once they are written
    /// the same way.
    #[test]
    fn each_cursor_is_the_platform_cursor_of_its_name() {
        for cursor in Cursor::ALL {
            assert_eq!(format!("{cursor:?}"), format!("{:?}", icon(cursor)));
        }
    }

    /// A handler compares `key` with the names the W3C gives, so the names
    /// the window hands on are those: the character for a key that types
    /// one, the space bar included, and the specification's name otherwise.
    #[test]
    fn keys_are_named_as_the_w3c_names_them() {
        assert_eq!(key_name(&Key::Character("a".into())), "a");
        assert_eq!(key_name(&Key::Character("É".into())), "É");
        assert_eq!(key_name(&Key::Named(NamedKey::Space)), " ");
        assert_eq!(key_name(&Key::Named(NamedKey::Enter)), "Enter");
        assert_eq!(key_name(&Key::Named(NamedKey::Tab)), "Tab");
        assert_eq!(key_name(&Key::Named(NamedKey::ArrowDown)), "ArrowDown");
        assert_eq!(key_name(&Key::Named(NamedKey::Super)), "Meta");

        assert_eq!(code_name(PhysicalKey::Code(KeyCode::KeyA)), "KeyA");
        assert_eq!(code_name(PhysicalKey::Code(KeyCode::Space)), "Space");
        assert_eq!(code_name(PhysicalKey::Code(KeyCode::SuperLeft)), "MetaLeft");
    }

    /// A key types what the platform says it produced, unless that is a
    /// control character, the key is coming up, or it is a shortcut.
    #[test]
    fn a_key_types_text_only_when_it_is_typing() {
        let none = Modifiers::default();
        let with = |control, meta, shift| Modifiers {
            control,
            meta,
            shift,
            ..Modifiers::default()
        };

        assert_eq!(typed(true, Some("a"), none), Some("a".to_owned()));
        assert_eq!(
            typed(true, Some("É"), with(false, false, true)),
            Some("É".to_owned())
        );
        assert_eq!(typed(true, Some(" "), none), Some(" ".to_owned()));

        assert_eq!(typed(false, Some("a"), none), None, "coming up");
        assert_eq!(typed(true, None, none), None, "an arrow");
        assert_eq!(typed(true, Some("\r"), none), None, "Enter");
        assert_eq!(typed(true, Some("\t"), none), None, "Tab");
        assert_eq!(typed(true, Some("\u{8}"), none), None, "Backspace");
        assert_eq!(typed(true, Some("\u{7f}"), none), None, "Delete");
        assert_eq!(typed(true, Some("a"), with(true, false, false)), None);
        assert_eq!(typed(true, Some("a"), with(false, true, false)), None);
    }

    #[test]
    fn split_devtools_viewport_covers_right_bottom_and_window() {
        let r = split_devtools_viewport(1200, 800, DevToolsDockMode::Right);
        assert_eq!(r.app_rect.x, 0.0);
        assert!(r.app_rect.width >= 740.0 && r.devtools_rect.width >= 400.0);
        assert_eq!(
            r.app_rect.width + r.divider_rect.width + r.devtools_rect.width,
            1200.0
        );

        let b = split_devtools_viewport(1000, 700, DevToolsDockMode::Bottom);
        assert_eq!(b.app_rect.y, 0.0);
        assert!(b.app_rect.height >= 440.0 && b.devtools_rect.height >= 240.0);
        assert_eq!(
            b.app_rect.height + b.divider_rect.height + b.devtools_rect.height,
            700.0
        );

        let w = split_devtools_viewport(1000, 700, DevToolsDockMode::Window);
        assert_eq!(w.app_rect.width, 1000.0);
        assert_eq!(w.devtools_rect.width, 0.0);
    }

    #[test]
    fn classify_devtools_shortcut_maps_toggle_and_picker() {
        let with = |shift, control, alt, meta| Modifiers {
            shift,
            control,
            alt,
            meta,
        };
        assert_eq!(
            classify_devtools_shortcut("F12", Modifiers::default()),
            Some(DevToolsShortcut::ToggleDevTools)
        );
        assert_eq!(
            classify_devtools_shortcut("i", with(true, true, false, false)),
            Some(DevToolsShortcut::ToggleDevTools)
        );
        assert_eq!(
            classify_devtools_shortcut("I", with(true, false, false, true)),
            Some(DevToolsShortcut::ToggleDevTools)
        );
        assert_eq!(
            classify_devtools_shortcut("i", with(false, false, true, true)),
            Some(DevToolsShortcut::ToggleDevTools)
        );
        assert_eq!(
            classify_devtools_shortcut("I", with(false, true, true, false)),
            Some(DevToolsShortcut::ToggleDevTools)
        );
        assert_eq!(
            classify_devtools_shortcut("c", with(true, true, false, false)),
            Some(DevToolsShortcut::ToggleInspectPicker)
        );
        assert_eq!(
            classify_devtools_shortcut("C", with(true, false, false, true)),
            Some(DevToolsShortcut::ToggleInspectPicker)
        );
        assert_eq!(
            classify_devtools_shortcut("i", with(false, true, false, false)),
            None
        );
        assert_eq!(
            classify_devtools_shortcut("c", with(false, true, false, false)),
            None
        );
        assert_eq!(
            classify_devtools_shortcut("F12", with(true, false, false, false)),
            None
        );
    }

    #[test]
    fn compute_docked_layout_handles_hidpi_right_bottom_and_window() {
        let right_2x =
            compute_docked_layout(2400, 1600, 2.0, DevToolsDockMode::Right).expect("right 2x");
        assert_eq!((right_2x.app_log_w + 1 + right_2x.dev_log_w), 1200);
        assert_eq!(
            right_2x.app_px_w + right_2x.div_px.width as u32 + right_2x.dev_px_w,
            2400
        );
        assert_eq!(right_2x.dev_px_h, 1600);

        let bottom_2x =
            compute_docked_layout(2000, 1400, 2.0, DevToolsDockMode::Bottom).expect("bottom 2x");
        assert_eq!((bottom_2x.app_log_h + 1 + bottom_2x.dev_log_h), 700);
        assert_eq!(
            bottom_2x.app_px_h + bottom_2x.div_px.height as u32 + bottom_2x.dev_px_h,
            1400
        );
        assert_eq!(bottom_2x.dev_px_w, 2000);

        assert!(compute_docked_layout(2000, 1400, 2.0, DevToolsDockMode::Window).is_none());
    }

    #[test]
    fn blit_0rgb_rect_copies_subregion_safely() {
        let mut dst = vec![0u32; 10 * 6];
        let src = vec![0x0011_2233u32; 4 * 3];
        blit_0rgb_rect(&mut dst, 10, 5, 2, 4, 3, &src);
        assert_eq!(dst[2 * 10 + 5], 0x0011_2233);
        assert_eq!(dst[4 * 10 + 8], 0x0011_2233);
        assert_eq!(dst[0], 0);
    }
}
