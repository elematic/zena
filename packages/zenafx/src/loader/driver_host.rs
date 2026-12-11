//! In-process `zenafx:host/driver@0.1.0` host bindings and `zfx --test` runner.
//!
//! Allows Zena `*_test.zena` suites compiled as components to mount `View`s
//! directly onto `zenafx:host/scene.root()`, drive pointer/keyboard/wheel
//! events asynchronously while their own mounted listener streams execute on
//! the same `wasmtime::Store`, inspect layout/styles, and assert scene or PNG
//! screenshot snapshots.

use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Result, anyhow};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use wasmtime::component::{ComponentType, Lift, Linker, Lower};
use wasmtime::{Engine, Store, StoreContextMut};

use super::devtools::{DevToolsDockMode, InspectSubscribers, SceneDevToolsController, ViewportTelemetry};
use super::http::{ScopedHttpHooks, add_http_to_linker};
use super::link::{
    Capabilities, UiHostState, add_capabilities_to_linker, add_devtools_to_linker,
    add_host_to_linker, build_component_state,
};
use super::listeners::Listeners;
use super::platform::PlatformRuntime;
use super::style::Watchers;
use super::{APP, Input, SharedHost, spawn_input_dispatcher};
use crate::driver::{
    DEFAULT_SETTLE_TIMEOUT, DriverSession, FramePerf, InspectNode, InspectTree,
    compare_painter_to_golden, format_scene_snapshot, painter_to_png,
};
use wasmtime_wasi::{WasiCtxView, WasiView};
use zena_runtime::component::ComponentState;
use crate::ui::clipboard::{Clipboard, Memory};
use crate::ui::events::{Delivery, KeyDelivery, KeyEvent, Modifiers, PointerInput};
use crate::ui::paint::Painter;
use crate::ui::text::TextEngine;
use crate::ui::types::Size;
use zenafx_render::core::RenderCore;

#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DriverNodeRect {
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Copy, Clone, Debug, Default, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DriverFrameMetrics {
    #[component(name = "total-nodes")]
    pub total_nodes: u32,
    #[component(name = "visible-nodes")]
    pub visible_nodes: u32,
    pub quads: u32,
    #[component(name = "glyph-runs")]
    pub glyph_runs: u32,
    pub solves: u32,
    #[component(name = "guest-entries")]
    pub guest_entries: u32,
    pub writes: u32,
    #[component(name = "events-delivered")]
    pub events_delivered: u32,
    #[component(name = "solve-us")]
    pub solve_us: u64,
    #[component(name = "display-list-us")]
    pub display_list_us: u64,
    #[component(name = "raster-us")]
    pub raster_us: u64,
}

#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
pub struct DriverDiffResult {
    pub matched: bool,
    #[component(name = "diff-pixels")]
    pub diff_pixels: u32,
    #[component(name = "total-pixels")]
    pub total_pixels: u32,
    #[component(name = "diff-ratio")]
    pub diff_ratio: f32,
    pub message: String,
}

struct TestDriverInner {
    platform: Arc<Mutex<PlatformRuntime>>,
    core: Arc<Mutex<RenderCore>>,
    text: Arc<Mutex<TextEngine>>,
    painter: Painter,
    width: u32,
    height: u32,
    scale: f32,
    deliveries: Option<UnboundedSender<Input>>,
    undelivered: Arc<AtomicU32>,
    listeners: Listeners,
    watchers: Watchers,
    writes: Arc<AtomicU32>,
    entries: Arc<AtomicU32>,
    clipboard: Box<dyn Clipboard>,
    last_metrics: DriverFrameMetrics,
    exit_code: Arc<AtomicI32>,
    devtools: Arc<SceneDevToolsController>,
    frame_index: u64,
}

impl TestDriverInner {
    fn hand_over(&self, deliveries: Vec<Delivery>) {
        if !deliveries.is_empty() {
            self.send(Input::Pointer(deliveries));
        }
    }

    fn send(&self, input: Input) {
        self.undelivered.fetch_add(1, Ordering::Relaxed);
        let sent = self
            .deliveries
            .as_ref()
            .is_some_and(|tx| tx.send(input).is_ok());
        if !sent {
            self.undelivered.fetch_sub(1, Ordering::Relaxed);
        }
    }

    fn frame(&mut self, width: u32, height: u32, scale: f32) -> DriverFrameMetrics {
        self.width = width.max(1);
        self.height = height.max(1);
        if scale.is_finite() && scale > 0.0 {
            self.scale = scale.max(0.25);
        }
        let pw = ((self.width as f32) * self.scale)
            .round()
            .clamp(1.0, u16::MAX as f32) as u16;
        let ph = ((self.height as f32) * self.scale)
            .round()
            .clamp(1.0, u16::MAX as f32) as u16;
        self.painter.resize(pw, ph);
        self.painter.set_scale(self.scale);
        let size = Size {
            width: self.width as f32,
            height: self.height as f32,
        };
        let (raster_us, owed, updates, dismissals) = {
            let (commands, scroll_blits, cmd_scrollers, owed, updates, dismissals) = {
                let mut rt = self.platform.lock().unwrap();
                let (commands, scroll_blits, cmd_scrollers, owed) =
                    rt.draw_with_owed(size).unwrap_or_else(|e| {
                        log::error!("platform draw failed in test driver: {e:?}");
                        (Vec::new(), Vec::new(), Vec::new(), Vec::new())
                    });
                let updates = rt.take_watcher_updates().unwrap_or_default();
                let dismissals = rt.take_overlay_dismissals().unwrap_or_default();
                (commands, scroll_blits, cmd_scrollers, owed, updates, dismissals)
            };
            let text_guard = self.text.lock().unwrap();
            let raster_us = self.painter.draw_with_scrollers_timed(
                &commands,
                crate::ui::types::Color::rgb(1.0, 1.0, 1.0),
                &text_guard,
                &[],
                &scroll_blits,
                &cmd_scrollers,
            );
            (raster_us, owed, updates, dismissals)
        };
        self.watchers.flush(updates);
        self.watchers.flush_overlays(dismissals);
        self.hand_over(owed);
        let (solves, stats) = {
            let core = self.core.lock().unwrap();
            (core.solves, core.last_draw_stats())
        };
        let m = DriverFrameMetrics {
            total_nodes: stats.total_nodes,
            visible_nodes: stats.visible_nodes,
            quads: stats.quads,
            glyph_runs: stats.glyph_runs,
            solves,
            guest_entries: self.entries.load(Ordering::Relaxed),
            writes: self.writes.load(Ordering::Relaxed),
            events_delivered: self.listeners.offered(),
            solve_us: stats.solve_us,
            display_list_us: stats.display_list_us,
            raster_us,
        };
        self.last_metrics = m;
        self.frame_index += 1;
        let style_us = self.platform.lock().unwrap().take_style_us();
        self.devtools.update_telemetry(ViewportTelemetry {
            width: self.width,
            height: self.height,
            scale: self.scale,
            frame_index: self.frame_index,
            guest_us: 0,
            style_us,
            raster_us,
            present_us: 0,
            dirty_rects: self.painter.last_dirty_rects() as u32,
            scroll_blits: self.painter.last_scroll_blits() as u32,
            paint_cache_hits: self.painter.cache_hits(),
        });
        m
    }

    fn pointer(&mut self, input: PointerInput) {
        let (deliveries, _restyled, updates, dismissals) = {
            let mut rt = self.platform.lock().unwrap();
            let (deliveries, restyled) = rt.pointer(input).unwrap_or_default();
            let updates = rt.take_watcher_updates().unwrap_or_default();
            let dismissals = rt.take_overlay_dismissals().unwrap_or_default();
            (deliveries, restyled, updates, dismissals)
        };
        self.watchers.flush(updates);
        self.watchers.flush_overlays(dismissals);
        self.hand_over(deliveries);
    }

    fn key(&mut self, event: KeyEvent) {
        let copies = event.is_shortcut('c') || event.is_shortcut('x');
        let pasted = if event.is_shortcut('v') {
            self.clipboard.read()
        } else {
            None
        };
        if copies
            && let Some(selected) = self.core.lock().unwrap().selected_text()
        {
            self.clipboard.write(&selected);
        }
        self.dispatch_key(event);
        if let Some(text) = pasted {
            self.dispatch_key(KeyEvent {
                down: true,
                key: "Paste".to_owned(),
                code: String::new(),
                modifiers: Default::default(),
                repeat: false,
                text: Some(text),
            });
        }
    }

    fn dispatch_key(&self, event: KeyEvent) {
        let mut platform = self.platform.lock().unwrap();
        let listeners = platform.route_key(&event).unwrap_or_default();
        let dismissals = platform.take_overlay_dismissals().unwrap_or_default();
        if listeners.is_empty() {
            let _ = platform.act_on_key(&event);
            drop(platform);
            self.watchers.flush_overlays(dismissals);
            return;
        }
        drop(platform);
        self.watchers.flush_overlays(dismissals);
        self.send(Input::Key(KeyDelivery { event, listeners }));
    }

    fn is_dirty(&self) -> bool {
        self.core.lock().unwrap().dirty
    }

    fn current_viewport(&self) -> (u32, u32, f32) {
        (self.width, self.height, self.scale)
    }

    fn find_text(&self, needle: &str, exact: bool) -> Vec<DriverNodeRect> {
        let nodes = self.core.lock().unwrap().inspect_tree();
        nodes
            .iter()
            .filter_map(|n| {
                let text = n.text.as_deref()?;
                let hit = if exact {
                    text == needle
                } else {
                    text.contains(needle)
                };
                if !hit {
                    return None;
                }
                let b = n.bounds?;
                Some(DriverNodeRect {
                    id: n.id,
                    x: b.x,
                    y: b.y,
                    width: b.width,
                    height: b.height,
                })
            })
            .collect()
    }

    fn find_role(&self, role: &str) -> Vec<DriverNodeRect> {
        let nodes = self.core.lock().unwrap().inspect_tree();
        nodes
            .iter()
            .filter_map(|n| {
                let sem = n.semantics.as_ref()?;
                if sem.role == zenafx_render::types::Role::None || sem.role.as_aria_str() != role {
                    return None;
                }
                let b = n.bounds?;
                Some(DriverNodeRect {
                    id: n.id,
                    x: b.x,
                    y: b.y,
                    width: b.width,
                    height: b.height,
                })
            })
            .collect()
    }

    fn env(&self) -> crate::ui::types::HostEnv {
        self.core.lock().unwrap().env()
    }

    fn set_env(&mut self, env: crate::ui::types::HostEnv) {
        let updates = {
            let mut rt = self.platform.lock().unwrap();
            let _ = rt.set_env(env);
            rt.take_watcher_updates().unwrap_or_default()
        };
        self.watchers.flush(updates);
    }

    fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.platform.lock().unwrap().set_modifiers(modifiers);
    }

    fn inspect_json(&self) -> String {
        let raw = self.core.lock().unwrap().inspect_tree();
        let tree = InspectTree {
            width: self.width,
            height: self.height,
            scale: self.scale,
            nodes: raw.iter().map(InspectNode::from_render).collect(),
        };
        serde_json::to_string(&tree).unwrap_or_else(|_| "{}".to_owned())
    }

    fn scene_snapshot(&self) -> String {
        let raw = self.core.lock().unwrap().inspect_tree();
        format_scene_snapshot(&raw)
    }

    fn screenshot(&mut self, path: &str) -> std::result::Result<String, String> {
        let (w, h, s) = self.current_viewport();
        self.frame(w, h, s);
        let p = Path::new(path);
        if let Some(parent) = p.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = painter_to_png(&self.painter).map_err(|e| e.to_string())?;
        std::fs::write(p, bytes).map_err(|e| e.to_string())?;
        Ok(path.to_owned())
    }

    fn compare_screenshot(
        &mut self,
        golden_path: &str,
        max_diff_ratio: f32,
    ) -> std::result::Result<DriverDiffResult, String> {
        let (w, h, s) = self.current_viewport();
        self.frame(w, h, s);
        let diff = compare_painter_to_golden(
            &self.painter,
            Path::new(golden_path),
            max_diff_ratio,
            1,
            false,
        )
        .map_err(|e| e.to_string())?;
        Ok(DriverDiffResult {
            matched: diff.matched,
            diff_pixels: diff.diff_pixels,
            total_pixels: diff.total_pixels,
            diff_ratio: diff.diff_ratio,
            message: diff.message,
        })
    }

    fn reset(&mut self) {
        let listener_ids = self.listeners.end_all();
        let watcher_ids = self.watchers.end_all();
        {
            let mut rt = self.platform.lock().unwrap();
            for id in listener_ids {
                let _ = rt.unlisten(id);
            }
            for id in watcher_ids {
                let _ = rt.unwatch(id);
            }
        }
        self.core.lock().unwrap().reset_interaction();
        self.writes.store(0, Ordering::Relaxed);
    }
}

async fn settle_async(driver: Arc<Mutex<TestDriverInner>>) -> DriverFrameMetrics {
    let deadline = Instant::now() + DEFAULT_SETTLE_TIMEOUT;
    let (undelivered, writes) = {
        let guard = driver.lock().unwrap();
        (guard.undelivered.clone(), guard.writes.clone())
    };
    let mut metrics = {
        let mut guard = driver.lock().unwrap();
        let (w, h, s) = guard.current_viewport();
        guard.frame(w, h, s)
    };
    loop {
        while undelivered.load(Ordering::Relaxed) > 0 {
            if Instant::now() > deadline {
                return metrics;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let dirty = driver.lock().unwrap().is_dirty();
        if dirty {
            let mut guard = driver.lock().unwrap();
            let (w, h, s) = guard.current_viewport();
            metrics = guard.frame(w, h, s);
            continue;
        }
        let writes_before = writes.load(Ordering::Relaxed);
        tokio::time::sleep(Duration::from_millis(2)).await;
        let still_clean = undelivered.load(Ordering::Relaxed) == 0
            && !driver.lock().unwrap().is_dirty()
            && writes.load(Ordering::Relaxed) == writes_before;
        if still_clean || Instant::now() > deadline {
            return metrics;
        }
        let mut guard = driver.lock().unwrap();
        let (w, h, s) = guard.current_viewport();
        metrics = guard.frame(w, h, s);
    }
}

fn add_driver_to_linker(
    linker: &mut Linker<UiHostState>,
    driver: Arc<Mutex<TestDriverInner>>,
) -> Result<()> {
    let mut inst = linker.instance("zenafx:host/driver@0.1.0")?;

    let d = driver.clone();
    inst.func_wrap(
        "frame",
        move |_caller: StoreContextMut<'_, UiHostState>, (w, h, scale): (u32, u32, f32)| {
            let m = d.lock().unwrap().frame(w, h, scale);
            Ok((m,))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent("settle", move |_accessor, (): ()| {
        let d = d.clone();
        Box::pin(async move {
            let m = settle_async(d).await;
            Ok((m,))
        })
    })?;

    let d = driver.clone();
    inst.func_wrap_concurrent("pointer-move", move |_accessor, (x, y): (f32, f32)| {
        let d = d.clone();
        Box::pin(async move {
            d.lock().unwrap().pointer(PointerInput::Moved { x, y });
            settle_async(d).await;
            Ok(())
        })
    })?;

    let d = driver.clone();
    inst.func_wrap_concurrent(
        "pointer-down",
        move |_accessor, (x, y, button): (f32, f32, u8)| {
            let d = d.clone();
            Box::pin(async move {
                d.lock().unwrap().pointer(PointerInput::Button {
                    x,
                    y,
                    button,
                    down: true,
                });
                settle_async(d).await;
                Ok(())
            })
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent(
        "pointer-up",
        move |_accessor, (x, y, button): (f32, f32, u8)| {
            let d = d.clone();
            Box::pin(async move {
                d.lock().unwrap().pointer(PointerInput::Button {
                    x,
                    y,
                    button,
                    down: false,
                });
                settle_async(d).await;
                Ok(())
            })
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent("pointer-cancel", move |_accessor, (): ()| {
        let d = d.clone();
        Box::pin(async move {
            d.lock().unwrap().pointer(PointerInput::Cancel);
            settle_async(d).await;
            Ok(())
        })
    })?;

    let d = driver.clone();
    inst.func_wrap(
        "set-modifiers",
        move |_caller: StoreContextMut<'_, UiHostState>,
              (shift, control, alt, meta): (bool, bool, bool, bool)| {
            d.lock().unwrap().set_modifiers(Modifiers {
                shift,
                control,
                alt,
                meta,
            });
            Ok(())
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "set-env",
        move |_caller: StoreContextMut<'_, UiHostState>,
              (
            prefers_dark,
            prefers_reduced_motion,
            prefers_high_contrast,
            text_scale,
            is_mac,
        ): (bool, bool, bool, f32, Option<bool>)| {
            let mut guard = d.lock().unwrap();
            let resolved_mac = is_mac.unwrap_or_else(|| guard.env().is_mac);
            guard.set_env(crate::ui::types::HostEnv {
                prefers_dark,
                prefers_reduced_motion,
                prefers_high_contrast,
                is_mac: resolved_mac,
                text_scale,
            });
            Ok(())
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent("click", move |_accessor, (x, y): (f32, f32)| {
        let d = d.clone();
        Box::pin(async move {
            d.lock().unwrap().pointer(PointerInput::Moved { x, y });
            settle_async(d.clone()).await;
            d.lock().unwrap().pointer(PointerInput::Button {
                x,
                y,
                button: 0,
                down: true,
            });
            settle_async(d.clone()).await;
            d.lock().unwrap().pointer(PointerInput::Button {
                x,
                y,
                button: 0,
                down: false,
            });
            settle_async(d).await;
            Ok(())
        })
    })?;

    let d = driver.clone();
    inst.func_wrap_concurrent(
        "wheel",
        move |_accessor, (x, y, dx, dy): (f32, f32, f32, f32)| {
            let d = d.clone();
            Box::pin(async move {
                d.lock()
                    .unwrap()
                    .pointer(PointerInput::Wheel { x, y, dx, dy });
                settle_async(d).await;
                Ok(())
            })
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent(
        "key-down",
        move |_accessor,
              (key, code, shift, control, alt, meta, text): (
            String,
            String,
            bool,
            bool,
            bool,
            bool,
            Option<String>,
        )| {
            let d = d.clone();
            Box::pin(async move {
                d.lock().unwrap().key(KeyEvent {
                    down: true,
                    key,
                    code,
                    modifiers: Modifiers {
                        shift,
                        control,
                        alt,
                        meta,
                    },
                    repeat: false,
                    text,
                });
                settle_async(d).await;
                Ok(())
            })
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent(
        "key-up",
        move |_accessor,
              (key, code, shift, control, alt, meta): (
            String,
            String,
            bool,
            bool,
            bool,
            bool,
        )| {
            let d = d.clone();
            Box::pin(async move {
                d.lock().unwrap().key(KeyEvent {
                    down: false,
                    key,
                    code,
                    modifiers: Modifiers {
                        shift,
                        control,
                        alt,
                        meta,
                    },
                    repeat: false,
                    text: None,
                });
                settle_async(d).await;
                Ok(())
            })
        },
    )?;

    let d = driver.clone();
    inst.func_wrap_concurrent("type-text", move |_accessor, (text,): (String,)| {
        let d = d.clone();
        Box::pin(async move {
            for ch in text.chars() {
                let s = ch.to_string();
                let mods = Modifiers {
                    shift: ch.is_uppercase(),
                    ..Modifiers::default()
                };
                d.lock().unwrap().key(KeyEvent {
                    down: true,
                    key: s.clone(),
                    code: String::new(),
                    modifiers: mods,
                    repeat: false,
                    text: Some(s.clone()),
                });
                settle_async(d.clone()).await;
                d.lock().unwrap().key(KeyEvent {
                    down: false,
                    key: s,
                    code: String::new(),
                    modifiers: mods,
                    repeat: false,
                    text: None,
                });
                settle_async(d.clone()).await;
            }
            Ok(())
        })
    })?;

    let d = driver.clone();
    inst.func_wrap(
        "find-text",
        move |_caller: StoreContextMut<'_, UiHostState>, (needle, exact): (String, bool)| {
            Ok((d.lock().unwrap().find_text(&needle, exact),))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "find-role",
        move |_caller: StoreContextMut<'_, UiHostState>, (role,): (String,)| {
            Ok((d.lock().unwrap().find_role(&role),))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "inspect-json",
        move |_caller: StoreContextMut<'_, UiHostState>, (): ()| {
            Ok((d.lock().unwrap().inspect_json(),))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "scene-snapshot",
        move |_caller: StoreContextMut<'_, UiHostState>, (): ()| {
            Ok((d.lock().unwrap().scene_snapshot(),))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "screenshot",
        move |_caller: StoreContextMut<'_, UiHostState>, (path,): (String,)| {
            Ok((d.lock().unwrap().screenshot(&path),))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "compare-screenshot",
        move |_caller: StoreContextMut<'_, UiHostState>, (golden, max_diff): (String, f32)| {
            Ok((d.lock().unwrap().compare_screenshot(&golden, max_diff),))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "metrics",
        move |_caller: StoreContextMut<'_, UiHostState>, (): ()| {
            Ok((d.lock().unwrap().last_metrics,))
        },
    )?;

    let d = driver.clone();
    inst.func_wrap(
        "reset",
        move |_caller: StoreContextMut<'_, UiHostState>, (): ()| {
            d.lock().unwrap().reset();
            Ok(())
        },
    )?;

    let d = driver;
    inst.func_wrap(
        "set-exit-code",
        move |_caller: StoreContextMut<'_, UiHostState>, (code,): (i32,)| {
            d.lock().unwrap().exit_code.store(code, Ordering::Relaxed);
            Ok(())
        },
    )?;

    Ok(())
}

/// Run a compiled Zena UI test component with `zenafx:host/driver@0.1.0` linked
/// in-process, returning the exit code reported by the test component (0 on
/// success).
pub fn run_test_component(
    engine: &Engine,
    test_path: &Path,
    platform_path: Option<&Path>,
    font_dir: Option<&Path>,
    capabilities: Capabilities,
) -> Result<i32> {
    let mut platform = match platform_path {
        Some(p) => PlatformRuntime::load(engine, p)?,
        None => PlatformRuntime::load_default(engine)?,
    };
    let root_node = platform.root()?;
    let shared = SharedHost::new(platform);

    if let Some(dir) = font_dir {
        let mut entries: Vec<_> = std::fs::read_dir(dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf"))
            })
            .collect();
        entries.sort();
        let mut text = shared.text.lock().unwrap();
        for p in entries {
            let bytes = std::fs::read(&p)?;
            text.register_font(bytes);
        }
    }

    let undelivered = Arc::new(AtomicU32::new(0));
    let (deliveries_tx, deliveries_rx) = unbounded_channel::<Input>();
    let dispatcher = spawn_input_dispatcher(
        shared.listeners.clone(),
        shared.platform.clone(),
        shared.wake.clone(),
        deliveries_rx,
        undelivered.clone(),
    )?;

    let exit_code = Arc::new(AtomicI32::new(0));
    let devtools_ctrl = Arc::new(SceneDevToolsController {
        platform: shared.platform.clone(),
        core: shared.core.clone(),
        text: shared.text.clone(),
        writes: shared.writes.clone(),
        guest_entries: shared.entries.clone(),
        listeners: shared.listeners.clone(),
        background: crate::ui::types::Color::rgb(1.0, 1.0, 1.0),
        telemetry: Arc::new(Mutex::new(ViewportTelemetry::default())),
        inspect_enabled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        measure_enabled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        dock_mode: Arc::new(Mutex::new(DevToolsDockMode::Right)),
        target_wake: shared.wake.clone(),
        host_relayout: Arc::new(Mutex::new(None)),
        subscribers: InspectSubscribers::default(),
    });
    let driver = Arc::new(Mutex::new(TestDriverInner {
        platform: shared.platform.clone(),
        core: shared.core.clone(),
        text: shared.text.clone(),
        painter: Painter::new(800, 600),
        width: 800,
        height: 600,
        scale: 1.0,
        deliveries: Some(deliveries_tx),
        undelivered,
        listeners: shared.listeners.clone(),
        watchers: shared.watchers.clone(),
        writes: shared.writes.clone(),
        entries: shared.entries.clone(),
        clipboard: Box::new(Memory::default()),
        last_metrics: DriverFrameMetrics::default(),
        exit_code: exit_code.clone(),
        devtools: devtools_ctrl.clone(),
        frame_index: 0,
    }));

    let component = super::load_component_cached(engine, test_path).map_err(|e| {
        anyhow!(
            "could not load test component {}: {e:?}",
            test_path.display()
        )
    })?;
    let state = shared
        .state_for(engine, root_node, None, &capabilities)?
        .with_devtools(devtools_ctrl);
    let entries = state.guest_entries.clone();

    let mut linker: Linker<UiHostState> = Linker::new(engine);
    add_host_to_linker(&mut linker)?;
    add_capabilities_to_linker(&mut linker, &capabilities)?;
    add_http_to_linker(&mut linker)?;
    add_driver_to_linker(&mut linker, driver.clone())?;
    add_devtools_to_linker(&mut linker)?;

    let mut store = Store::new(engine, state);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| anyhow!("could not create tokio runtime for test runner: {e}"))?;

    let run_result: Result<()> = rt.block_on(async {
        let instance = linker
            .instantiate_async(&mut store, &component)
            .await
            .map_err(|e| anyhow!("could not instantiate {}: {e:?}", test_path.display()))?;
        let app = instance
            .get_export_index(&mut store, None, APP)
            .ok_or_else(|| anyhow!("{} does not export {APP}", test_path.display()))?;
        let main_idx = instance
            .get_export_index(&mut store, Some(&app), "main")
            .ok_or_else(|| anyhow!("{} exports no `main`", test_path.display()))?;
        let main = instance
            .get_typed_func::<(), ()>(&mut store, &main_idx)
            .map_err(|e| anyhow!("{}'s `main` has unexpected type: {e:?}", test_path.display()))?;

        let driver_cleanup = driver.clone();
        store
            .run_concurrent(async |accessor| {
                entries.fetch_add(1, Ordering::Relaxed);
                let res = main
                    .call_concurrent(accessor, ())
                    .await
                    .map_err(|e| anyhow!("{}'s `main` trapped: {e:?}", test_path.display()));
                driver_cleanup.lock().unwrap().reset();
                res
            })
            .await
            .map_err(|e| anyhow!("{} trapped: {e:?}", test_path.display()))??;
        Ok(())
    });

    // Close the deliveries channel and drop store/linker so the input
    // dispatcher thread exits immediately.
    driver.lock().unwrap().deliveries.take();
    drop(store);
    drop(linker);
    drop(driver);
    let _ = dispatcher.join();

    run_result?;
    Ok(exit_code.load(Ordering::Relaxed))
}

fn frame_perf_to_driver(p: FramePerf) -> DriverFrameMetrics {
    DriverFrameMetrics {
        total_nodes: p.total_nodes,
        visible_nodes: p.visible_nodes,
        quads: p.quads,
        glyph_runs: p.glyph_runs,
        solves: p.solves,
        guest_entries: p.guest_entries,
        writes: p.writes,
        events_delivered: p.events_delivered,
        solve_us: p.solve_us,
        display_list_us: p.display_list_us,
        raster_us: p.raster_us,
    }
}

struct DriverComponentState {
    runtime: ComponentState,
    http_hooks: ScopedHttpHooks,
}

impl WasiView for DriverComponentState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        self.runtime.ctx()
    }
}

impl wasmtime_wasi_http::WasiHttpView for DriverComponentState {
    fn http(&mut self) -> wasmtime_wasi_http::WasiHttpCtxView<'_> {
        wasmtime_wasi_http::WasiHttpCtxView {
            ctx: &mut self.runtime.http,
            table: &mut self.runtime.table,
            hooks: &mut self.http_hooks,
        }
    }
}

fn add_session_driver_to_linker(
    linker: &mut Linker<DriverComponentState>,
    session: Arc<Mutex<Option<DriverSession>>>,
    exit_code: Arc<AtomicI32>,
) -> Result<()> {
    wasmtime_wasi::p3::clocks::add_to_linker(linker)?;
    wasmtime_wasi::p3::random::add_to_linker(linker)?;
    wasmtime_wasi::p3::cli::add_to_linker(linker)?;
    zena_runtime::component::add_stack_trace_to_linker(linker)?;

    let mut inst = linker.instance("zenafx:host/driver@0.1.0")?;

    let s = session.clone();
    inst.func_wrap(
        "frame",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (w, h, scale): (u32, u32, f32)| {
            let mut guard = s.lock().unwrap();
            let sess = guard.as_mut().expect("active driver session");
            sess.resize(w, h, Some(scale));
            Ok((frame_perf_to_driver(sess.frame()),))
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent("settle", move |_accessor, (): ()| {
        let s = s.clone();
        Box::pin(async move {
            let res = tokio::task::spawn_blocking(move || {
                let mut guard = s.lock().unwrap();
                let sess = guard.as_mut().expect("active driver session");
                sess.settle(DEFAULT_SETTLE_TIMEOUT)
            })
            .await
            .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
            .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
            Ok((frame_perf_to_driver(res),))
        })
    })?;

    let s = session.clone();
    inst.func_wrap_concurrent("pointer-move", move |_accessor, (x, y): (f32, f32)| {
        let s = s.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let mut guard = s.lock().unwrap();
                guard
                    .as_mut()
                    .expect("active driver session")
                    .pointer_move(x, y)
            })
            .await
            .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
            .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
            Ok(())
        })
    })?;

    let s = session.clone();
    inst.func_wrap_concurrent(
        "pointer-down",
        move |_accessor, (x, y, button): (f32, f32, u8)| {
            let s = s.clone();
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = s.lock().unwrap();
                    guard
                        .as_mut()
                        .expect("active driver session")
                        .pointer_down(x, y, button)
                })
                .await
                .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
                .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
                Ok(())
            })
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent(
        "pointer-up",
        move |_accessor, (x, y, button): (f32, f32, u8)| {
            let s = s.clone();
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = s.lock().unwrap();
                    guard
                        .as_mut()
                        .expect("active driver session")
                        .pointer_up(x, y, button)
                })
                .await
                .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
                .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
                Ok(())
            })
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent("pointer-cancel", move |_accessor, (): ()| {
        let s = s.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let mut guard = s.lock().unwrap();
                guard
                    .as_mut()
                    .expect("active driver session")
                    .pointer_cancel()
            })
            .await
            .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
            .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
            Ok(())
        })
    })?;

    let s = session.clone();
    inst.func_wrap(
        "set-modifiers",
        move |_caller: StoreContextMut<'_, DriverComponentState>,
              (shift, control, alt, meta): (bool, bool, bool, bool)| {
            let mut guard = s.lock().unwrap();
            guard
                .as_mut()
                .expect("active driver session")
                .set_modifiers(Modifiers {
                    shift,
                    control,
                    alt,
                    meta,
                });
            Ok(())
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "set-env",
        move |_caller: StoreContextMut<'_, DriverComponentState>,
              (
            prefers_dark,
            prefers_reduced_motion,
            prefers_high_contrast,
            text_scale,
            is_mac,
        ): (bool, bool, bool, f32, Option<bool>)| {
            let mut guard = s.lock().unwrap();
            let session = guard.as_mut().expect("active driver session");
            let resolved_mac = is_mac.unwrap_or_else(|| session.env().is_mac);
            let _ = session.set_env(crate::ui::types::HostEnv {
                prefers_dark,
                prefers_reduced_motion,
                prefers_high_contrast,
                is_mac: resolved_mac,
                text_scale,
            });
            Ok(())
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent("click", move |_accessor, (x, y): (f32, f32)| {
        let s = s.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let mut guard = s.lock().unwrap();
                guard.as_mut().expect("active driver session").click(x, y)
            })
            .await
            .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
            .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
            Ok(())
        })
    })?;

    let s = session.clone();
    inst.func_wrap_concurrent(
        "wheel",
        move |_accessor, (x, y, dx, dy): (f32, f32, f32, f32)| {
            let s = s.clone();
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = s.lock().unwrap();
                    guard
                        .as_mut()
                        .expect("active driver session")
                        .wheel(x, y, dx, dy)
                })
                .await
                .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
                .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
                Ok(())
            })
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent(
        "key-down",
        move |_accessor,
              (key, code, shift, control, alt, meta, text): (
            String,
            String,
            bool,
            bool,
            bool,
            bool,
            Option<String>,
        )| {
            let s = s.clone();
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = s.lock().unwrap();
                    guard.as_mut().expect("active driver session").key_down(
                        &key,
                        &code,
                        Modifiers {
                            shift,
                            control,
                            alt,
                            meta,
                        },
                        text,
                    )
                })
                .await
                .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
                .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
                Ok(())
            })
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent(
        "key-up",
        move |_accessor,
              (key, code, shift, control, alt, meta): (
            String,
            String,
            bool,
            bool,
            bool,
            bool,
        )| {
            let s = s.clone();
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = s.lock().unwrap();
                    guard.as_mut().expect("active driver session").key_up(
                        &key,
                        &code,
                        Modifiers {
                            shift,
                            control,
                            alt,
                            meta,
                        },
                    )
                })
                .await
                .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
                .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
                Ok(())
            })
        },
    )?;

    let s = session.clone();
    inst.func_wrap_concurrent("type-text", move |_accessor, (text,): (String,)| {
        let s = s.clone();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let mut guard = s.lock().unwrap();
                guard
                    .as_mut()
                    .expect("active driver session")
                    .type_text(&text)
            })
            .await
            .map_err(|e| wasmtime::Error::msg(format!("driver task failed: {e}")))?
            .map_err(|e| wasmtime::Error::msg(format!("{e}")))?;
            Ok(())
        })
    })?;

    let s = session.clone();
    inst.func_wrap(
        "find-text",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (needle, exact): (String, bool)| {
            let guard = s.lock().unwrap();
            let sess = guard.as_ref().expect("active driver session");
            let rects: Vec<DriverNodeRect> = sess
                .query_by_text(&needle, exact)
                .into_iter()
                .filter_map(|n| {
                    let b = n.bounds?;
                    Some(DriverNodeRect {
                        id: n.id,
                        x: b.x,
                        y: b.y,
                        width: b.width,
                        height: b.height,
                    })
                })
                .collect();
            Ok((rects,))
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "find-role",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (role,): (String,)| {
            let guard = s.lock().unwrap();
            let sess = guard.as_ref().expect("active driver session");
            let rects: Vec<DriverNodeRect> = sess
                .query_by_role(&role)
                .into_iter()
                .filter_map(|n| {
                    let b = n.bounds?;
                    Some(DriverNodeRect {
                        id: n.id,
                        x: b.x,
                        y: b.y,
                        width: b.width,
                        height: b.height,
                    })
                })
                .collect();
            Ok((rects,))
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "inspect-json",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (): ()| {
            let guard = s.lock().unwrap();
            let sess = guard.as_ref().expect("active driver session");
            let json = serde_json::to_string(&sess.inspect_tree()).unwrap_or_else(|_| "{}".to_owned());
            Ok((json,))
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "scene-snapshot",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (): ()| {
            let guard = s.lock().unwrap();
            let sess = guard.as_ref().expect("active driver session");
            Ok((sess.scene_snapshot(),))
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "screenshot",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (path,): (String,)| {
            let mut guard = s.lock().unwrap();
            let sess = guard.as_mut().expect("active driver session");
            sess.frame();
            let res = sess
                .save_screenshot(Path::new(&path))
                .map(|()| path)
                .map_err(|e| e.to_string());
            Ok((res,))
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "compare-screenshot",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (golden, max_diff): (String, f32)| {
            let mut guard = s.lock().unwrap();
            let sess = guard.as_mut().expect("active driver session");
            sess.frame();
            let res = sess
                .compare_screenshot(Path::new(&golden), max_diff, false)
                .map(|diff| DriverDiffResult {
                    matched: diff.matched,
                    diff_pixels: diff.diff_pixels,
                    total_pixels: diff.total_pixels,
                    diff_ratio: diff.diff_ratio,
                    message: diff.message,
                })
                .map_err(|e| e.to_string());
            Ok((res,))
        },
    )?;

    let s = session.clone();
    inst.func_wrap(
        "metrics",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (): ()| {
            let guard = s.lock().unwrap();
            let sess = guard.as_ref().expect("active driver session");
            Ok((frame_perf_to_driver(sess.last_perf()),))
        },
    )?;

    let s = session;
    inst.func_wrap(
        "reset",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (): ()| {
            let mut guard = s.lock().unwrap();
            guard
                .as_mut()
                .expect("active driver session")
                .scene_mut()
                .reset_interaction();
            Ok(())
        },
    )?;

    inst.func_wrap(
        "set-exit-code",
        move |_caller: StoreContextMut<'_, DriverComponentState>, (code,): (i32,)| {
            exit_code.store(code, Ordering::Relaxed);
            Ok(())
        },
    )?;

    Ok(())
}

/// Run an external Wasm driver component speaking `zenafx:host/driver@0.1.0`
/// against an already-loaded target [`DriverSession`], returning the session
/// and the exit code reported via `set-exit-code`.
///
/// The target application runs in its own isolated store and worker thread with
/// no driver imports, while the driver component runs in a second store linked
/// only to `zenafx:host/driver@0.1.0` and WASI CLI/clocks/random.
pub fn run_driver_component(
    engine: &Engine,
    driver_path: &Path,
    session: DriverSession,
    capabilities: Capabilities,
) -> Result<(DriverSession, i32)> {
    let component = super::load_component_cached(engine, driver_path).map_err(|e| {
        anyhow!(
            "could not load driver component {}: {e:?}",
            driver_path.display()
        )
    })?;
    let runtime = build_component_state(engine, &capabilities)?;
    let http_hooks = ScopedHttpHooks::new(&capabilities.allowed_http_hosts);
    let state = DriverComponentState {
        runtime,
        http_hooks,
    };

    let shared_session = Arc::new(Mutex::new(Some(session)));
    let exit_code = Arc::new(AtomicI32::new(0));

    let mut linker: Linker<DriverComponentState> = Linker::new(engine);
    add_session_driver_to_linker(&mut linker, shared_session.clone(), exit_code.clone())?;
    add_http_to_linker(&mut linker)?;
    if !capabilities.dirs.is_empty() {
        wasmtime_wasi::p3::filesystem::add_to_linker(&mut linker)?;
    }

    let mut store = Store::new(engine, state);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| anyhow!("could not create tokio runtime for driver component: {e}"))?;

    let run_result: Result<()> = rt.block_on(async {
        let instance = linker
            .instantiate_async(&mut store, &component)
            .await
            .map_err(|e| anyhow!("could not instantiate {}: {e:?}", driver_path.display()))?;
        let app = instance
            .get_export_index(&mut store, None, APP)
            .ok_or_else(|| anyhow!("{} does not export {APP}", driver_path.display()))?;
        let main_idx = instance
            .get_export_index(&mut store, Some(&app), "main")
            .ok_or_else(|| anyhow!("{} exports no `main`", driver_path.display()))?;
        let main = instance
            .get_typed_func::<(), ()>(&mut store, &main_idx)
            .map_err(|e| {
                anyhow!(
                    "{}'s `main` has unexpected type: {e:?}",
                    driver_path.display()
                )
            })?;

        store
            .run_concurrent(async |accessor| {
                main.call_concurrent(accessor, ()).await.map_err(|e| {
                    anyhow!("{}'s `main` trapped: {e:?}", driver_path.display())
                })
            })
            .await
            .map_err(|e| anyhow!("{} trapped: {e:?}", driver_path.display()))??;
        Ok(())
    });

    drop(store);
    drop(linker);
    let session = shared_session
        .lock()
        .unwrap()
        .take()
        .expect("driver session still held");
    run_result?;
    Ok((session, exit_code.load(Ordering::Relaxed)))
}
