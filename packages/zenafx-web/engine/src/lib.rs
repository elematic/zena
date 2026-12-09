//! WebAssembly C-ABI bridge around [`zenafx_render::core::RenderCore`].
//!
//! Compiles to `wasm32-unknown-unknown` so the browser host runs the exact same
//! minimal native core (`RenderCore`, `taffy` flexbox solver, `parley` text
//! shaper, and `vello_cpu` rasterizer) beneath `platform.wasm` as the native
//! `zfx` binary.

mod codec;

use std::alloc::{Layout, alloc as rust_alloc, dealloc as rust_dealloc};
use std::cell::RefCell;
use std::fmt::Write as _;

use zenafx_render::core::{InspectOverlayState, RenderCore, RenderNodeInspect};
use zenafx_render::demo::{self, FlatScene};
use zenafx_render::events::{KeyDefault, Modifiers, PointerInput};
use zenafx_render::paint::Painter;
use zenafx_render::scene::TextSelection;
use zenafx_render::text::TextEngine;
use zenafx_render::types::{Color, Command, HostEnv, LiveRegion, Overflow, Role, Size};

struct EngineInstance {
    text: TextEngine,
    core: RenderCore,
    demo_scene: Option<FlatScene>,
    painter: Painter,
    scale: f32,
    rgba_buf: Vec<u8>,
    rgba_dirty: bool,
    last_bg_opaque: bool,
    out_buf: Vec<u8>,
    last_commands: Vec<Command>,
}

impl EngineInstance {
    fn new() -> Self {
        Self {
            text: TextEngine::new(),
            core: RenderCore::new(),
            demo_scene: None,
            painter: Painter::new(1, 1),
            scale: 1.0,
            rgba_buf: Vec::new(),
            rgba_dirty: true,
            last_bg_opaque: true,
            out_buf: Vec::new(),
            last_commands: Vec::new(),
        }
    }
}

thread_local! {
    static ENGINES: RefCell<Vec<Option<EngineInstance>>> = const { RefCell::new(Vec::new()) };
}

fn with_engine<R>(handle: u32, f: impl FnOnce(&mut EngineInstance) -> R) -> Option<R> {
    ENGINES.with(|cell| {
        let mut list = cell.borrow_mut();
        let slot = list.get_mut(handle as usize)?.as_mut()?;
        Some(f(slot))
    })
}

/// Allocate `len` bytes in Wasm linear memory (8-byte aligned).
#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    let size = len.max(1);
    let layout = Layout::from_size_align(size, 8).expect("valid layout");
    unsafe { rust_alloc(layout) }
}

/// Free a buffer previously returned by [`alloc`].
#[unsafe(no_mangle)]
pub extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() {
        return;
    }
    let size = len.max(1);
    let layout = Layout::from_size_align(size, 8).expect("valid layout");
    unsafe { rust_dealloc(ptr, layout) };
}

/// Create a new ZenaFX rendering engine instance and return its handle.
#[unsafe(no_mangle)]
pub extern "C" fn engine_new() -> u32 {
    ENGINES.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some((idx, slot)) = list.iter_mut().enumerate().find(|(_, s)| s.is_none()) {
            *slot = Some(EngineInstance::new());
            idx as u32
        } else {
            list.push(Some(EngineInstance::new()));
            (list.len() - 1) as u32
        }
    })
}

/// Destroy an engine instance and release its memory.
#[unsafe(no_mangle)]
pub extern "C" fn engine_drop(handle: u32) {
    ENGINES.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(slot) = list.get_mut(handle as usize) {
            *slot = None;
        }
    });
}

/// Register raw TTF/OTF font bytes with the engine's `TextEngine`.
/// Returns the number of font faces registered.
#[unsafe(no_mangle)]
pub extern "C" fn engine_register_font(handle: u32, ptr: *const u8, len: usize) -> u32 {
    if ptr.is_null() || len == 0 {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    with_engine(handle, |eng| eng.text.register_font(bytes) as u32).unwrap_or(0)
}

/// Register raw TTF/OTF font bytes as the priority `monospace` / `ui-monospace` font.
/// Returns the number of font faces registered.
#[unsafe(no_mangle)]
pub extern "C" fn engine_register_monospace_font(handle: u32, ptr: *const u8, len: usize) -> u32 {
    if ptr.is_null() || len == 0 {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) }.to_vec();
    with_engine(handle, |eng| eng.text.register_monospace_font(bytes) as u32).unwrap_or(0)
}

/// Set physical pixels per logical pixel (devicePixelRatio).
#[unsafe(no_mangle)]
pub extern "C" fn engine_set_scale(handle: u32, scale: f32) {
    let next = if scale.is_finite() && scale > 0.0 {
        scale.max(0.25)
    } else {
        1.0
    };
    with_engine(handle, |eng| {
        eng.scale = next;
        eng.painter.set_scale(next);
    });
}

/// Load the built-in Rust "Hello, world" card demo (the web equivalent of `zfx --ui`).
#[unsafe(no_mangle)]
pub extern "C" fn engine_load_hello_demo(handle: u32, ptr: *const u8, len: usize) {
    let message = if ptr.is_null() || len == 0 {
        "Hello from ZenaFX on the Web!".to_owned()
    } else {
        let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
        String::from_utf8_lossy(bytes).into_owned()
    };
    with_engine(handle, |eng| {
        let flat = demo::hello(&mut eng.text, &message);
        eng.demo_scene = Some(flat);
    });
}

// ============================================================================
// `zenafx:core/render@0.1.0` primitives
// ============================================================================

/// `zenafx:core/render.apply(ops)` with binary-encoded `Vec<RenderOp>`.
/// Returns 1 on success, 0 on decode failure.
#[unsafe(no_mangle)]
pub extern "C" fn core_apply(handle: u32, ptr: *const u8, len: usize) -> u32 {
    if ptr.is_null() {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let mut reader = codec::Reader::new(bytes);
    let Some(ops) = reader.render_ops() else {
        return 0;
    };
    with_engine(handle, |eng| {
        eng.demo_scene = None;
        eng.core.apply(&ops, &mut eng.text);
        1
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.selection(id)`.
/// Writes `[anchor: u32, focus: u32]` to `out_buf` and returns 1 when present, 0 when none.
#[unsafe(no_mangle)]
pub extern "C" fn core_selection(handle: u32, id: u32) -> u32 {
    with_engine(handle, |eng| match eng.core.selection_in(id) {
        Some(sel) => {
            codec::encode_u32_slice(&[sel.anchor, sel.focus], &mut eng.out_buf);
            1
        }
        None => {
            eng.out_buf.clear();
            0
        }
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.select(id, to)`.
#[unsafe(no_mangle)]
pub extern "C" fn core_select(handle: u32, id: u32, anchor: u32, focus: u32) {
    with_engine(handle, |eng| {
        eng.core.select(id, TextSelection { anchor, focus });
    });
}

/// `zenafx:core/render.set-scroll(id, x, y)`.
#[unsafe(no_mangle)]
pub extern "C" fn core_set_scroll(handle: u32, id: u32, x: f32, y: f32) {
    with_engine(handle, |eng| {
        eng.core.set_scroll(id, x, y);
    });
}

/// `zenafx:core/render.bounds(id)`.
/// Writes `[x, y, width, height]` (`f32` little-endian) to `out_buf` and returns 1 if placed.
#[unsafe(no_mangle)]
pub extern "C" fn core_bounds(handle: u32, id: u32) -> u32 {
    with_engine(handle, |eng| match eng.core.bounds(id) {
        Some(r) => {
            codec::encode_f32_slice(&[r.x, r.y, r.width, r.height], &mut eng.out_buf);
            1
        }
        None => {
            eng.out_buf.clear();
            0
        }
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.get-node-metrics(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn core_node_metrics(handle: u32, id: u32) -> u32 {
    with_engine(handle, |eng| {
        if eng.core.is_dirty() {
            eng.core.ensure_layout(&mut eng.text);
        }
        match eng.core.node_metrics(id) {
            Some(m) => {
                codec::encode_node_metrics(&m, &mut eng.out_buf);
                1
            }
            None => {
                eng.out_buf.clear();
                0
            }
        }
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.get-text-metrics(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn core_text_metrics(handle: u32, id: u32) -> u32 {
    with_engine(handle, |eng| {
        if eng.core.is_dirty() {
            eng.core.ensure_layout(&mut eng.text);
        }
        match eng.core.text_metrics(id, &eng.text) {
            Some(tm) => {
                codec::encode_text_metrics(&tm, &mut eng.out_buf);
                1
            }
            None => {
                eng.out_buf.clear();
                0
            }
        }
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.create-image(bytes)`.
/// On success, writes `[id: u32]` to `out_buf` and returns 1.
/// On error, writes UTF-8 error bytes to `out_buf` and returns 0.
#[unsafe(no_mangle)]
pub extern "C" fn core_create_image(handle: u32, ptr: *const u8, len: usize) -> u32 {
    let bytes = if ptr.is_null() || len == 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(ptr, len) }
    };
    with_engine(handle, |eng| match eng.core.create_image(bytes) {
        Ok(id) => {
            eng.out_buf.clear();
            eng.out_buf.extend_from_slice(&id.to_le_bytes());
            1
        }
        Err(msg) => {
            eng.out_buf = msg.into_bytes();
            0
        }
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.drop-image(id)`.
#[unsafe(no_mangle)]
pub extern "C" fn core_drop_image(handle: u32, id: u32) {
    with_engine(handle, |eng| {
        eng.core.drop_image(id);
    });
}

/// `zenafx:core/render.image-size(id)`.
/// Writes `[width: f32, height: f32]` to `out_buf` and returns 1 if present.
#[unsafe(no_mangle)]
pub extern "C" fn core_image_size(handle: u32, id: u32) -> u32 {
    with_engine(handle, |eng| match eng.core.image_size(id) {
        Some(sz) => {
            codec::encode_f32_slice(&[sz.width, sz.height], &mut eng.out_buf);
            1
        }
        None => {
            eng.out_buf.clear();
            0
        }
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_text_index_at(handle: u32, id: u32, x: f32, y: f32) -> u32 {
    with_engine(handle, |eng| eng.core.text_index_at(id, x, y, &mut eng.text)).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_text_caret_rect(handle: u32, id: u32, offset: u32) -> u32 {
    with_engine(handle, |eng| {
        match eng.core.text_caret_rect(id, offset, &mut eng.text) {
            Some(r) => {
                codec::encode_f32_slice(&[r.x, r.y, r.width, r.height], &mut eng.out_buf);
                1
            }
            None => {
                eng.out_buf.clear();
                0
            }
        }
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_text_range_rects(handle: u32, id: u32, start: u32, end: u32) -> u32 {
    with_engine(handle, |eng| {
        let rects = eng.core.text_range_rects(id, start, end, &mut eng.text);
        codec::encode_rects(&rects, &mut eng.out_buf);
        1
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_text_move_line(
    handle: u32,
    id: u32,
    offset: u32,
    delta: i32,
    has_preferred_x: u32,
    preferred_x: f32,
) -> u32 {
    let pref = if has_preferred_x != 0 {
        Some(preferred_x)
    } else {
        None
    };
    with_engine(handle, |eng| {
        eng.core.text_move_line(id, offset, delta, pref, &mut eng.text)
    })
    .unwrap_or(offset)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_text_word_bounds(handle: u32, id: u32, offset: u32) -> u32 {
    with_engine(handle, |eng| {
        let r = eng.core.text_word_bounds(id, offset, &eng.text);
        eng.out_buf.clear();
        eng.out_buf.extend_from_slice(&r.start.to_le_bytes());
        eng.out_buf.extend_from_slice(&r.end.to_le_bytes());
        1
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.capture-pointer(option<id>)`.
/// Encodes resulting `CoreEvent`s into `out_buf` and returns whether `core.dirty` is set.
#[unsafe(no_mangle)]
pub extern "C" fn core_capture_pointer(handle: u32, has_id: u32, id: u32) -> u32 {
    let target = if has_id != 0 { Some(id) } else { None };
    with_engine(handle, |eng| {
        eng.core.capture_pointer(target);
        let events = eng.core.take_events();
        codec::encode_core_events(&events, &mut eng.out_buf);
        u32::from(eng.core.dirty)
    })
    .unwrap_or(0)
}

/// `zenafx:core/render.focus(option<id>) -> bool`.
/// Encodes resulting `CoreEvent`s into `out_buf` and returns bit 0=`dirty`, bit 1=`focus_visible`.
#[unsafe(no_mangle)]
pub extern "C" fn core_focus(handle: u32, has_id: u32, id: u32) -> u32 {
    let target = if has_id != 0 { Some(id) } else { None };
    with_engine(handle, |eng| {
        let events = eng.core.focus(target);
        codec::encode_core_events(&events, &mut eng.out_buf);
        u32::from(eng.core.dirty) | (u32::from(eng.core.focus_visible()) << 1)
    })
    .unwrap_or(0)
}

/// Process a pointer input natively in `RenderCore`.
/// `input_kind`: 0 = Moved(x, y), 1 = Button(x, y, button=a as u8, down=b != 0.0),
/// 2 = Wheel(x, y, dx=a, dy=b), 3 = Left, 4 = Cancel.
/// Encodes `(was_captured, needs_redraw, target: Option<u32>, click_count, modifiers, events: Vec<CoreEvent>)`
/// into `out_buf`.
#[unsafe(no_mangle)]
pub extern "C" fn core_pointer(
    handle: u32,
    input_kind: u32,
    x: f32,
    y: f32,
    a: f32,
    b: f32,
    now_ms: f64,
) -> u32 {
    let input = match input_kind {
        0 => PointerInput::Moved { x, y },
        1 => PointerInput::Button {
            x,
            y,
            button: a as u8,
            down: b != 0.0,
        },
        2 => PointerInput::Wheel { x, y, dx: a, dy: b },
        3 => PointerInput::Left,
        4 => PointerInput::Cancel,
        _ => return 0,
    };
    with_engine(handle, |eng| {
        let was_captured = eng.core.captured().is_some();
        let outcome = eng.core.pointer_at(input, &eng.text, now_ms);
        codec::encode_pointer_outcome(
            was_captured,
            outcome.needs_redraw,
            outcome.target,
            outcome.click_count,
            outcome.modifiers,
            &outcome.events,
            &mut eng.out_buf,
        );
        1
    })
    .unwrap_or(0)
}

/// Update the core's tracked modifier keys (bit 0=shift, 1=control, 2=alt, 3=meta).
#[unsafe(no_mangle)]
pub extern "C" fn core_set_modifiers(handle: u32, bits: u32) {
    let mods = Modifiers {
        shift: (bits & 1) != 0,
        control: (bits & 2) != 0,
        alt: (bits & 4) != 0,
        meta: (bits & 8) != 0,
    };
    with_engine(handle, |eng| {
        eng.core.set_modifiers(mods);
    });
}

/// Update host environment facts (`prefers_dark`, `prefers_reduced_motion`,
/// `prefers_high_contrast`, `is_mac`, `text_scale`) and encode any `CoreEvent::EnvChanged`
/// into `out_buf`. Returns whether `core.dirty` is set.
#[unsafe(no_mangle)]
pub extern "C" fn core_set_env(
    handle: u32,
    prefers_dark: u32,
    prefers_reduced_motion: u32,
    prefers_high_contrast: u32,
    is_mac: u32,
    text_scale: f32,
) -> u32 {
    let env = HostEnv {
        prefers_dark: prefers_dark != 0,
        prefers_reduced_motion: prefers_reduced_motion != 0,
        prefers_high_contrast: prefers_high_contrast != 0,
        is_mac: is_mac != 0,
        text_scale,
    };
    with_engine(handle, |eng| {
        let events = eng.core.set_env(env);
        codec::encode_core_events(&events, &mut eng.out_buf);
        u32::from(eng.core.dirty)
    })
    .unwrap_or(0)
}

fn encode_default_action(action: KeyDefault) -> u8 {
    match action {
        KeyDefault::None => 0,
        KeyDefault::MoveFocus { backwards: false } => 1,
        KeyDefault::MoveFocus { backwards: true } => 2,
        KeyDefault::SelectAll => 3,
    }
}

/// Notice a binary-encoded `KeyEvent` (updates Shift state / overlay Escape), and write
/// `[default_action: u8, has_focused: opt_u32, dirty: u8, events]` into `out_buf`.
#[unsafe(no_mangle)]
pub extern "C" fn core_notice_key(handle: u32, ptr: *const u8, len: usize) -> u32 {
    if ptr.is_null() {
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let mut reader = codec::Reader::new(bytes);
    let Some(event) = reader.key_event() else {
        return 0;
    };
    with_engine(handle, |eng| {
        eng.core.notice_key(&event);
        let default_action = encode_default_action(event.default_action());
        let focused = eng.core.focused();
        let events = eng.core.take_events();
        eng.out_buf.clear();
        eng.out_buf.push(default_action);
        codec::push_opt_u32(focused, &mut eng.out_buf);
        eng.out_buf.push(u8::from(eng.core.dirty));
        codec::push_core_events(&events, &mut eng.out_buf);
        1
    })
    .unwrap_or(0)
}

/// Move keyboard focus (`backwards != 0` for Shift+Tab).
/// Encodes resulting `CoreEvent`s into `out_buf` and returns whether `core.dirty` is set.
#[unsafe(no_mangle)]
pub extern "C" fn core_move_focus(handle: u32, backwards: u32) -> u32 {
    with_engine(handle, |eng| {
        let events = eng.core.move_focus(backwards != 0);
        codec::encode_core_events(&events, &mut eng.out_buf);
        u32::from(eng.core.dirty)
    })
    .unwrap_or(0)
}

/// Select all text in the active field or window. Returns whether `core.dirty` is set.
#[unsafe(no_mangle)]
pub extern "C" fn core_select_all_text(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        eng.core.select_all_text();
        u32::from(eng.core.dirty)
    })
    .unwrap_or(0)
}

/// Current cursor enum index (`0..33`, matching `Cursor::ALL`).
#[unsafe(no_mangle)]
pub extern "C" fn core_cursor(handle: u32) -> u32 {
    with_engine(handle, |eng| eng.core.cursor() as u32).unwrap_or(0)
}

/// Currently selected text in the window, written as UTF-8 bytes to `out_buf`.
/// Returns 1 if text is selected, 0 otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn core_selected_text(handle: u32) -> u32 {
    with_engine(handle, |eng| match eng.core.selected_text() {
        Some(text) => {
            eng.out_buf = text.into_bytes();
            1
        }
        None => {
            eng.out_buf.clear();
            0
        }
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_is_dirty(handle: u32) -> u32 {
    with_engine(handle, |eng| u32::from(eng.core.dirty)).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_solves(handle: u32) -> u32 {
    with_engine(handle, |eng| eng.core.solves).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn core_node_count(handle: u32) -> u32 {
    with_engine(handle, |eng| eng.core.len() as u32).unwrap_or(0)
}

/// Solve layout, build the display list, rasterize with `vello_cpu`, and populate
/// the unpremultiplied RGBA8 buffer (for Canvas2D `ImageData`).
/// Also encodes `(events: Vec<CoreEvent>, draw_hover: Option<Option<u32>>, px: f32, py: f32)`
/// into `out_buf` so the caller can forward watched events to `platform.wasm`.
/// Returns the number of commands drawn.
#[unsafe(no_mangle)]
pub extern "C" fn engine_draw_frame(
    handle: u32,
    width: u32,
    height: u32,
    bg_r: f32,
    bg_g: f32,
    bg_b: f32,
    bg_a: f32,
) -> u32 {
    let w = width.clamp(1, u16::MAX as u32) as u16;
    let h = height.clamp(1, u16::MAX as u32) as u16;
    let available = Size {
        width: w as f32,
        height: h as f32,
    };
    let bg = Color {
        r: bg_r,
        g: bg_g,
        b: bg_b,
        a: bg_a,
    };
    with_engine(handle, |eng| {
        let (commands, scroll_blits, cmd_scrollers) = if let Some(demo) = &eng.demo_scene {
            eng.out_buf.clear();
            (demo.display_list(available, &mut eng.text), Vec::new(), Vec::new())
        } else {
            let cmds = eng.core.draw(available, &mut eng.text);
            let blits = eng.core.take_scroll_blits();
            let scrollers = eng.core.take_cmd_scrollers();
            let events = eng.core.take_events();
            let draw_hover = eng.core.take_draw_hover();
            let pos = eng.core.pointer_pos();
            codec::encode_draw_outcome(&events, draw_hover, pos, &mut eng.out_buf);
            (cmds, blits, scrollers)
        };
        let phys_w = ((w as f32) * eng.scale)
            .round()
            .clamp(1.0, u16::MAX as f32) as u16;
        let phys_h = ((h as f32) * eng.scale)
            .round()
            .clamp(1.0, u16::MAX as f32) as u16;
        eng.painter.resize(phys_w, phys_h);
        eng.painter.set_scale(eng.scale);
        let _ = eng.painter.draw_with_scrollers_timed(
            &commands,
            bg,
            &eng.text,
            &[],
            &scroll_blits,
            &cmd_scrollers,
        );
        let is_opaque = bg.a >= 1.0;
        if eng.painter.last_damage_rect().is_some() || eng.last_bg_opaque != is_opaque {
            eng.rgba_dirty = true;
        }
        eng.last_bg_opaque = is_opaque;
        let count = commands.len() as u32;
        eng.last_commands = commands;
        count
    })
    .unwrap_or(0)
}

/// Pointer to the unpremultiplied RGBA8 framebuffer produced by the last [`engine_draw_frame`].
/// When the background is opaque (`bg.a >= 1.0`), every pixel has alpha 255 so the
/// premultiplied `vello_cpu` pixmap is already unpremultiplied RGBA8 (zero-copy).
#[unsafe(no_mangle)]
pub extern "C" fn engine_rgba_ptr(handle: u32) -> *const u8 {
    with_engine(handle, |eng| {
        if eng.last_bg_opaque {
            return eng.painter.pixels_rgba_bytes().as_ptr();
        }
        let byte_len = eng.painter.pixels_rgba_bytes().len();
        if eng.rgba_dirty || eng.rgba_buf.len() != byte_len {
            eng.rgba_buf.resize(byte_len, 0);
            eng.painter.blit_rgba_unpremul(&mut eng.rgba_buf);
            eng.rgba_dirty = false;
        }
        eng.rgba_buf.as_ptr()
    })
    .unwrap_or(std::ptr::null())
}

/// Byte length of the RGBA8 framebuffer (`width * height * 4`).
#[unsafe(no_mangle)]
pub extern "C" fn engine_rgba_len(handle: u32) -> usize {
    with_engine(handle, |eng| eng.painter.pixels_rgba_bytes().len()).unwrap_or(0)
}

/// Pointer to the premultiplied RGBA8 framebuffer inside `vello_cpu::Pixmap`
/// (zero-copy upload to WebGPU `rgba8unorm` textures).
#[unsafe(no_mangle)]
pub extern "C" fn engine_premul_ptr(handle: u32) -> *const u8 {
    with_engine(handle, |eng| eng.painter.pixels_rgba_bytes().as_ptr())
        .unwrap_or(std::ptr::null())
}

/// Byte length of the premultiplied RGBA8 framebuffer (`width * height * 4`).
#[unsafe(no_mangle)]
pub extern "C" fn engine_premul_len(handle: u32) -> usize {
    with_engine(handle, |eng| eng.painter.pixels_rgba_bytes().len()).unwrap_or(0)
}

/// Damage rect (physical pixels) modified by the last [`engine_draw_frame`].
/// Returns `0` for `w`/`h` on a clean cache hit (no pixels changed).
#[unsafe(no_mangle)]
pub extern "C" fn engine_damage_x(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        eng.painter.last_damage_rect().map_or(0, |r| r.0 as u32)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_damage_y(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        eng.painter.last_damage_rect().map_or(0, |r| r.1 as u32)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_damage_w(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        eng.painter.last_damage_rect().map_or(0, |r| r.2 as u32)
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn engine_damage_h(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        eng.painter.last_damage_rect().map_or(0, |r| r.3 as u32)
    })
    .unwrap_or(0)
}

/// Pointer to the engine's scratch output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn engine_out_ptr(handle: u32) -> *const u8 {
    with_engine(handle, |eng| eng.out_buf.as_ptr()).unwrap_or(std::ptr::null())
}

/// Byte length of the engine's scratch output buffer.
#[unsafe(no_mangle)]
pub extern "C" fn engine_out_len(handle: u32) -> usize {
    with_engine(handle, |eng| eng.out_buf.len()).unwrap_or(0)
}

fn push_json_str(out: &mut String, text: &str) {
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn push_opt_json_str(out: &mut String, text: Option<&str>) {
    match text {
        Some(t) => push_json_str(out, t),
        None => out.push_str("null"),
    }
}

fn push_opt_json_f32(out: &mut String, val: Option<f32>) {
    match val {
        Some(v) if v.is_finite() => {
            let _ = write!(out, "{v}");
        }
        _ => out.push_str("null"),
    }
}

/// Hit-test a point in physical pixels against the last painted tree.
/// Writes `[id: u32]` to `out_buf` and returns 1 if hit, 0 otherwise.
#[unsafe(no_mangle)]
pub extern "C" fn core_hit_test(handle: u32, x: f32, y: f32) -> u32 {
    with_engine(handle, |eng| match eng.core.hit_test(x, y) {
        Some(id) => {
            eng.out_buf.clear();
            eng.out_buf.extend_from_slice(&id.to_le_bytes());
            1
        }
        None => {
            eng.out_buf.clear();
            0
        }
    })
    .unwrap_or(0)
}

/// Update the DevTools inspect highlight and measurement guide state.
/// Returns whether `core.dirty` is set.
#[unsafe(no_mangle)]
pub extern "C" fn core_set_inspect_state(
    handle: u32,
    has_hovered: u32,
    hovered_id: u32,
    has_selected: u32,
    selected_id: u32,
    measure: u32,
) -> u32 {
    with_engine(handle, |eng| {
        let state = InspectOverlayState {
            hovered: (has_hovered != 0).then_some(hovered_id),
            selected: (has_selected != 0).then_some(selected_id),
            measure: measure != 0,
        };
        eng.core.set_inspect_state(state);
        u32::from(eng.core.dirty)
    })
    .unwrap_or(0)
}

/// Encode the latest rasterized frame (or cropped to `node_id` bounds when
/// `has_node != 0`) as RGBA8 PNG bytes written into `out_buf`. Returns byte
/// length (`0` on failure).
#[unsafe(no_mangle)]
pub extern "C" fn engine_capture_screenshot_png(
    handle: u32,
    has_node: u32,
    node_id: u32,
    scale: f32,
) -> u32 {
    with_engine(handle, |eng| {
        let crop = if has_node != 0 {
            match eng.core.inspect_node(node_id).and_then(|n| n.bounds) {
                Some(b) => Some(b),
                None => {
                    eng.out_buf.clear();
                    return 0;
                }
            }
        } else {
            None
        };
        match eng.painter.to_png(crop, scale) {
            Ok(bytes) => {
                let len = bytes.len() as u32;
                eng.out_buf = bytes;
                len
            }
            Err(_) => {
                eng.out_buf.clear();
                0
            }
        }
    })
    .unwrap_or(0)
}

/// Serialize full box-model, layout, interaction, accessibility, and frame
/// statistics into `out_buf` as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn engine_inspect_tree_json(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        let nodes = eng.core.inspect_tree();
        let state = eng.core.inspect_state();
        let stats = eng.core.last_draw_stats();
        let (pw, ph) = eng.painter.size();
        let mut s = String::from("{\"width\":");
        let _ = write!(
            s,
            "{pw},\"height\":{ph},\"focusedNode\":{},\"selectedNode\":{},\"hoveredNode\":{},\"measure\":{},\"stats\":{{\"totalNodes\":{},\"visibleNodes\":{},\"quads\":{},\"glyphRuns\":{},\"solves\":{},\"layoutMs\":{},\"displayListMs\":{},\"dirtyRects\":{},\"scrollBlits\":{},\"paintCacheHits\":{}}},\"nodes\":[",
            opt_u32_json(eng.core.focused()),
            opt_u32_json(state.selected),
            opt_u32_json(state.hovered),
            state.measure,
            stats.total_nodes,
            stats.visible_nodes,
            stats.quads,
            stats.glyph_runs,
            eng.core.solves,
            (stats.solve_us as f64) / 1000.0,
            (stats.display_list_us as f64) / 1000.0,
            eng.painter.last_dirty_rects(),
            eng.painter.last_scroll_blits(),
            eng.painter.cache_hits(),
        );
        for (i, n) in nodes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let _ = write!(
                s,
                "{{\"id\":{},\"parent\":{},\"kind\":",
                n.id,
                opt_u32_json(n.parent),
            );
            push_json_str(&mut s, n.kind);
            s.push_str(",\"bounds\":");
            match n.bounds {
                Some(b) if b.x.is_finite() && b.y.is_finite() => {
                    let _ = write!(
                        s,
                        "{{\"x\":{},\"y\":{},\"width\":{},\"height\":{}}}",
                        b.x, b.y, b.width, b.height
                    );
                }
                _ => s.push_str("null"),
            }
            let _ = write!(
                s,
                ",\"padding\":{{\"top\":{},\"right\":{},\"bottom\":{},\"left\":{}}},\"margin\":{{\"top\":{},\"right\":{},\"bottom\":{},\"left\":{}}},\"hovered\":{},\"pressed\":{},\"focused\":{},\"spilled\":{},\"text\":",
                n.padding.top,
                n.padding.right,
                n.padding.bottom,
                n.padding.left,
                n.margin.top,
                n.margin.right,
                n.margin.bottom,
                n.margin.left,
                n.hovered,
                n.pressed,
                n.focused,
                n.spilled,
            );
            push_opt_json_str(&mut s, n.text.as_deref());
            s.push('}');
        }
        s.push_str("]}");
        eng.out_buf = s.into_bytes();
        eng.out_buf.len() as u32
    })
    .unwrap_or(0)
}

fn opt_u32_json(v: Option<u32>) -> String {
    match v {
        Some(id) => id.to_string(),
        None => "null".to_owned(),
    }
}

/// Scroll any scrollable ancestors of `id` so its bounds are visible.
/// Returns whether `core.dirty` is set.
#[unsafe(no_mangle)]
pub extern "C" fn core_scroll_into_view(handle: u32, id: u32) -> u32 {
    with_engine(handle, |eng| {
        let nodes = eng.core.inspect_tree();
        let target = nodes.iter().find(|n| n.id == id);
        let Some(mut rect) = target.and_then(|n| n.bounds) else {
            return u32::from(eng.core.dirty);
        };
        let mut cur_parent = target.and_then(|n| n.parent);
        let mut updates: Vec<(u32, f32, f32)> = Vec::new();
        while let Some(pid) = cur_parent {
            let Some(outer) = nodes.iter().find(|n| n.id == pid) else {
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
                let end = start + (frame.width - pad.left - pad.right).max(0.0);
                let near = rect.x + old_sx;
                let far = rect.x + rect.width + old_sx;
                let desired = if far - old_sx > end {
                    far - end
                } else if near - old_sx < start {
                    near - start
                } else {
                    old_sx
                };
                nx = desired.clamp(0.0, reach.width.max(0.0));
            }
            if outer.overflow_y != Overflow::Clip && reach.height > 0.0 {
                let start = frame.y + pad.top;
                let end = start + (frame.height - pad.top - pad.bottom).max(0.0);
                let near = rect.y + old_sy;
                let far = rect.y + rect.height + old_sy;
                let desired = if far - old_sy > end {
                    far - end
                } else if near - old_sy < start {
                    near - start
                } else {
                    old_sy
                };
                ny = desired.clamp(0.0, reach.height.max(0.0));
            }
            if (nx - old_sx).abs() > f32::EPSILON || (ny - old_sy).abs() > f32::EPSILON {
                updates.push((pid, nx, ny));
                rect.x += old_sx - nx;
                rect.y += old_sy - ny;
            }
        }
        for (anc_id, sx, sy) in updates {
            eng.core.set_scroll(anc_id, sx, sy);
        }
        u32::from(eng.core.dirty)
    })
    .unwrap_or(0)
}

/// Serialize the live render-node tree with semantics, states, focus, and
/// layout bounds into `out_buf` as JSON for the web ARIA mirror DOM.
#[unsafe(no_mangle)]
pub extern "C" fn engine_inspect_a11y_json(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        let nodes = eng.core.inspect_tree();
        let focused = eng.core.focused();
        let mut s = String::from("{\"focused\":");
        match focused {
            Some(id) => {
                let _ = write!(s, "{id}");
            }
            None => s.push_str("null"),
        }
        s.push_str(",\"nodes\":[");
        for (i, n) in nodes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            write_a11y_node_json(&mut s, n);
        }
        s.push_str("]}");
        eng.out_buf = s.into_bytes();
        eng.out_buf.len() as u32
    })
    .unwrap_or(0)
}

fn write_a11y_node_json(s: &mut String, n: &RenderNodeInspect) {
    let _ = write!(s, "{{\"id\":{},\"parent\":", n.id);
    match n.parent {
        Some(p) => {
            let _ = write!(s, "{p}");
        }
        None => s.push_str("null"),
    }
    s.push_str(",\"children\":[");
    for (i, cid) in n.children.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(s, "{cid}");
    }
    s.push_str("],\"kind\":");
    push_json_str(s, n.kind);
    s.push_str(",\"bounds\":");
    match n.bounds {
        Some(b)
            if b.x.is_finite()
                && b.y.is_finite()
                && b.width.is_finite()
                && b.height.is_finite() =>
        {
            let _ = write!(
                s,
                "{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}",
                b.x, b.y, b.width, b.height
            );
        }
        _ => s.push_str("null"),
    }
    s.push_str(",\"text\":");
    push_opt_json_str(s, n.text.as_deref());
    let _ = write!(
        s,
        ",\"focusable\":{},\"editable\":{},\"focused\":{},\"role\":",
        n.focusable, n.editable, n.focused
    );
    match &n.semantics {
        Some(sem) => {
            let role_str = match sem.role {
                Role::None => "none",
                r => r.as_aria_str(),
            };
            push_json_str(s, role_str);
            s.push_str(",\"name\":");
            push_opt_json_str(s, sem.name.as_deref());
            s.push_str(",\"description\":");
            push_opt_json_str(s, sem.description.as_deref());
            s.push_str(",\"level\":");
            match sem.level {
                Some(l) => {
                    let _ = write!(s, "{l}");
                }
                None => s.push_str("null"),
            }
            s.push_str(",\"live\":");
            push_json_str(
                s,
                match sem.live {
                    LiveRegion::Off => "off",
                    LiveRegion::Polite => "polite",
                    LiveRegion::Assertive => "assertive",
                },
            );
            s.push_str(",\"valueNow\":");
            push_opt_json_f32(s, sem.value_now);
            s.push_str(",\"valueMin\":");
            push_opt_json_f32(s, sem.value_min);
            s.push_str(",\"valueMax\":");
            push_opt_json_f32(s, sem.value_max);
            s.push_str(",\"valueText\":");
            push_opt_json_str(s, sem.value_text.as_deref());
        }
        None => {
            s.push_str(
                "null,\"name\":null,\"description\":null,\"level\":null,\"live\":\"off\",\"valueNow\":null,\"valueMin\":null,\"valueMax\":null,\"valueText\":null",
            );
        }
    }
    s.push_str(",\"states\":[");
    for (i, state) in n.states.to_names().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        push_json_str(s, state);
    }
    s.push_str("]}");
}

/// Serialize the last frame's display list (quads, glyphs with text content & run id,
/// clips) into `out_buf` as JSON for automated tests and the web demo inspector.
#[unsafe(no_mangle)]
pub extern "C" fn engine_inspect_frame_json(handle: u32) -> u32 {
    with_engine(handle, |eng| {
        let mut s = String::from("{\"commands\":[");
        for (i, cmd) in eng.last_commands.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            match cmd {
                Command::Quad(q) => {
                    let _ = write!(
                        s,
                        "{{\"type\":\"quad\",\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"radius\":{},\"borderWidth\":{},\"opacity\":{}",
                        q.bounds.x,
                        q.bounds.y,
                        q.bounds.width,
                        q.bounds.height,
                        q.corner_radius,
                        q.border_width,
                        q.opacity,
                    );
                    if let Some(bg) = q.background {
                        let _ = write!(
                            s,
                            ",\"bg\":[{},{},{},{}]",
                            bg.r, bg.g, bg.b, bg.a
                        );
                    }
                    s.push('}');
                }
                Command::Glyphs(g) => {
                    let text = eng
                        .text
                        .get(g.run)
                        .map(|r| r.content())
                        .unwrap_or("");
                    let _ = write!(
                        s,
                        "{{\"type\":\"glyphs\",\"run\":{},\"x\":{},\"y\":{},\"text\":",
                        g.run, g.x, g.y
                    );
                    push_json_str(&mut s, text);
                    s.push('}');
                }
                Command::PushClip(c) => {
                    let _ = write!(
                        s,
                        "{{\"type\":\"pushClip\",\"x\":{},\"y\":{},\"w\":{},\"h\":{}}}",
                        c.rect.x, c.rect.y, c.rect.width, c.rect.height
                    );
                }
                Command::PopClip => {
                    s.push_str("{\"type\":\"popClip\"}");
                }
                Command::Vector(v) => {
                    let _ = write!(
                        s,
                        "{{\"type\":\"vector\",\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"layers\":{},\"color\":[{},{},{},{}],\"opacity\":{}}}",
                        v.bounds.x,
                        v.bounds.y,
                        v.bounds.width,
                        v.bounds.height,
                        v.layers.len(),
                        v.color.r,
                        v.color.g,
                        v.color.b,
                        v.color.a,
                        v.opacity
                    );
                }
                Command::Image(im) => {
                    let _ = write!(
                        s,
                        "{{\"type\":\"image\",\"id\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"opacity\":{},\"radius\":{}}}",
                        im.image,
                        im.bounds.x,
                        im.bounds.y,
                        im.bounds.width,
                        im.bounds.height,
                        im.opacity,
                        im.corner_radius
                    );
                }
                Command::Decoration(d) => {
                    let _ = write!(
                        s,
                        "{{\"type\":\"decoration\",\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"borderWidth\":{},\"radius\":{},\"opacity\":{}}}",
                        d.bounds.x,
                        d.bounds.y,
                        d.bounds.width,
                        d.bounds.height,
                        d.border_width,
                        d.corner_radius,
                        d.opacity
                    );
                }
                Command::PushTransform(t) => {
                    let _ = write!(
                        s,
                        "{{\"type\":\"pushTransform\",\"tx\":{},\"ty\":{},\"scale\":{}}}",
                        t.tx, t.ty, t.scale
                    );
                }
                Command::PopTransform => {
                    s.push_str("{\"type\":\"popTransform\"}");
                }
            }
        }
        let _ = write!(
            s,
            "],\"solves\":{},\"dirty\":{},\"nodes\":{}}}",
            eng.core.solves,
            eng.core.dirty,
            eng.core.len()
        );
        eng.out_buf = s.into_bytes();
        eng.out_buf.len() as u32
    })
    .unwrap_or(0)
}
