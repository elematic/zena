//! Wasmtime host adapter for the ZenaFX platform component
//! (`zenafx:platform@0.1.0` over `zenafx:core/render@0.1.0`).
//!
//! Instantiates the compiled Zena platform component in a synchronous
//! `wasmtime::Store` (never parked in `run_concurrent`) and binds its
//! `zenafx:core/render@0.1.0` imports directly to [`RenderCore`] and
//! [`TextEngine`].
//!
//! Designed in `docs/design/zenafx-platform-core.md`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Result, anyhow};
use wasmtime::component::{Component, ComponentType, Instance, Lift, Linker, Lower, TypedFunc};
use wasmtime::{Engine, Store, StoreContextMut};

use super::style::{
    AttributeKind, Condition, Declaration, HostAttribute, PropertyDef, Reach, StyleKey, StyleValue,
    StylesheetDef, WatcherUpdate,
};
use zenafx_render::core::{CoreEvent, RenderCore, RenderOp};
use zenafx_render::events::{
    Delivery, KeyDefault, KeyEvent, Modifiers, Phase, PointerInput, PointerKind, Scope,
};
use zenafx_render::scene::{Binding, BindingValue, NodeDef, TextSelection};
use zenafx_render::text::TextEngine;
use zenafx_render::types::{
    Axis, Color, Command, Corners, Edges, HostEnv, OverlayDismissReason, OverlayTier, Placement,
    RangeDecoration, Rect, RenderNodeMetrics, Size, TextCaret, TextMetrics, TextRange, TextSpan,
};

/// Anchor record on `zenafx:platform/runtime`.
#[derive(Copy, Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct PlatformOverlayAnchor {
    pub node: u32,
    pub target: u32,
    pub placement: Placement,
    #[component(name = "main-offset")]
    pub main_offset: f32,
    #[component(name = "cross-offset")]
    pub cross_offset: f32,
    pub flip: bool,
    pub shift: bool,
}

/// Non-owning node summary shared between `zenafx:platform/runtime` and `zenafx:host/scene`.
#[derive(Clone, Debug, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct PlatformNodeSummary {
    pub id: u32,
    pub mark: String,
    pub kind: String,
    pub focusable: bool,
    #[component(name = "is-text")]
    pub is_text: bool,
}

/// Computed layout and box-model metrics shared between `zenafx:platform/runtime` and `zenafx:host/scene`.
#[derive(Copy, Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct PlatformNodeMetrics {
    pub bounds: Rect,
    #[component(name = "visual-bounds")]
    pub visual_bounds: Rect,
    pub margin: Edges,
    pub padding: Edges,
    #[component(name = "border-widths")]
    pub border_widths: Edges,
    #[component(name = "corner-radii")]
    pub corner_radii: Corners,
    pub axis: Axis,
    pub gap: f32,
    pub scale: f32,
}

/// Overlay specification on `zenafx:platform/runtime`.
#[derive(Copy, Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct PlatformOverlaySpec {
    pub tier: OverlayTier,
    pub anchor: Option<PlatformOverlayAnchor>,
    pub modal: bool,
    #[component(name = "scrim-color")]
    pub scrim_color: Option<Color>,
    #[component(name = "dismiss-on-outside")]
    pub dismiss_on_outside: bool,
    #[component(name = "dismiss-on-escape")]
    pub dismiss_on_escape: bool,
}

/// Dismiss event returned by `take-overlay-dismissals`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct OverlayDismissEvent {
    pub node: u32,
    pub reason: OverlayDismissReason,
}

/// One sparse binding update sent to `node.render`.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct BindingUpdate {
    pub binding: u32,
    pub value: BindingValue,
}

/// One declaration inside an inspected rule or inline declaration list.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift)]
#[component(record)]
pub struct PlatformInspectDecl {
    pub property: String,
    pub value: String,
    #[component(name = "is-default")]
    pub is_default: bool,
}

/// One matched stylesheet rule returned by `platform.inspect-styles`.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift)]
#[component(record)]
pub struct PlatformInspectMatchedRule {
    #[component(name = "stylesheet-id")]
    pub stylesheet_id: u32,
    pub reach: String,
    #[component(name = "rule-index")]
    pub rule_index: u32,
    pub condition: String,
    pub declarations: Vec<PlatformInspectDecl>,
}

/// One resolved property with its override origin returned by `platform.inspect-styles`.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift)]
#[component(record)]
pub struct PlatformInspectProperty {
    pub property: String,
    pub value: String,
    pub origin: String,
    #[component(name = "is-default")]
    pub is_default: bool,
    pub inherits: bool,
}

/// One active flag returned by `platform.inspect-styles`.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift)]
#[component(record)]
pub struct PlatformInspectFlag {
    pub name: String,
    pub value: bool,
}

/// One numeric attribute returned by `platform.inspect-styles`.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift)]
#[component(record)]
pub struct PlatformInspectNumber {
    pub name: String,
    pub value: f32,
}

/// Logical hierarchy, matched rules, resolved properties, and active attributes
/// for a node in `zenafx:platform/runtime`.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift)]
#[component(record)]
pub struct PlatformInspectNodeStyles {
    #[component(name = "logical-id")]
    pub logical_id: u32,
    #[component(name = "render-id")]
    pub render_id: u32,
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
    pub matched_rules: Vec<PlatformInspectMatchedRule>,
    #[component(name = "inline-declarations")]
    pub inline_declarations: Vec<PlatformInspectDecl>,
    #[component(name = "resolved-properties")]
    pub resolved_properties: Vec<PlatformInspectProperty>,
    #[component(name = "active-flags")]
    pub active_flags: Vec<PlatformInspectFlag>,
    pub numbers: Vec<PlatformInspectNumber>,
}

/// A template, the first time it is used (`zenafx:host/scene` and
/// `zenafx:platform/runtime`).
#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct TemplateDef {
    pub id: u32,
    pub nodes: Vec<NodeDef>,
    pub bindings: Vec<Binding>,
}

/// A template reference: either an already-sent ID or a fresh definition.
#[derive(Clone, Debug, PartialEq, ComponentType, Lift, Lower)]
#[component(variant)]
pub enum TemplateRef {
    #[component(name = "known")]
    Known(u32),
    #[component(name = "fresh")]
    Fresh(TemplateDef),
}

mod platform_bundle {
    include!(concat!(env!("OUT_DIR"), "/platform_bundle.rs"));
}

/// Embedded `chrome.wasm` bytes when built with `--features bundled`.
pub(crate) fn bundled_chrome() -> Option<&'static [u8]> {
    platform_bundle::BUNDLED_CHROME
}

const RUNTIME_IFACE: &str = "zenafx:platform/runtime@0.1.0";

/// Host state bound to `zenafx:core/render@0.1.0` inside the platform
/// component's synchronous store.
pub struct CoreHostState {
    pub core: Arc<Mutex<RenderCore>>,
    pub text: Arc<Mutex<TextEngine>>,
}

impl CoreHostState {
    pub fn new() -> Self {
        Self {
            core: Arc::new(Mutex::new(RenderCore::new())),
            text: Arc::new(Mutex::new(TextEngine::new())),
        }
    }
}

impl Default for CoreHostState {
    fn default() -> Self {
        Self::new()
    }
}

/// Bind `zenafx:core/render@0.1.0` on `linker` to [`CoreHostState`].
pub fn add_core_to_linker(linker: &mut Linker<CoreHostState>) -> Result<()> {
    let mut render = linker.instance("zenafx:core/render@0.1.0")?;
    render.func_wrap(
        "apply",
        |caller: StoreContextMut<'_, CoreHostState>, (ops,): (Vec<RenderOp>,)| {
            let core = caller.data().core.clone();
            let text = caller.data().text.clone();
            core.lock()
                .unwrap()
                .apply(&ops, &mut text.lock().unwrap());
            Ok(())
        },
    )?;
    render.func_wrap(
        "selection",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (u32,)| {
            let sel = caller.data().core.lock().unwrap().selection_in(id);
            Ok((sel,))
        },
    )?;
    render.func_wrap(
        "select",
        |caller: StoreContextMut<'_, CoreHostState>, (id, to): (u32, TextSelection)| {
            caller.data().core.lock().unwrap().select(id, to);
            Ok(())
        },
    )?;
    render.func_wrap(
        "set-scroll",
        |caller: StoreContextMut<'_, CoreHostState>, (id, x, y): (u32, f32, f32)| {
            caller.data().core.lock().unwrap().set_scroll(id, x, y);
            Ok(())
        },
    )?;
    render.func_wrap(
        "capture-pointer",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (Option<u32>,)| {
            caller.data().core.lock().unwrap().capture_pointer(id);
            Ok(())
        },
    )?;
    render.func_wrap(
        "focus",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (Option<u32>,)| {
            let mut core = caller.data().core.lock().unwrap();
            let _ = core.focus(id);
            Ok((core.focus_visible(),))
        },
    )?;
    render.func_wrap(
        "bounds",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (u32,)| {
            let b: Option<Rect> = caller.data().core.lock().unwrap().bounds(id);
            Ok((b,))
        },
    )?;
    render.func_wrap(
        "create-image",
        |caller: StoreContextMut<'_, CoreHostState>, (bytes,): (Vec<u8>,)| {
            let res = caller.data().core.lock().unwrap().create_image(&bytes);
            Ok((res,))
        },
    )?;
    render.func_wrap(
        "drop-image",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (u32,)| {
            caller.data().core.lock().unwrap().drop_image(id);
            Ok(())
        },
    )?;
    render.func_wrap(
        "image-size",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (u32,)| {
            let sz: Option<Size> = caller.data().core.lock().unwrap().image_size(id);
            Ok((sz,))
        },
    )?;
    render.func_wrap(
        "text-index-at",
        |caller: StoreContextMut<'_, CoreHostState>, (id, x, y): (u32, f32, f32)| {
            let core = caller.data().core.lock().unwrap();
            let mut text = caller.data().text.lock().unwrap();
            Ok((core.text_index_at(id, x, y, &mut text),))
        },
    )?;
    render.func_wrap(
        "text-caret-rect",
        |caller: StoreContextMut<'_, CoreHostState>, (id, offset): (u32, u32)| {
            let core = caller.data().core.lock().unwrap();
            let mut text = caller.data().text.lock().unwrap();
            Ok((core.text_caret_rect(id, offset, &mut text),))
        },
    )?;
    render.func_wrap(
        "text-range-rects",
        |caller: StoreContextMut<'_, CoreHostState>, (id, start, end): (u32, u32, u32)| {
            let core = caller.data().core.lock().unwrap();
            let mut text = caller.data().text.lock().unwrap();
            Ok((core.text_range_rects(id, start, end, &mut text),))
        },
    )?;
    render.func_wrap(
        "text-move-line",
        |caller: StoreContextMut<'_, CoreHostState>,
         (id, offset, delta, preferred_x): (u32, u32, i32, Option<f32>)| {
            let core = caller.data().core.lock().unwrap();
            let mut text = caller.data().text.lock().unwrap();
            Ok((core.text_move_line(id, offset, delta, preferred_x, &mut text),))
        },
    )?;
    render.func_wrap(
        "text-word-bounds",
        |caller: StoreContextMut<'_, CoreHostState>, (id, offset): (u32, u32)| {
            let core = caller.data().core.lock().unwrap();
            let text = caller.data().text.lock().unwrap();
            Ok((core.text_word_bounds(id, offset, &text),))
        },
    )?;
    render.func_wrap(
        "get-node-metrics",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (u32,)| {
            let mut core = caller.data().core.lock().unwrap();
            if core.is_dirty() {
                let mut text = caller.data().text.lock().unwrap();
                core.ensure_layout(&mut text);
            }
            let metrics: Option<RenderNodeMetrics> = core.node_metrics(id);
            Ok((metrics,))
        },
    )?;
    render.func_wrap(
        "get-text-metrics",
        |caller: StoreContextMut<'_, CoreHostState>, (id,): (u32,)| {
            let mut core = caller.data().core.lock().unwrap();
            let mut text = caller.data().text.lock().unwrap();
            if core.is_dirty() {
                core.ensure_layout(&mut text);
            }
            let metrics: Option<TextMetrics> = core.text_metrics(id, &text);
            Ok((metrics,))
        },
    )?;
    Ok(())
}

/// Platform component counters returned by `take-platform-stats`.
#[derive(Copy, Clone, Debug, Default, ComponentType, Lift, Lower)]
#[component(record)]
pub struct PlatformStats {
    #[component(name = "style-nodes-visited")]
    pub style_nodes_visited: u32,
    pub stylesheets: u32,
    #[component(name = "logical-nodes")]
    pub logical_nodes: u32,
    pub listeners: u32,
    pub watchers: u32,
}

/// A live instance of the ZenaFX platform component running synchronously over
/// [`RenderCore`].
pub struct PlatformRuntime {
    store: Store<CoreHostState>,
    core: Arc<Mutex<RenderCore>>,
    text: Arc<Mutex<TextEngine>>,
    f_root: TypedFunc<(), (u32,)>,
    f_create_node: TypedFunc<(), (u32,)>,
    f_drop_node: TypedFunc<(u32,), (bool,)>,
    f_render: TypedFunc<(u32, TemplateRef, Vec<BindingUpdate>), ()>,
    f_content: TypedFunc<(u32, u32, u32), (Option<Vec<u32>>,)>,
    f_set_slot: TypedFunc<(u32, u32, Vec<u32>), (bool,)>,
    f_take_ended: TypedFunc<(), (Vec<u32>,)>,
    f_listen_pointer: TypedFunc<(u32, u32, u32, PointerKind, Scope, Phase), (bool,)>,
    f_listen_keys: TypedFunc<(u32, u32, u32, Phase), (bool,)>,
    f_unlisten: TypedFunc<(u32,), ()>,
    f_selection: TypedFunc<(u32, u32), (Option<TextSelection>,)>,
    f_select: TypedFunc<(u32, u32, TextSelection), (bool,)>,
    f_set_scroll: TypedFunc<(u32, u32, f32, f32), (bool,)>,
    f_focus: TypedFunc<(u32, u32), (bool,)>,
    f_blur: TypedFunc<(), ()>,
    f_on_core_events: TypedFunc<(Vec<CoreEvent>,), (bool,)>,
    f_route_pointer:
        TypedFunc<(PointerKind, Option<u32>, f32, f32, u8, Modifiers, u8, bool), (Vec<Delivery>,)>,
    f_route_key: TypedFunc<(Option<u32>,), (Vec<u32>,)>,
    f_capture_target: TypedFunc<(u32,), (Option<u32>,)>,
    // Style engine exports
    f_define_property: TypedFunc<(PropertyDef,), (u32,)>,
    f_define_attribute: TypedFunc<(AttributeKind,), (u32,)>,
    f_define_stylesheet: TypedFunc<(StylesheetDef,), ()>,
    f_attach_stylesheet: TypedFunc<(u32, u32, u32, Reach), (bool,)>,
    f_detach_stylesheet: TypedFunc<(u32, u32, u32), (bool,)>,
    f_set_flag: TypedFunc<(u32, u32, u32, bool), (bool,)>,
    f_set_state: TypedFunc<(u32, u32, HostAttribute, bool), (bool,)>,
    f_set_number: TypedFunc<(u32, u32, u32, Option<f32>), (bool,)>,
    f_set_declarations: TypedFunc<(u32, u32, Vec<Declaration>), (bool,)>,
    f_set_scope_owner: TypedFunc<(u32, u32), (bool,)>,
    f_resolved_property: TypedFunc<(u32, u32, StyleKey), (Option<StyleValue>,)>,
    f_watch_condition: TypedFunc<(u32, u32, u32, Vec<Condition>, u32), (Option<bool>,)>,
    f_watch_property: TypedFunc<(u32, u32, u32, StyleKey), (Option<StyleValue>,)>,
    f_unwatch: TypedFunc<(u32,), ()>,
    f_take_watcher_updates: TypedFunc<(), (Vec<WatcherUpdate>,)>,
    // Vector/Image/Overlay/Text extensions
    f_create_image: TypedFunc<(Vec<u8>,), (std::result::Result<u32, String>,)>,
    f_drop_image: TypedFunc<(u32,), ()>,
    f_image_size: TypedFunc<(u32,), (Option<Size>,)>,
    f_show_overlay: TypedFunc<(u32, PlatformOverlaySpec), (bool,)>,
    f_hide_overlay: TypedFunc<(u32,), (bool,)>,
    f_take_overlay_dismissals: TypedFunc<(), (Vec<OverlayDismissEvent>,)>,
    f_set_text_spans: TypedFunc<(u32, u32, Vec<TextSpan>), (bool,)>,
    f_set_text_decorations: TypedFunc<(u32, u32, Vec<RangeDecoration>), (bool,)>,
    f_set_text_carets: TypedFunc<(u32, u32, Vec<TextCaret>), (bool,)>,
    f_text_index_at: TypedFunc<(u32, u32, f32, f32), (u32,)>,
    f_text_caret_rect: TypedFunc<(u32, u32, u32), (Option<Rect>,)>,
    f_text_range_rects: TypedFunc<(u32, u32, u32, u32), (Vec<Rect>,)>,
    f_text_move_line: TypedFunc<(u32, u32, u32, i32, Option<f32>), (u32,)>,
    f_text_word_bounds: TypedFunc<(u32, u32, u32), (TextRange,)>,
    f_inspect_styles: TypedFunc<(u32, bool), (Option<PlatformInspectNodeStyles>,)>,
    f_logical_id_for_render: TypedFunc<(u32,), (Option<u32>,)>,
    f_set_forced_states: TypedFunc<(u32, u32, Option<bool>, Option<bool>, Option<bool>, bool), (bool,)>,
    f_set_mark: TypedFunc<(u32, u32, String), (bool,)>,
    f_resolve_logical: TypedFunc<(u32, u32), (Option<u32>,)>,
    f_logical_children: TypedFunc<(u32,), (Vec<PlatformNodeSummary>,)>,
    f_find_logical_nodes: TypedFunc<(u32, Option<String>), (Vec<PlatformNodeSummary>,)>,
    f_logical_node_metrics: TypedFunc<(u32, Option<u32>), (Option<PlatformNodeMetrics>,)>,
    f_logical_text_metrics: TypedFunc<(u32,), (Option<TextMetrics>,)>,
    f_take_platform_stats: Option<TypedFunc<(), (PlatformStats,)>>,
    last_style_us: u64,
    pointer_style_us: u64,
    draw_style_us: u64,
    wit_calls_frame: u32,
}

fn export_func<Params, Results>(
    instance: &Instance,
    store: &mut Store<CoreHostState>,
    iface: &wasmtime::component::ComponentExportIndex,
    name: &str,
) -> Result<TypedFunc<Params, Results>>
where
    Params: wasmtime::component::ComponentNamedList + wasmtime::component::Lower,
    Results: wasmtime::component::ComponentNamedList + wasmtime::component::Lift,
{
    let idx = instance
        .get_export_index(&mut *store, Some(iface), name)
        .ok_or_else(|| anyhow!("platform component exports no `{name}` on {RUNTIME_IFACE}"))?;
    instance
        .get_typed_func::<Params, Results>(&mut *store, &idx)
        .map_err(|e| anyhow!("platform export `{name}` has unexpected signature: {e:?}"))
}

/// Resolves `packages/zenafx` from `ZENA_ROOT` if set, otherwise for the
/// checkout that holds the running binary (so a cached `zfx` binary restored
/// into another git worktree or invoked from an external repo loads that
/// worktree's `out/platform.wasm` and `out/chrome.wasm`), falling back to
/// `CARGO_MANIFEST_DIR` when run from outside a checkout.
pub fn repo_package_dir() -> PathBuf {
    if let Ok(root) = std::env::var("ZENA_ROOT")
        && !root.is_empty()
    {
        let pkg = PathBuf::from(&root).join("packages/zenafx");
        if pkg.join("Cargo.toml").is_file() {
            return std::fs::canonicalize(&pkg).unwrap_or(pkg);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let canonical = std::fs::canonicalize(&exe).unwrap_or(exe);
        if let Some(root) = canonical
            .ancestors()
            .skip(1)
            .find(|dir| dir.join("packages/zenafx/Cargo.toml").is_file())
        {
            return root.join("packages/zenafx");
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

impl PlatformRuntime {
    /// Load the default platform component: `ZENAFX_PLATFORM_WASM` if set,
    /// otherwise the bundled bytes (with `--features bundled`), otherwise
    /// `packages/zenafx/out/platform.wasm` in the repository.
    pub fn load_default(engine: &Engine) -> Result<Self> {
        if let Ok(path) = std::env::var("ZENAFX_PLATFORM_WASM") {
            return Self::load(engine, Path::new(&path));
        }
        if let Some(bytes) = platform_bundle::BUNDLED_PLATFORM {
            return Self::from_bytes(engine, bytes);
        }
        let repo_wasm = repo_package_dir().join("out/platform.wasm");
        Self::load(engine, &repo_wasm)
    }

    /// Load and instantiate the compiled platform component at `path`.
    pub fn load(engine: &Engine, path: &Path) -> Result<Self> {
        let component = super::load_component_cached(engine, path).map_err(|e| {
            anyhow!(
                "could not load platform component from {}: {e:?}",
                path.display()
            )
        })?;
        Self::from_component(engine, &component)
    }

    /// Instantiate the platform component from precompiled bytes.
    pub fn from_bytes(engine: &Engine, bytes: &[u8]) -> Result<Self> {
        let component = Component::from_binary(engine, bytes)
            .map_err(|e| anyhow!("could not compile platform component bytes: {e:?}"))?;
        Self::from_component(engine, &component)
    }

    /// Instantiate a compiled [`Component`] over a fresh [`RenderCore`].
    pub fn from_component(engine: &Engine, component: &Component) -> Result<Self> {
        let mut linker = Linker::new(engine);
        add_core_to_linker(&mut linker)?;

        let state = CoreHostState::new();
        let core = state.core.clone();
        let text = state.text.clone();
        let mut store = Store::new(engine, state);
        let _ = zena_runtime::engine::reserve_gc_heap_or(&mut store, 16);

        let instance = linker
            .instantiate(&mut store, component)
            .map_err(|e| anyhow!("could not instantiate platform component: {e:?}"))?;

        let iface = instance
            .get_export_index(&mut store, None, RUNTIME_IFACE)
            .ok_or_else(|| anyhow!("platform component does not export {RUNTIME_IFACE}"))?;

        let f_root = export_func(&instance, &mut store, &iface, "root")?;
        let f_create_node = export_func(&instance, &mut store, &iface, "create-node")?;
        let f_drop_node = export_func(&instance, &mut store, &iface, "drop-node")?;
        let f_render = export_func(&instance, &mut store, &iface, "render")?;
        let f_content = export_func(&instance, &mut store, &iface, "content")?;
        let f_set_slot = export_func(&instance, &mut store, &iface, "set-slot")?;
        let f_take_ended = export_func(&instance, &mut store, &iface, "take-ended-listeners")?;
        let f_listen_pointer = export_func(&instance, &mut store, &iface, "listen-pointer")?;
        let f_listen_keys = export_func(&instance, &mut store, &iface, "listen-keys")?;
        let f_unlisten = export_func(&instance, &mut store, &iface, "unlisten")?;
        let f_selection = export_func(&instance, &mut store, &iface, "selection")?;
        let f_select = export_func(&instance, &mut store, &iface, "select")?;
        let f_set_scroll = export_func(&instance, &mut store, &iface, "set-scroll")?;
        let f_focus = export_func(&instance, &mut store, &iface, "focus")?;
        let f_blur = export_func(&instance, &mut store, &iface, "blur")?;
        let f_on_core_events = export_func(&instance, &mut store, &iface, "on-core-events")?;
        let f_route_pointer = export_func(&instance, &mut store, &iface, "route-pointer")?;
        let f_route_key = export_func(&instance, &mut store, &iface, "route-key")?;
        let f_capture_target = export_func(&instance, &mut store, &iface, "capture-target")?;
        let f_define_property = export_func(&instance, &mut store, &iface, "define-property")?;
        let f_define_attribute = export_func(&instance, &mut store, &iface, "define-attribute")?;
        let f_define_stylesheet = export_func(&instance, &mut store, &iface, "define-stylesheet")?;
        let f_attach_stylesheet = export_func(&instance, &mut store, &iface, "attach-stylesheet")?;
        let f_detach_stylesheet = export_func(&instance, &mut store, &iface, "detach-stylesheet")?;
        let f_set_flag = export_func(&instance, &mut store, &iface, "set-flag")?;
        let f_set_state = export_func(&instance, &mut store, &iface, "set-state")?;
        let f_set_number = export_func(&instance, &mut store, &iface, "set-number")?;
        let f_set_declarations = export_func(&instance, &mut store, &iface, "set-declarations")?;
        let f_set_scope_owner = export_func(&instance, &mut store, &iface, "set-scope-owner")?;
        let f_resolved_property = export_func(&instance, &mut store, &iface, "resolved-property")?;
        let f_watch_condition = export_func(&instance, &mut store, &iface, "watch-condition")?;
        let f_watch_property = export_func(&instance, &mut store, &iface, "watch-property")?;
        let f_unwatch = export_func(&instance, &mut store, &iface, "unwatch")?;
        let f_take_watcher_updates =
            export_func(&instance, &mut store, &iface, "take-watcher-updates")?;
        let f_create_image = export_func(&instance, &mut store, &iface, "create-image")?;
        let f_drop_image = export_func(&instance, &mut store, &iface, "drop-image")?;
        let f_image_size = export_func(&instance, &mut store, &iface, "image-size")?;
        let f_show_overlay = export_func(&instance, &mut store, &iface, "show-overlay")?;
        let f_hide_overlay = export_func(&instance, &mut store, &iface, "hide-overlay")?;
        let f_take_overlay_dismissals =
            export_func(&instance, &mut store, &iface, "take-overlay-dismissals")?;
        let f_set_text_spans = export_func(&instance, &mut store, &iface, "set-text-spans")?;
        let f_set_text_decorations =
            export_func(&instance, &mut store, &iface, "set-text-decorations")?;
        let f_set_text_carets = export_func(&instance, &mut store, &iface, "set-text-carets")?;
        let f_text_index_at = export_func(&instance, &mut store, &iface, "text-index-at")?;
        let f_text_caret_rect = export_func(&instance, &mut store, &iface, "text-caret-rect")?;
        let f_text_range_rects = export_func(&instance, &mut store, &iface, "text-range-rects")?;
        let f_text_move_line = export_func(&instance, &mut store, &iface, "text-move-line")?;
        let f_text_word_bounds = export_func(&instance, &mut store, &iface, "text-word-bounds")?;
        let f_inspect_styles = export_func(&instance, &mut store, &iface, "inspect-styles")?;
        let f_logical_id_for_render =
            export_func(&instance, &mut store, &iface, "logical-id-for-render")?;
        let f_set_forced_states =
            export_func(&instance, &mut store, &iface, "set-forced-states")?;
        let f_set_mark = export_func(&instance, &mut store, &iface, "set-mark")?;
        let f_resolve_logical = export_func(&instance, &mut store, &iface, "resolve-logical")?;
        let f_logical_children = export_func(&instance, &mut store, &iface, "logical-children")?;
        let f_find_logical_nodes =
            export_func(&instance, &mut store, &iface, "find-logical-nodes")?;
        let f_logical_node_metrics =
            export_func(&instance, &mut store, &iface, "logical-node-metrics")?;
        let f_logical_text_metrics =
            export_func(&instance, &mut store, &iface, "logical-text-metrics")?;
        let f_take_platform_stats = export_func(&instance, &mut store, &iface, "take-platform-stats").ok();

        let mut rt = Self {
            store,
            core,
            text,
            f_root,
            f_create_node,
            f_drop_node,
            f_render,
            f_content,
            f_set_slot,
            f_take_ended,
            f_listen_pointer,
            f_listen_keys,
            f_unlisten,
            f_selection,
            f_select,
            f_set_scroll,
            f_focus,
            f_blur,
            f_on_core_events,
            f_route_pointer,
            f_route_key,
            f_capture_target,
            f_define_property,
            f_define_attribute,
            f_define_stylesheet,
            f_attach_stylesheet,
            f_detach_stylesheet,
            f_set_flag,
            f_set_state,
            f_set_number,
            f_set_declarations,
            f_set_scope_owner,
            f_resolved_property,
            f_watch_condition,
            f_watch_property,
            f_unwatch,
            f_take_watcher_updates,
            f_create_image,
            f_drop_image,
            f_image_size,
            f_show_overlay,
            f_hide_overlay,
            f_take_overlay_dismissals,
            f_set_text_spans,
            f_set_text_decorations,
            f_set_text_carets,
            f_text_index_at,
            f_text_caret_rect,
            f_text_range_rects,
            f_text_move_line,
            f_text_word_bounds,
            f_inspect_styles,
            f_logical_id_for_render,
            f_set_forced_states,
            f_set_mark,
            f_resolve_logical,
            f_logical_children,
            f_find_logical_nodes,
            f_logical_node_metrics,
            f_logical_text_metrics,
            f_take_platform_stats,
            last_style_us: 0,
            pointer_style_us: 0,
            draw_style_us: 0,
            wit_calls_frame: 0,
        };
        let initial_env = rt.core.lock().unwrap().env();
        let _ = rt.on_core_events(vec![CoreEvent::EnvChanged(initial_env)]);
        Ok(rt)
    }

    pub fn core(&self) -> &Arc<Mutex<RenderCore>> {
        &self.core
    }

    pub fn text(&self) -> &Arc<Mutex<TextEngine>> {
        &self.text
    }

    pub fn root(&mut self) -> Result<u32> {
        let (id,) = self.f_root.call(&mut self.store, ())?;
        Ok(id)
    }

    pub fn create_node(&mut self) -> Result<u32> {
        let (id,) = self.f_create_node.call(&mut self.store, ())?;
        Ok(id)
    }

    pub fn drop_node(&mut self, id: u32) -> Result<bool> {
        let (changed,) = self.f_drop_node.call(&mut self.store, (id,))?;
        Ok(changed)
    }

    pub fn render(
        &mut self,
        id: u32,
        template: TemplateRef,
        updates: Vec<BindingUpdate>,
    ) -> Result<()> {
        let t0 = Instant::now();
        self.f_render.call(&mut self.store, (id, template, updates))?;
        self.last_style_us = self.last_style_us.saturating_add(t0.elapsed().as_micros() as u64);
        Ok(())
    }

    pub fn content(&mut self, id: u32, slot: u32, count: u32) -> Result<Option<Vec<u32>>> {
        let (kids,) = self.f_content.call(&mut self.store, (id, slot, count))?;
        Ok(kids)
    }

    pub fn set_slot(&mut self, id: u32, slot: u32, children: Vec<u32>) -> Result<bool> {
        let (ok,) = self.f_set_slot.call(&mut self.store, (id, slot, children))?;
        Ok(ok)
    }

    pub fn take_ended_listeners(&mut self) -> Result<Vec<u32>> {
        let (ended,) = self.f_take_ended.call(&mut self.store, ())?;
        Ok(ended)
    }

    pub fn listen_pointer(
        &mut self,
        id: u32,
        target: u32,
        listener_id: u32,
        kind: PointerKind,
        scope: Scope,
        phase: Phase,
    ) -> Result<bool> {
        let (ok,) = self.f_listen_pointer.call(
            &mut self.store,
            (id, target, listener_id, kind, scope, phase),
        )?;
        Ok(ok)
    }

    pub fn listen_keys(
        &mut self,
        id: u32,
        target: u32,
        listener_id: u32,
        phase: Phase,
    ) -> Result<bool> {
        let (ok,) = self
            .f_listen_keys
            .call(&mut self.store, (id, target, listener_id, phase))?;
        Ok(ok)
    }

    pub fn unlisten(&mut self, listener_id: u32) -> Result<()> {
        self.f_unlisten.call(&mut self.store, (listener_id,))?;
        Ok(())
    }

    pub fn selection(&mut self, id: u32, target: u32) -> Result<Option<TextSelection>> {
        let (sel,) = self.f_selection.call(&mut self.store, (id, target))?;
        Ok(sel)
    }

    pub fn select(&mut self, id: u32, target: u32, to: TextSelection) -> Result<bool> {
        let (ok,) = self.f_select.call(&mut self.store, (id, target, to))?;
        Ok(ok)
    }

    pub fn set_scroll(&mut self, id: u32, target: u32, x: f32, y: f32) -> Result<bool> {
        let (ok,) = self.f_set_scroll.call(&mut self.store, (id, target, x, y))?;
        Ok(ok)
    }

    pub fn focus(&mut self, id: u32, target: u32) -> Result<bool> {
        let (ok,) = self.f_focus.call(&mut self.store, (id, target))?;
        Ok(ok)
    }

    pub fn blur(&mut self) -> Result<()> {
        self.f_blur.call(&mut self.store, ())?;
        Ok(())
    }

    pub fn set_env(&mut self, env: HostEnv) -> Result<bool> {
        let events = self.core.lock().unwrap().set_env(env);
        self.on_core_events(events)
    }

    pub fn set_modifiers(&mut self, modifiers: Modifiers) {
        self.core.lock().unwrap().set_modifiers(modifiers);
    }

    pub fn on_core_events(&mut self, events: Vec<CoreEvent>) -> Result<bool> {
        if events.is_empty() {
            return Ok(false);
        }
        let (changed,) = self.f_on_core_events.call(&mut self.store, (events,))?;
        Ok(changed)
    }

    pub fn capture_target(&mut self, listener_id: u32) -> Result<Option<u32>> {
        let (rid,) = self.f_capture_target.call(&mut self.store, (listener_id,))?;
        Ok(rid)
    }

    // ------------------------------------------------------------------------
    // Style Engine API (`docs/design/zenafx-styles.md`)
    // ------------------------------------------------------------------------

    pub fn define_property(&mut self, def: PropertyDef) -> Result<u32> {
        let (id,) = self.f_define_property.call(&mut self.store, (def,))?;
        Ok(id)
    }

    pub fn define_attribute(&mut self, kind: AttributeKind) -> Result<u32> {
        let (id,) = self.f_define_attribute.call(&mut self.store, (kind,))?;
        Ok(id)
    }

    pub fn define_stylesheet(&mut self, def: StylesheetDef) -> Result<()> {
        self.f_define_stylesheet.call(&mut self.store, (def,))?;
        Ok(())
    }

    pub fn attach_stylesheet(
        &mut self,
        node: u32,
        target: u32,
        stylesheet: u32,
        reach: Reach,
    ) -> Result<bool> {
        let (ok,) = self
            .f_attach_stylesheet
            .call(&mut self.store, (node, target, stylesheet, reach))?;
        Ok(ok)
    }

    pub fn detach_stylesheet(&mut self, node: u32, target: u32, stylesheet: u32) -> Result<bool> {
        let (ok,) = self
            .f_detach_stylesheet
            .call(&mut self.store, (node, target, stylesheet))?;
        Ok(ok)
    }

    pub fn set_flag(&mut self, node: u32, target: u32, key: u32, value: bool) -> Result<bool> {
        let (ok,) = self
            .f_set_flag
            .call(&mut self.store, (node, target, key, value))?;
        Ok(ok)
    }

    pub fn set_state(
        &mut self,
        node: u32,
        target: u32,
        state: HostAttribute,
        value: bool,
    ) -> Result<bool> {
        let (ok,) = self
            .f_set_state
            .call(&mut self.store, (node, target, state, value))?;
        Ok(ok)
    }

    pub fn set_number(
        &mut self,
        node: u32,
        target: u32,
        key: u32,
        value: Option<f32>,
    ) -> Result<bool> {
        let (ok,) = self
            .f_set_number
            .call(&mut self.store, (node, target, key, value))?;
        Ok(ok)
    }

    pub fn set_declarations(
        &mut self,
        node: u32,
        target: u32,
        decls: Vec<Declaration>,
    ) -> Result<bool> {
        let (ok,) = self
            .f_set_declarations
            .call(&mut self.store, (node, target, decls))?;
        Ok(ok)
    }

    pub fn set_scope_owner(&mut self, node: u32, owner: u32) -> Result<bool> {
        let (ok,) = self.f_set_scope_owner.call(&mut self.store, (node, owner))?;
        Ok(ok)
    }

    pub fn resolved_property(
        &mut self,
        node: u32,
        target: u32,
        key: StyleKey,
    ) -> Result<Option<StyleValue>> {
        let (val,) = self
            .f_resolved_property
            .call(&mut self.store, (node, target, key))?;
        Ok(val)
    }

    pub fn watch_condition(
        &mut self,
        node: u32,
        target: u32,
        watcher_id: u32,
        conditions: Vec<Condition>,
        root: u32,
    ) -> Result<Option<bool>> {
        let (holds,) = self
            .f_watch_condition
            .call(&mut self.store, (node, target, watcher_id, conditions, root))?;
        Ok(holds)
    }

    pub fn watch_property(
        &mut self,
        node: u32,
        target: u32,
        watcher_id: u32,
        key: StyleKey,
    ) -> Result<Option<StyleValue>> {
        let (val,) = self
            .f_watch_property
            .call(&mut self.store, (node, target, watcher_id, key))?;
        Ok(val)
    }

    pub fn unwatch(&mut self, watcher_id: u32) -> Result<()> {
        self.f_unwatch.call(&mut self.store, (watcher_id,))?;
        Ok(())
    }

    pub fn take_watcher_updates(&mut self) -> Result<Vec<WatcherUpdate>> {
        let (updates,) = self.f_take_watcher_updates.call(&mut self.store, ())?;
        Ok(updates)
    }

    pub fn create_image(&mut self, bytes: Vec<u8>) -> Result<std::result::Result<u32, String>> {
        let (res,) = self.f_create_image.call(&mut self.store, (bytes,))?;
        Ok(res)
    }

    pub fn drop_image(&mut self, id: u32) -> Result<()> {
        self.f_drop_image.call(&mut self.store, (id,))?;
        Ok(())
    }

    pub fn image_size(&mut self, id: u32) -> Result<Option<Size>> {
        let (sz,) = self.f_image_size.call(&mut self.store, (id,))?;
        Ok(sz)
    }

    pub fn show_overlay(&mut self, id: u32, spec: PlatformOverlaySpec) -> Result<bool> {
        let (ok,) = self.f_show_overlay.call(&mut self.store, (id, spec))?;
        Ok(ok)
    }

    pub fn hide_overlay(&mut self, id: u32) -> Result<bool> {
        let (ok,) = self.f_hide_overlay.call(&mut self.store, (id,))?;
        Ok(ok)
    }

    pub fn take_overlay_dismissals(&mut self) -> Result<Vec<OverlayDismissEvent>> {
        let (events,) = self.f_take_overlay_dismissals.call(&mut self.store, ())?;
        Ok(events)
    }

    pub fn set_text_spans(&mut self, id: u32, target: u32, spans: Vec<TextSpan>) -> Result<bool> {
        let (ok,) = self.f_set_text_spans.call(&mut self.store, (id, target, spans))?;
        Ok(ok)
    }

    pub fn set_text_decorations(
        &mut self,
        id: u32,
        target: u32,
        decorations: Vec<RangeDecoration>,
    ) -> Result<bool> {
        let (ok,) = self
            .f_set_text_decorations
            .call(&mut self.store, (id, target, decorations))?;
        Ok(ok)
    }

    pub fn set_text_carets(&mut self, id: u32, target: u32, carets: Vec<TextCaret>) -> Result<bool> {
        let (ok,) = self
            .f_set_text_carets
            .call(&mut self.store, (id, target, carets))?;
        Ok(ok)
    }

    pub fn text_index_at(&mut self, id: u32, target: u32, x: f32, y: f32) -> Result<u32> {
        let (idx,) = self.f_text_index_at.call(&mut self.store, (id, target, x, y))?;
        Ok(idx)
    }

    pub fn text_caret_rect(&mut self, id: u32, target: u32, offset: u32) -> Result<Option<Rect>> {
        let (rect,) = self
            .f_text_caret_rect
            .call(&mut self.store, (id, target, offset))?;
        Ok(rect)
    }

    pub fn text_range_rects(
        &mut self,
        id: u32,
        target: u32,
        start: u32,
        end: u32,
    ) -> Result<Vec<Rect>> {
        let (rects,) = self
            .f_text_range_rects
            .call(&mut self.store, (id, target, start, end))?;
        Ok(rects)
    }

    pub fn text_move_line(
        &mut self,
        id: u32,
        target: u32,
        offset: u32,
        delta: i32,
        preferred_x: Option<f32>,
    ) -> Result<u32> {
        let (idx,) = self
            .f_text_move_line
            .call(&mut self.store, (id, target, offset, delta, preferred_x))?;
        Ok(idx)
    }

    pub fn text_word_bounds(&mut self, id: u32, target: u32, offset: u32) -> Result<TextRange> {
        let (range,) = self
            .f_text_word_bounds
            .call(&mut self.store, (id, target, offset))?;
        Ok(range)
    }

    pub fn inspect_styles(
        &mut self,
        id: u32,
        by_logical: bool,
    ) -> Result<Option<PlatformInspectNodeStyles>> {
        let (res,) = self.f_inspect_styles.call(&mut self.store, (id, by_logical))?;
        Ok(res)
    }

    pub fn logical_id_for_render(&mut self, render_id: u32) -> Result<Option<u32>> {
        let (res,) = self
            .f_logical_id_for_render
            .call(&mut self.store, (render_id,))?;
        Ok(res)
    }

    pub fn set_forced_states(
        &mut self,
        node: u32,
        target: u32,
        hovered: Option<bool>,
        pressed: Option<bool>,
        focused: Option<bool>,
        subtree: bool,
    ) -> Result<bool> {
        let (ok,) = self
            .f_set_forced_states
            .call(&mut self.store, (node, target, hovered, pressed, focused, subtree))?;
        Ok(ok)
    }

    pub fn set_mark(&mut self, node: u32, target: u32, mark: String) -> Result<bool> {
        let (ok,) = self.f_set_mark.call(&mut self.store, (node, target, mark))?;
        Ok(ok)
    }

    pub fn resolve_logical(&mut self, node: u32, target: u32) -> Result<Option<u32>> {
        let (id,) = self.f_resolve_logical.call(&mut self.store, (node, target))?;
        Ok(id)
    }

    pub fn logical_children(&mut self, id: u32) -> Result<Vec<PlatformNodeSummary>> {
        let (list,) = self.f_logical_children.call(&mut self.store, (id,))?;
        Ok(list)
    }

    pub fn find_logical_nodes(
        &mut self,
        root: u32,
        mark: Option<String>,
    ) -> Result<Vec<PlatformNodeSummary>> {
        let (list,) = self
            .f_find_logical_nodes
            .call(&mut self.store, (root, mark))?;
        Ok(list)
    }

    pub fn logical_node_metrics(
        &mut self,
        id: u32,
        relative_to: Option<u32>,
    ) -> Result<Option<PlatformNodeMetrics>> {
        let (metrics,) = self
            .f_logical_node_metrics
            .call(&mut self.store, (id, relative_to))?;
        Ok(metrics)
    }

    pub fn logical_text_metrics(&mut self, id: u32) -> Result<Option<TextMetrics>> {
        let (metrics,) = self.f_logical_text_metrics.call(&mut self.store, (id,))?;
        Ok(metrics)
    }

    pub fn last_style_us(&self) -> u64 {
        self.last_style_us
    }

    pub fn take_style_us(&mut self) -> u64 {
        std::mem::take(&mut self.last_style_us)
    }

    pub fn take_pointer_style_us(&mut self) -> u64 {
        std::mem::take(&mut self.pointer_style_us)
    }

    pub fn take_draw_style_us(&mut self) -> u64 {
        std::mem::take(&mut self.draw_style_us)
    }

    pub fn take_wit_calls_frame(&mut self) -> u32 {
        std::mem::take(&mut self.wit_calls_frame)
    }

    pub fn platform_gc_heap_bytes(&self) -> u64 {
        self.store.gc_heap_capacity() as u64
    }

    pub fn take_platform_stats(&mut self) -> PlatformStats {
        if let Some(ref f) = self.f_take_platform_stats {
            match f.call(&mut self.store, ()) {
                Ok((stats,)) => return stats,
                Err(e) => log::warn!("platform take-platform-stats failed: {e:?}"),
            }
        }
        PlatformStats::default()
    }

    /// Solve and draw one frame in [`RenderCore`], flushing any watched core
    /// events into the platform component and returning explicit scroll-blit
    /// hints plus any `enter`/`leave` deliveries owed because layout moved
    /// nodes under a stationary pointer.
    pub fn draw_with_owed(
        &mut self,
        available: Size,
    ) -> Result<(
        Vec<Command>,
        Vec<zenafx_render::paint::ScrollBlit>,
        Vec<Option<u32>>,
        Vec<Delivery>,
    )> {
        let (mut cmds, mut scroll_blits, mut cmd_scrollers, events, draw_hover, pos) = {
            let mut core = self.core.lock().unwrap();
            let mut text = self.text.lock().unwrap();
            let cmds = core.draw(available, &mut text);
            let scroll_blits = core.take_scroll_blits();
            let cmd_scrollers = core.take_cmd_scrollers();
            let events = core.take_events();
            let draw_hover = core.take_draw_hover();
            let pos = core.pointer_pos();
            (cmds, scroll_blits, cmd_scrollers, events, draw_hover, pos)
        };
        if !events.is_empty() {
            let t0 = Instant::now();
            self.wit_calls_frame = self.wit_calls_frame.saturating_add(1);
            let restyled = self.on_core_events(events)?;
            let us = t0.elapsed().as_micros() as u64;
            self.last_style_us = self.last_style_us.saturating_add(us);
            self.draw_style_us = self.draw_style_us.saturating_add(us);
            if restyled {
                let mut core = self.core.lock().unwrap();
                let mut text = self.text.lock().unwrap();
                cmds = core.draw(available, &mut text);
                cmd_scrollers = core.take_cmd_scrollers();
                if core.last_draw_stats().did_solve {
                    scroll_blits.clear();
                } else {
                    let extra = core.take_scroll_blits();
                    if !extra.is_empty() {
                        scroll_blits = extra;
                    }
                }
                let _ = core.take_events();
            }
        }
        let owed = match draw_hover {
            Some(under) => {
                let mods = self.core.lock().unwrap().modifiers();
                self.wit_calls_frame = self.wit_calls_frame.saturating_add(1);
                let (deliveries,) = self.f_route_pointer.call(
                    &mut self.store,
                    (PointerKind::Enter, under, pos.0, pos.1, 0, mods, 0, false),
                )?;
                deliveries
            }
            None => Vec::new(),
        };
        Ok((cmds, scroll_blits, cmd_scrollers, owed))
    }

    /// Solve and draw one frame in [`RenderCore`], discarding owed deliveries.
    pub fn draw(&mut self, available: Size) -> Result<Vec<Command>> {
        let (cmds, _, _, _) = self.draw_with_owed(available)?;
        Ok(cmds)
    }

    /// Process a pointer input through [`RenderCore`], forward watched state
    /// changes to `on-core-events`, and route logical listener deliveries.
    pub fn pointer(&mut self, input: PointerInput) -> Result<(Vec<Delivery>, bool)> {
        let (outcome, was_captured, pos) = {
            let mut core = self.core.lock().unwrap();
            let text = self.text.lock().unwrap();
            let was_captured = core.captured().is_some();
            let outcome = core.pointer(input, &text);
            let pos = core.pointer_pos();
            (outcome, was_captured, pos)
        };
        let restyled = if !outcome.events.is_empty() {
            let t0 = Instant::now();
            self.wit_calls_frame = self.wit_calls_frame.saturating_add(1);
            let r = self.on_core_events(outcome.events)?;
            let us = t0.elapsed().as_micros() as u64;
            self.last_style_us = self.last_style_us.saturating_add(us);
            self.pointer_style_us = self.pointer_style_us.saturating_add(us);
            r
        } else {
            false
        };
        let (kind, x, y, button) = match input {
            PointerInput::Moved { x, y } => (PointerKind::Move, x, y, 0),
            PointerInput::Button {
                x,
                y,
                button,
                down: true,
            } => (PointerKind::Down, x, y, button),
            PointerInput::Button {
                x,
                y,
                button,
                down: false,
            } => (PointerKind::Up, x, y, button),
            PointerInput::Wheel { .. } => return Ok((Vec::new(), outcome.needs_redraw || restyled)),
            PointerInput::Left => (PointerKind::Leave, 0.0, 0.0, 0),
            PointerInput::Cancel => (PointerKind::Cancel, pos.0, pos.1, 0),
        };
        self.wit_calls_frame = self.wit_calls_frame.saturating_add(1);
        let (deliveries,) = self.f_route_pointer.call(
            &mut self.store,
            (
                kind,
                outcome.target,
                x,
                y,
                button,
                outcome.modifiers,
                outcome.click_count,
                was_captured,
            ),
        )?;
        Ok((deliveries, outcome.needs_redraw || restyled))
    }

    /// Route a synthetic pointer event directly to a target render node ID.
    pub fn route_pointer_to(
        &mut self,
        kind: PointerKind,
        target: Option<u32>,
        x: f32,
        y: f32,
        button: u8,
        click_count: u8,
    ) -> Result<Vec<Delivery>> {
        self.route_pointer_with_capture(kind, target, x, y, button, click_count, false)
    }

    /// Route a synthetic pointer event directly to a target render node ID with
    /// explicit `captured` scope matching.
    pub fn route_pointer_with_capture(
        &mut self,
        kind: PointerKind,
        target: Option<u32>,
        x: f32,
        y: f32,
        button: u8,
        click_count: u8,
        captured: bool,
    ) -> Result<Vec<Delivery>> {
        let mods = self.core.lock().unwrap().modifiers();
        let (deliveries,) = self.f_route_pointer.call(
            &mut self.store,
            (kind, target, x, y, button, mods, click_count, captured),
        )?;
        Ok(deliveries)
    }

    /// Capture the pointer for the node owning `listener_id`, restoring any
    /// text selection started by the press and restyling if needed.
    ///
    /// Returns `(needs_redraw, captured)`. When `captured` is `false`, the
    /// pointer button was already released before the listener replied.
    pub fn capture_listener(&mut self, listener_id: u32) -> Result<(bool, bool)> {
        let target = self.capture_target(listener_id)?;
        let (captured, events) = {
            let mut core = self.core.lock().unwrap();
            let captured = core.capture_pointer(target);
            (captured, core.take_events())
        };
        let restyled = self.on_core_events(events)?;
        let dirty = self.core.lock().unwrap().dirty;
        Ok((restyled || dirty, captured))
    }

    /// Perform the native default action for a key whose default was not
    /// prevented by any listener. Returns whether a redraw is owed.
    pub fn act_on_key(&mut self, event: &KeyEvent) -> Result<bool> {
        match event.default_action() {
            KeyDefault::None => Ok(false),
            KeyDefault::MoveFocus { backwards } => {
                let events = self.core.lock().unwrap().move_focus(backwards);
                let restyled = self.on_core_events(events)?;
                let dirty = self.core.lock().unwrap().dirty;
                Ok(restyled || dirty)
            }
            KeyDefault::SelectAll => {
                let mut core = self.core.lock().unwrap();
                core.select_all_text();
                Ok(core.dirty)
            }
        }
    }

    /// Route a keyboard event across the logical focus path.
    pub fn route_key(&mut self, event: &KeyEvent) -> Result<Vec<u32>> {
        let (events, focused) = {
            let mut core = self.core.lock().unwrap();
            core.notice_key(event);
            (core.take_events(), core.focused())
        };
        if !events.is_empty() {
            let _ = self.on_core_events(events)?;
        }
        let (listeners,) = self.f_route_key.call(&mut self.store, (focused,))?;
        Ok(listeners)
    }
}
