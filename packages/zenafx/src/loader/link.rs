//! Binding a component's `zenafx:host` imports to the host primitives.
//!
//! The loader defines every import itself rather than handing wasmtime a
//! generated `add_to_linker`, because "Runtime linking and import interposition"
//! in `docs/design/zenafx-ui.md`
//! wants each instance's imports decided per instance: a component gets the
//! interfaces the policy grants it and no others.

use anyhow::{Context as _, Result};
use wasmtime::{Engine, StoreContextMut};
use wasmtime::component::{Linker, Resource, ResourceType, StreamReader};
use wasmtime_wasi::{FsPerms, WasiCtxBuilder, WasiCtxView, WasiView};
use zena_runtime::component::ComponentState;
use zena_runtime::{DirMapping, Grant};

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use super::devtools::{DevToolsDockMode, DevToolsHost};
use super::embed::{ChannelState, EmbedHost, EmbeddedApps, add_channel_to_linker, add_embed_to_linker};
use super::http::ScopedHttpHooks;
use super::listeners::{DeliveryRecord, HostReply, KeyDeliveryRecord, Listeners, Replies};
use super::platform::{
    BindingUpdate, PlatformNodeMetrics, PlatformNodeSummary, PlatformOverlayAnchor,
    PlatformOverlaySpec, PlatformRuntime, TemplateRef,
};
use super::pty::{PtySessions, add_pty_to_linker};
use super::style::{
    AttributeKind, Condition, Declaration, HostAttribute, PropertyDef, Reach, StyleKey,
    StylesheetDef, Watchers,
};
use crate::ui::events::{Phase, PointerKind, Scope};
use crate::ui::scene::TextSelection;
use crate::ui::surface::Wake;
use crate::ui::text::TextEngine;
use zenafx_render::types::{
    Color, OverlayTier, Placement, RangeDecoration, Rect, Size, TextCaret, TextMetrics, TextRange,
    TextSpan,
};

#[derive(Copy, Clone, Debug, PartialEq, wasmtime::component::ComponentType, wasmtime::component::Lift)]
#[component(record)]
struct HostOverlayAnchor {
    target: u32,
    placement: Placement,
    #[component(name = "main-offset")]
    main_offset: f32,
    #[component(name = "cross-offset")]
    cross_offset: f32,
    flip: bool,
    shift: bool,
}

#[derive(Copy, Clone, Debug, PartialEq, wasmtime::component::ComponentType, wasmtime::component::Lift)]
#[component(record)]
struct HostOverlaySpec {
    tier: OverlayTier,
    anchor: Option<HostOverlayAnchor>,
    modal: bool,
    #[component(name = "scrim-color")]
    scrim_color: Option<Color>,
    #[component(name = "dismiss-on-outside")]
    dismiss_on_outside: bool,
    #[component(name = "dismiss-on-escape")]
    dismiss_on_escape: bool,
}

/// What a `node` handle names.
///
/// A host resource's representation is a `u32` the host chooses, and the scene
/// id is already one, so the id *is* the representation and there is no table
/// to keep beside the tree. Nothing hangs off this type — it exists to give
/// `ResourceType::host` something to name, so that a `node` handle cannot be
/// confused with a handle of some other resource.
///
/// Two handles can therefore share a representation: a parent that asks for the
/// same slot twice gets two owned handles onto one node. That is sound here
/// because dropping a handle is not structural — see `resource node` in
/// `wit/zenafx.wit` — so the destructor has nothing to do and running it twice
/// does nothing twice.
pub struct HostNode;

/// Host capability backing `zenafx:host/browser@0.1.0`, granted only to the
/// privileged browser chrome component.
pub trait BrowserHost: Send + Sync {
    /// The initial component location passed on launch, or empty if none.
    fn initial_location(&self) -> String;

    /// Load the application component at `location` and mount its root into
    /// `viewport`, replacing any previously running application component.
    fn navigate(&self, viewport: u32, location: &str) -> std::result::Result<String, String>;
}

/// Non-UI capabilities granted to a ZenaFX application component.
///
/// Ordinary ZenaFX components run with [`Capabilities::default`]: they get the
/// UI host primitives (`zenafx:host/{events,scene,style}`), `wasi:clocks`,
/// `wasi:random`, `wasi:cli` (with empty env/stdin and inherited stdout/stderr),
/// and `zena:host/stack-trace`. Host filesystem access (`wasi:filesystem`) and
/// child component execution (`zena:wasm/*`, `zena:host/wasm`) are bound only
/// when explicitly granted here.
#[derive(Debug, Clone, Default)]
pub struct Capabilities {
    /// Allow launching child `.wasm` components via `zena:wasm/*` and
    /// `zena:host/wasm`, including hosting virtual filesystems via
    /// `zena:wasm/vfs`.
    pub allow_wasm: bool,
    /// Allow spawning native OS pseudoterminal (PTY) sessions via
    /// `zenafx:host/pty@0.1.0`.
    pub allow_pty: bool,
    /// Host directories to pre-open for the component (`HOST` or `HOST::GUEST`).
    pub dirs: Vec<DirMapping>,
    /// Allowlisted hosts (`host` or `host:port`) that top-level apps may
    /// contact over `wasi:http/client@0.3.0`. Empty by default (fail-closed);
    /// never granted to embedded micro-apps mounted via `zenafx:host/embed`.
    pub allowed_http_hosts: Vec<String>,
    /// Arguments exposed via `wasi:cli/environment.get-arguments`.
    pub args: Vec<String>,
    /// Compile child components with debug (no-inlining) settings.
    pub debug: bool,
}

/// Build the [`ComponentState`] backing WASI 0.3 and `zena:wasm` for one
/// ZenaFX component instance.
pub fn build_component_state(
    engine: &Engine,
    capabilities: &Capabilities,
) -> Result<ComponentState> {
    let mut wasi = WasiCtxBuilder::new();
    wasi.inherit_stdout().inherit_stderr();
    if !capabilities.args.is_empty() {
        wasi.args(&capabilities.args);
    }
    let mut path_map: zena_runtime::PathMap = Vec::new();
    for mapping in &capabilities.dirs {
        let host = std::fs::canonicalize(&mapping.host)
            .with_context(|| format!("--dir {}: no such directory", mapping.host))?;
        wasi.preopened_dir(&host, &mapping.guest, FsPerms::ReadWrite)?;
        path_map.push((mapping.guest.clone(), host));
    }
    let grant = if capabilities.allow_wasm {
        Some(Grant {
            path_map,
            debug: capabilities.debug,
            spawn: true,
            extensions: false,
        })
    } else {
        None
    };
    Ok(ComponentState::new(engine, wasi.build(), grant))
}

/// What a ZenaFX window's host functions read and write.
///
/// The tree and the text engine sit behind locks rather than inside the
/// store, because an async entry's task holds `&mut Store` for as long as it
/// is parked: a frame could not read the scene out of the store while the
/// component waits on a timer. Holding them here lets the window draw from
/// the same tree the guest is writing.
pub struct UiHostState {
    pub text: Arc<Mutex<TextEngine>>,
    /// The Zena platform component running synchronously over [`RenderCore`].
    pub platform: Arc<Mutex<PlatformRuntime>>,
    /// Unique per-component-instance identifier used to namespace guest-chosen
    /// template and stylesheet IDs across components sharing one platform.
    pub instance_id: u32,
    /// Logical node ID returned by `zenafx:host/scene.root()` for this
    /// component instance.
    pub root_node: u32,
    /// Optional browser navigation host, bound only for the browser chrome
    /// component.
    pub browser: Option<Arc<dyn BrowserHost>>,
    /// Optional DevTools inspection host, bound only for `devtools.wasm` and
    /// in-process `zfx --test` suites.
    pub devtools: Option<Arc<dyn DevToolsHost>>,
    /// Multi-slot iframe embedder host (`zenafx:host/embed@0.1.0`), attached by
    /// default to every ZenaFX component (root and embedded children).
    pub embed: Option<Arc<dyn EmbedHost>>,
    /// Optional bidirectional channel state, bound only inside embedded
    /// micro-apps mounted via `zenafx:host/embed`.
    pub channel: Option<Arc<ChannelState>>,
    /// Optional memory limits applied to embedded component stores.
    pub store_limits: Option<wasmtime::StoreLimits>,
    /// Live OS PTY sessions owned by this component store.
    pub pty_sessions: PtySessions,
    /// Live embedded micro-app handles owned by this component store.
    pub embedded_apps: EmbeddedApps,
    /// How many times any component has written the tree (`render`,
    /// `content`, or `set-slot`).
    pub writes: Arc<AtomicU32>,
    /// Every entry into components since the scene was created. A
    /// retained tree should leave this at one while the window resizes.
    /// Shared for the same reason the scene is: the store it lives in is
    /// held by the entry's task.
    pub guest_entries: Arc<AtomicU32>,
    /// Set by the component's `ready`, which is how it says the tree it has
    /// built is worth drawing. The loader waits for it rather than for the
    /// entry call, which for a component that keeps working never returns.
    pub ready: Arc<AtomicBool>,
    /// How to ask the window for a frame, once there is a window to ask. The
    /// component writes the tree from its own thread, at a time of its own
    /// choosing, so a write is what tells the window a frame is owed.
    pub wake: Arc<Mutex<Option<Wake>>>,
    /// The host's end of each stream `node.listen-pointer` handed out.
    pub listeners: Listeners,
    /// Active condition and property watcher streams (`zenafx:host/style`).
    pub watchers: Watchers,
    /// The replies the component holds and has not answered with yet.
    pub replies: Replies,
    /// Most recently observed Wasmtime GC heap capacity (bytes) of this app store.
    pub app_gc_heap_bytes: Arc<AtomicU64>,
    /// Per-frame counter of guest -> host WIT calls.
    pub wit_calls_frame: Arc<AtomicU32>,
    /// Embedded `zena-runtime` store state backing WASI 0.3 (`cli`, `clocks`,
    /// `filesystem`, `random`) and, when granted, `zena:wasm/*` /
    /// `zena:host/wasm`.
    pub runtime: ComponentState,
    /// Fail-closed, host-allowlisted `wasi:http/client@0.3.0` hooks (bound only
    /// for top-level apps; never linked for embedded micro-apps).
    pub http_hooks: ScopedHttpHooks,
}

impl WasiView for UiHostState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        self.runtime.ctx()
    }
}

impl wasmtime_wasi_http::WasiHttpView for UiHostState {
    fn http(&mut self) -> wasmtime_wasi_http::WasiHttpCtxView<'_> {
        wasmtime_wasi_http::WasiHttpCtxView {
            ctx: &mut self.runtime.http,
            table: &mut self.runtime.table,
            hooks: &mut self.http_hooks,
        }
    }
}

impl UiHostState {
    pub fn new(engine: &Engine, mut platform: PlatformRuntime) -> Result<Self> {
        let root_node = platform.root()?;
        let text = platform.text().clone();
        let runtime = build_component_state(engine, &Capabilities::default())?;
        Ok(Self {
            text,
            platform: Arc::new(Mutex::new(platform)),
            instance_id: 1,
            root_node,
            browser: None,
            devtools: None,
            embed: None,
            channel: None,
            store_limits: None,
            pty_sessions: PtySessions::default(),
            embedded_apps: EmbeddedApps::default(),
            writes: Arc::new(AtomicU32::new(0)),
            guest_entries: Arc::new(AtomicU32::new(0)),
            ready: Arc::new(AtomicBool::new(false)),
            wake: Arc::new(Mutex::new(None)),
            listeners: Listeners::default(),
            watchers: Watchers::default(),
            replies: Replies::default(),
            app_gc_heap_bytes: Arc::new(AtomicU64::new(0)),
            wit_calls_frame: Arc::new(AtomicU32::new(0)),
            runtime,
            http_hooks: ScopedHttpHooks::deny_all(),
        })
    }

    /// Create per-component host state sharing an existing platform runtime,
    /// listener registry, watcher registry, and wake hook.
    #[allow(clippy::too_many_arguments)]
    pub fn from_shared(
        text: Arc<Mutex<TextEngine>>,
        platform: Arc<Mutex<PlatformRuntime>>,
        instance_id: u32,
        root_node: u32,
        browser: Option<Arc<dyn BrowserHost>>,
        writes: Arc<AtomicU32>,
        guest_entries: Arc<AtomicU32>,
        wake: Arc<Mutex<Option<Wake>>>,
        listeners: Listeners,
        watchers: Watchers,
        runtime: ComponentState,
    ) -> Self {
        Self {
            text,
            platform,
            instance_id,
            root_node,
            browser,
            devtools: None,
            embed: None,
            channel: None,
            store_limits: None,
            pty_sessions: PtySessions::default(),
            embedded_apps: EmbeddedApps::default(),
            writes,
            guest_entries,
            ready: Arc::new(AtomicBool::new(false)),
            wake,
            listeners,
            watchers,
            replies: Replies::default(),
            app_gc_heap_bytes: Arc::new(AtomicU64::new(0)),
            wit_calls_frame: Arc::new(AtomicU32::new(0)),
            runtime,
            http_hooks: ScopedHttpHooks::deny_all(),
        }
    }

    /// Configure the fail-closed `wasi:http/client@0.3.0` host allowlist.
    pub fn with_allowed_http_hosts(mut self, allowed_hosts: &[String]) -> Self {
        self.http_hooks = ScopedHttpHooks::new(allowed_hosts);
        self
    }

    /// Attach shared per-frame observability counters.
    pub fn with_perf_counters(
        mut self,
        app_gc_heap_bytes: Arc<AtomicU64>,
        wit_calls_frame: Arc<AtomicU32>,
    ) -> Self {
        self.app_gc_heap_bytes = app_gc_heap_bytes;
        self.wit_calls_frame = wit_calls_frame;
        self
    }

    /// Attach a [`DevToolsHost`] capability to this host state.
    pub fn with_devtools(mut self, host: Arc<dyn DevToolsHost>) -> Self {
        self.devtools = Some(host);
        self
    }

    /// Attach an [`EmbedHost`] capability to this host state.
    pub fn with_embed(mut self, host: Arc<dyn EmbedHost>) -> Self {
        self.embed = Some(host);
        self
    }

    /// Attach a [`ChannelState`] to this host state (for embedded micro-apps).
    pub fn with_channel(mut self, channel: Arc<ChannelState>) -> Self {
        self.channel = Some(channel);
        self
    }

    /// Attach per-store memory limits (used for embedded child components).
    pub fn with_store_limits(mut self, limits: wasmtime::StoreLimits) -> Self {
        self.store_limits = Some(limits);
        self
    }

    /// Namespace a guest-chosen template or stylesheet ID by this component
    /// instance so multiple components sharing one platform cannot collide.
    fn scoped_id(&self, local_id: u32) -> u32 {
        (self.instance_id << 16) | (local_id & 0xffff)
    }

    /// What follows from the component having written the tree: the streams
    /// of listeners whose nodes the write dropped are ended, watcher updates
    /// are delivered, and the window is asked for a frame, if there is a window.
    fn changed(&self) {
        self.wit_calls_frame.fetch_add(1, Ordering::Relaxed);
        let (ended, updates, dismissals) = {
            let mut rt = self.platform.lock().unwrap();
            let ended = rt.take_ended_listeners().unwrap_or_default();
            let updates = rt.take_watcher_updates().unwrap_or_default();
            let dismissals = rt.take_overlay_dismissals().unwrap_or_default();
            (ended, updates, dismissals)
        };
        self.listeners.end(&ended);
        self.watchers.flush(updates);
        self.watchers.flush_overlays(dismissals);
        if let Some(wake) = self.wake.lock().unwrap().as_ref() {
            wake();
        }
    }
}

/// Define `zenafx:host/{text,layout,scene}` on `linker`.
///
/// No interface here hands the host a display list or pixels. A component
/// changes what is on screen by changing its nodes, and rasterizing and
/// presenting stay inside the host's graphics engine.
///
/// `zenafx:ui/{style,geometry}` are imported too — a component that names
/// `text-style` imports the interface that declares it — but they carry only
/// types, so they need an instance and no functions.
pub fn add_host_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    linker.instance("zenafx:ui/style@0.1.0")?;
    linker.instance("zenafx:ui/geometry@0.1.0")?;

    let mut events = linker.instance("zenafx:host/events@0.1.0")?;
    // Dropping a reply is the answer to the event it came with.
    events.resource(
        "reply",
        ResourceType::host::<HostReply>(),
        |mut store, reply| {
            store.data_mut().replies.answer(reply);
            Ok(())
        },
    )?;
    events.func_wrap(
        "[method]reply.stop-propagation",
        |mut caller: StoreContextMut<'_, UiHostState>, (reply,): (Resource<HostReply>,)| {
            caller.data_mut().replies.stop_propagation(reply.rep());
            Ok(())
        },
    )?;
    events.func_wrap(
        "[method]reply.prevent-default",
        |mut caller: StoreContextMut<'_, UiHostState>, (reply,): (Resource<HostReply>,)| {
            caller.data_mut().replies.prevent_default(reply.rep());
            Ok(())
        },
    )?;
    events.func_wrap(
        "[method]reply.capture",
        |mut caller: StoreContextMut<'_, UiHostState>, (reply,): (Resource<HostReply>,)| {
            caller.data_mut().replies.capture(reply.rep());
            Ok(())
        },
    )?;

    wasmtime_wasi::p3::clocks::add_to_linker(linker)?;
    wasmtime_wasi::p3::random::add_to_linker(linker)?;
    wasmtime_wasi::p3::cli::add_to_linker(linker)?;
    zena_runtime::component::add_stack_trace_to_linker(linker)?;

    let mut scene = linker.instance("zenafx:host/scene@0.1.0")?;

    // Slot-owned nodes (`root`, `content`) belong to their parent's interior,
    // so dropping a handle to one is a no-op. Detached nodes created with
    // `create-node` are owned by their handle and freed here, except a
    // component's own `root_node` (which may be a viewport node owned by an
    // enclosing host such as the browser chrome).
    scene.resource(
        "node",
        ResourceType::host::<HostNode>(),
        |mut store, rep| {
            let data = store.data_mut();
            if rep == data.root_node {
                return Ok(());
            }
            let dropped = data
                .platform
                .lock()
                .unwrap()
                .drop_node(rep)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if dropped {
                data.changed();
            }
            Ok(())
        },
    )?;

    scene.func_wrap(
        "root",
        |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let id = caller.data().root_node;
            Ok((Resource::<HostNode>::new_own(id),))
        },
    )?;
    scene.func_wrap(
        "create-node",
        |mut caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let id = caller
                .data_mut()
                .platform
                .lock()
                .unwrap()
                .create_node()
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((Resource::<HostNode>::new_own(id),))
        },
    )?;
    scene.func_wrap(
        "[method]node.render",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, template, updates): (Resource<HostNode>, TemplateRef, Vec<BindingUpdate>)| {
            let data = caller.data_mut();
            let template = match template {
                TemplateRef::Known(id) => TemplateRef::Known(data.scoped_id(id)),
                TemplateRef::Fresh(mut def) => {
                    def.id = data.scoped_id(def.id);
                    TemplateRef::Fresh(def)
                }
            };
            data.platform
                .lock()
                .unwrap()
                .render(node.rep(), template, updates)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            data.writes.fetch_add(1, Ordering::Relaxed);
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.content",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, slot, count): (Resource<HostNode>, u32, u32)| {
            let data = caller.data_mut();
            let children = data
                .platform
                .lock()
                .unwrap()
                .content(node.rep(), slot, count)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            data.writes.fetch_add(1, Ordering::Relaxed);
            data.changed();
            match children {
                Some(ids) => Ok((ids
                    .into_iter()
                    .map(Resource::<HostNode>::new_own)
                    .collect::<Vec<_>>(),)),
                None => Err(wasmtime::Error::msg(format!("a node has no slot {slot}"))),
            }
        },
    )?;
    scene.func_wrap(
        "[method]node.set-slot",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, slot, children): (Resource<HostNode>, u32, Vec<Resource<HostNode>>)| {
            let data = caller.data_mut();
            let ids: Vec<u32> = children.iter().map(Resource::rep).collect();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_slot(node.rep(), slot, ids)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if !ok {
                return Err(wasmtime::Error::msg(format!(
                    "could not set slot {slot} on node"
                )));
            }
            data.writes.fetch_add(1, Ordering::Relaxed);
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.listen-pointer",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, kind, scope, phase): (
            Resource<HostNode>,
            u32,
            PointerKind,
            Scope,
            Phase,
        )| {
            let data = caller.data_mut();
            let platform = data.platform.clone();
            let (id, stream) = data.listeners.open::<DeliveryRecord>(platform.clone());
            let ok = platform
                .lock()
                .unwrap()
                .listen_pointer(node.rep(), target, id, kind, scope, phase)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if !ok {
                return Err(wasmtime::Error::msg(format!(
                    "a node shows no template with a position {target} to listen at"
                )));
            }
            Ok((StreamReader::new(&mut caller, stream)?,))
        },
    )?;
    scene.func_wrap(
        "[method]node.listen-keys",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, phase): (Resource<HostNode>, u32, Phase)| {
            let data = caller.data_mut();
            let platform = data.platform.clone();
            let (id, stream) = data.listeners.open::<KeyDeliveryRecord>(platform.clone());
            let ok = platform
                .lock()
                .unwrap()
                .listen_keys(node.rep(), target, id, phase)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if !ok {
                return Err(wasmtime::Error::msg(format!(
                    "a node shows no template with a position {target} to listen at"
                )));
            }
            Ok((StreamReader::new(&mut caller, stream)?,))
        },
    )?;
    scene.func_wrap(
        "[method]node.selection",
        |caller: StoreContextMut<'_, UiHostState>, (node, target): (Resource<HostNode>, u32)| {
            let sel = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .selection(node.rep(), target)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((sel,))
        },
    )?;
    scene.func_wrap(
        "[method]node.select",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, to): (Resource<HostNode>, u32, TextSelection)| {
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .select(node.rep(), target, to)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if !ok {
                return Err(wasmtime::Error::msg(format!(
                    "a node shows no template with text at position {target} to select in"
                )));
            }
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.set-scroll",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, x, y): (Resource<HostNode>, u32, f32, f32)| {
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_scroll(node.rep(), target, x, y)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if !ok {
                return Err(wasmtime::Error::msg(format!(
                    "a node shows no template position {target} to scroll"
                )));
            }
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.focus",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target): (Resource<HostNode>, u32)| {
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .focus(node.rep(), target)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    scene.func_wrap(
        "blur",
        |mut caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let data = caller.data_mut();
            data.platform
                .lock()
                .unwrap()
                .blur()
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "create-image",
        |caller: StoreContextMut<'_, UiHostState>, (bytes,): (Vec<u8>,)| {
            let res = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .create_image(bytes)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((res,))
        },
    )?;
    scene.func_wrap(
        "drop-image",
        |mut caller: StoreContextMut<'_, UiHostState>, (id,): (u32,)| {
            let data = caller.data_mut();
            data.platform
                .lock()
                .unwrap()
                .drop_image(id)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "image-size",
        |caller: StoreContextMut<'_, UiHostState>, (id,): (u32,)| {
            let sz: Option<Size> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .image_size(id)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((sz,))
        },
    )?;
    scene.func_wrap(
        "[method]node.show-overlay",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, anchor_node, spec): (
            Resource<HostNode>,
            Option<Resource<HostNode>>,
            HostOverlaySpec,
        )| {
            let platform_spec = PlatformOverlaySpec {
                tier: spec.tier,
                anchor: spec.anchor.map(|a| PlatformOverlayAnchor {
                    node: anchor_node.as_ref().map_or(node.rep(), |an| an.rep()),
                    target: a.target,
                    placement: a.placement,
                    main_offset: a.main_offset,
                    cross_offset: a.cross_offset,
                    flip: a.flip,
                    shift: a.shift,
                }),
                modal: spec.modal,
                scrim_color: spec.scrim_color,
                dismiss_on_outside: spec.dismiss_on_outside,
                dismiss_on_escape: spec.dismiss_on_escape,
            };
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .show_overlay(node.rep(), platform_spec)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if !ok {
                return Err(wasmtime::Error::msg(
                    "show-overlay failed: invalid overlay node or anchor target",
                ));
            }
            let stream = data
                .watchers
                .open_overlay(node.rep(), data.platform.clone());
            data.changed();
            Ok((StreamReader::new(&mut caller, stream)?,))
        },
    )?;
    scene.func_wrap(
        "[method]node.hide-overlay",
        |mut caller: StoreContextMut<'_, UiHostState>, (node,): (Resource<HostNode>,)| {
            let data = caller.data_mut();
            data.watchers.close_overlay(node.rep());
            let _ = data
                .platform
                .lock()
                .unwrap()
                .hide_overlay(node.rep())
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            data.changed();
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.set-text-spans",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, spans): (Resource<HostNode>, u32, Vec<TextSpan>)| {
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_text_spans(node.rep(), target, spans)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.set-text-decorations",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, decorations): (Resource<HostNode>, u32, Vec<RangeDecoration>)| {
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_text_decorations(node.rep(), target, decorations)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.set-text-carets",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, carets): (Resource<HostNode>, u32, Vec<TextCaret>)| {
            let data = caller.data_mut();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_text_carets(node.rep(), target, carets)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.text-index-at",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, x, y): (Resource<HostNode>, u32, f32, f32)| {
            let idx = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .text_index_at(node.rep(), target, x, y)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((idx,))
        },
    )?;
    scene.func_wrap(
        "[method]node.text-caret-rect",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, offset): (Resource<HostNode>, u32, u32)| {
            let rect: Option<Rect> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .text_caret_rect(node.rep(), target, offset)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((rect,))
        },
    )?;
    scene.func_wrap(
        "[method]node.text-range-rects",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, start, end): (Resource<HostNode>, u32, u32, u32)| {
            let rects: Vec<Rect> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .text_range_rects(node.rep(), target, start, end)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((rects,))
        },
    )?;
    scene.func_wrap(
        "[method]node.text-move-line",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, offset, delta, preferred_x): (
            Resource<HostNode>,
            u32,
            u32,
            i32,
            Option<f32>,
        )| {
            let idx = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .text_move_line(node.rep(), target, offset, delta, preferred_x)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((idx,))
        },
    )?;
    scene.func_wrap(
        "[method]node.text-word-bounds",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, offset): (Resource<HostNode>, u32, u32)| {
            let range: TextRange = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .text_word_bounds(node.rep(), target, offset)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((range,))
        },
    )?;
    scene.func_wrap(
        "[method]node.set-mark",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, mark): (Resource<HostNode>, u32, String)| {
            caller
                .data()
                .platform
                .lock()
                .unwrap()
                .set_mark(node.rep(), target, mark)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok(())
        },
    )?;
    scene.func_wrap(
        "[method]node.logical-id",
        |caller: StoreContextMut<'_, UiHostState>, (node, target): (Resource<HostNode>, u32)| {
            let id: Option<u32> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .resolve_logical(node.rep(), target)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((id,))
        },
    )?;
    scene.func_wrap(
        "node-children",
        |caller: StoreContextMut<'_, UiHostState>, (id,): (u32,)| {
            let list: Vec<PlatformNodeSummary> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .logical_children(id)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((list,))
        },
    )?;
    scene.func_wrap(
        "find-nodes",
        |caller: StoreContextMut<'_, UiHostState>, (root, mark): (u32, Option<String>)| {
            let list: Vec<PlatformNodeSummary> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .find_logical_nodes(root, mark)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((list,))
        },
    )?;
    scene.func_wrap(
        "get-node-metrics",
        |caller: StoreContextMut<'_, UiHostState>, (id, relative_to): (u32, Option<u32>)| {
            let metrics: Option<PlatformNodeMetrics> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .logical_node_metrics(id, relative_to)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((metrics,))
        },
    )?;
    scene.func_wrap(
        "get-text-metrics",
        |caller: StoreContextMut<'_, UiHostState>, (id,): (u32,)| {
            let metrics: Option<TextMetrics> = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .logical_text_metrics(id)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((metrics,))
        },
    )?;
    scene.func_wrap(
        "ready",
        |mut caller: StoreContextMut<'_, UiHostState>, (): ()| {
            caller.data_mut().ready.store(true, Ordering::Release);
            caller.data().changed();
            Ok(())
        },
    )?;

    let mut style = linker.instance("zenafx:host/style@0.1.0")?;
    style.func_wrap(
        "define-property",
        |caller: StoreContextMut<'_, UiHostState>, (def,): (PropertyDef,)| {
            let id = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .define_property(def)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((id,))
        },
    )?;
    style.func_wrap(
        "define-attribute",
        |caller: StoreContextMut<'_, UiHostState>, (kind,): (AttributeKind,)| {
            let id = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .define_attribute(kind)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((id,))
        },
    )?;
    style.func_wrap(
        "define-stylesheet",
        |caller: StoreContextMut<'_, UiHostState>, (mut def,): (StylesheetDef,)| {
            let data = caller.data();
            def.id = data.scoped_id(def.id);
            data.platform
                .lock()
                .unwrap()
                .define_stylesheet(def)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            data.changed();
            Ok(())
        },
    )?;
    style.func_wrap(
        "attach-stylesheet",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, sheet, reach): (Resource<HostNode>, u32, u32, Reach)| {
            let data = caller.data();
            let sheet = data.scoped_id(sheet);
            let ok = data
                .platform
                .lock()
                .unwrap()
                .attach_stylesheet(node.rep(), target, sheet, reach)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "detach-stylesheet",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, sheet): (Resource<HostNode>, u32, u32)| {
            let data = caller.data();
            let sheet = data.scoped_id(sheet);
            let ok = data
                .platform
                .lock()
                .unwrap()
                .detach_stylesheet(node.rep(), target, sheet)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "set-flag",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, key, value): (Resource<HostNode>, u32, u32, bool)| {
            let data = caller.data();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_flag(node.rep(), target, key, value)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.writes.fetch_add(1, Ordering::Relaxed);
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "set-state",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, state, value): (Resource<HostNode>, u32, HostAttribute, bool)| {
            let data = caller.data();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_state(node.rep(), target, state, value)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.writes.fetch_add(1, Ordering::Relaxed);
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "set-forced-states",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, hovered, pressed, focused, subtree): (
            Resource<HostNode>,
            u32,
            Option<bool>,
            Option<bool>,
            Option<bool>,
            bool,
        )| {
            let data = caller.data();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_forced_states(node.rep(), target, hovered, pressed, focused, subtree)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.writes.fetch_add(1, Ordering::Relaxed);
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "set-number",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, key, value): (Resource<HostNode>, u32, u32, Option<f32>)| {
            let data = caller.data();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_number(node.rep(), target, key, value)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.writes.fetch_add(1, Ordering::Relaxed);
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "set-declarations",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, decls): (Resource<HostNode>, u32, Vec<Declaration>)| {
            let data = caller.data();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_declarations(node.rep(), target, decls)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.writes.fetch_add(1, Ordering::Relaxed);
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "set-scope-owner",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, owner): (Resource<HostNode>, Resource<HostNode>)| {
            let data = caller.data();
            let ok = data
                .platform
                .lock()
                .unwrap()
                .set_scope_owner(node.rep(), owner.rep())
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            if ok {
                data.changed();
            }
            Ok((ok,))
        },
    )?;
    style.func_wrap(
        "resolved-property",
        |caller: StoreContextMut<'_, UiHostState>,
         (node, target, key): (Resource<HostNode>, u32, StyleKey)| {
            let val = caller
                .data()
                .platform
                .lock()
                .unwrap()
                .resolved_property(node.rep(), target, key)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            Ok((val,))
        },
    )?;
    style.func_wrap(
        "watch-condition",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, conditions, root): (Resource<HostNode>, u32, Vec<Condition>, u32)| {
            let data = caller.data_mut();
            let platform = data.platform.clone();
            let id = data.watchers.alloc_id();
            let initial = platform
                .lock()
                .unwrap()
                .watch_condition(node.rep(), target, id, conditions, root)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            match initial {
                Some(holds) => {
                    let stream = data.watchers.open_condition(id, platform, holds);
                    Ok((StreamReader::new(&mut caller, stream)?,))
                }
                None => Err(wasmtime::Error::msg(format!(
                    "a node has no position {target} to watch"
                ))),
            }
        },
    )?;
    style.func_wrap(
        "watch-property",
        |mut caller: StoreContextMut<'_, UiHostState>,
         (node, target, key): (Resource<HostNode>, u32, StyleKey)| {
            let data = caller.data_mut();
            let platform = data.platform.clone();
            let id = data.watchers.alloc_id();
            let initial = platform
                .lock()
                .unwrap()
                .watch_property(node.rep(), target, id, key)
                .map_err(|e| wasmtime::Error::msg(format!("{e:?}")))?;
            let stream = data.watchers.open_property(id, platform, initial);
            Ok((StreamReader::new(&mut caller, stream)?,))
        },
    )?;

    add_embed_to_linker(linker)?;

    Ok(())
}

/// Bind capability-gated WASI filesystem and `zena:wasm` / `zena:host/wasm`
/// interfaces onto `linker` according to `capabilities`.
///
/// Ordinary ZenaFX components receive [`Capabilities::default`], so none of
/// these interfaces are bound and a component that imports them fails at
/// instantiation.
pub fn add_capabilities_to_linker(
    linker: &mut Linker<UiHostState>,
    capabilities: &Capabilities,
) -> Result<()> {
    if !capabilities.dirs.is_empty() || capabilities.allow_wasm {
        wasmtime_wasi::p3::filesystem::add_to_linker(linker)?;
        zena_runtime::component::add_fs_read_to_linker(linker)?;
    }
    if capabilities.allow_wasm {
        zena_runtime::component::add_wasm_to_linker(linker, |state| &mut state.runtime)?;
    }
    if capabilities.allow_pty {
        add_pty_to_linker(linker)?;
    }
    Ok(())
}

/// Bind `zenafx:host/channel@0.1.0` on `linker` for embedded micro-apps.
pub fn add_embedded_channel_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    add_channel_to_linker(linker)
}

/// Bind `zenafx:host/browser@0.1.0` on `linker`.
///
/// Granted exclusively to the browser chrome component; untrusted application
/// components are never linked with this interface.
pub fn add_browser_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    let mut browser = linker.instance("zenafx:host/browser@0.1.0")?;
    browser.func_wrap(
        "initial-location",
        |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let loc = caller
                .data()
                .browser
                .as_ref()
                .map(|b| b.initial_location())
                .unwrap_or_default();
            Ok((loc,))
        },
    )?;
    browser.func_wrap(
        "navigate",
        |caller: StoreContextMut<'_, UiHostState>,
         (viewport, location): (Resource<HostNode>, String)| {
            let host = caller
                .data()
                .browser
                .clone()
                .ok_or_else(|| wasmtime::Error::msg("browser capability not granted"))?;
            let res = host.navigate(viewport.rep(), &location);
            Ok((res,))
        },
    )?;
    Ok(())
}

/// Bind `zenafx:host/devtools@0.1.0` on `linker`.
///
/// Granted only to the DevTools component and in-process `zfx --test`
/// components, never to ordinary application components.
pub fn add_devtools_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    let mut dt = linker.instance("zenafx:host/devtools@0.1.0")?;

    let host_from = |data: &UiHostState| -> wasmtime::Result<Arc<dyn DevToolsHost>> {
        data.devtools
            .clone()
            .ok_or_else(|| wasmtime::Error::msg("devtools capability not granted"))
    };

    dt.func_wrap(
        "inspect-tree",
        move |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let host = host_from(caller.data())?;
            Ok((host.inspect_tree(),))
        },
    )?;

    dt.func_wrap(
        "inspect-node",
        move |caller: StoreContextMut<'_, UiHostState>, (id,): (u32,)| {
            let host = host_from(caller.data())?;
            Ok((host.inspect_node(id),))
        },
    )?;

    dt.func_wrap(
        "frame-stats",
        move |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let host = host_from(caller.data())?;
            Ok((host.frame_stats(),))
        },
    )?;

    dt.func_wrap(
        "set-inspect-mode",
        move |caller: StoreContextMut<'_, UiHostState>, (enabled, measure): (bool, bool)| {
            let host = host_from(caller.data())?;
            host.set_inspect_mode(enabled, measure);
            Ok(())
        },
    )?;

    dt.func_wrap(
        "pick-node",
        move |caller: StoreContextMut<'_, UiHostState>, (x, y): (f32, f32)| {
            let host = host_from(caller.data())?;
            Ok((host.pick_node(x, y),))
        },
    )?;

    dt.func_wrap(
        "select-node",
        move |caller: StoreContextMut<'_, UiHostState>, (id,): (Option<u32>,)| {
            let host = host_from(caller.data())?;
            host.select_node(id);
            Ok(())
        },
    )?;

    dt.func_wrap(
        "hover-node",
        move |caller: StoreContextMut<'_, UiHostState>, (id,): (Option<u32>,)| {
            let host = host_from(caller.data())?;
            host.hover_node(id);
            Ok(())
        },
    )?;

    dt.func_wrap(
        "selected-node",
        move |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let host = host_from(caller.data())?;
            Ok((host.selected_node(),))
        },
    )?;

    dt.func_wrap(
        "hovered-node",
        move |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let host = host_from(caller.data())?;
            Ok((host.hovered_node(),))
        },
    )?;

    dt.func_wrap(
        "focus-node",
        move |caller: StoreContextMut<'_, UiHostState>, (id,): (u32,)| {
            let host = host_from(caller.data())?;
            Ok((host.focus_node(id),))
        },
    )?;

    dt.func_wrap(
        "watch-inspect",
        move |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let host = host_from(caller.data())?;
            let stream = host.watch_inspect_in_store(caller)?;
            Ok((stream,))
        },
    )?;

    dt.func_wrap(
        "set-dock-mode",
        move |caller: StoreContextMut<'_, UiHostState>, (mode,): (DevToolsDockMode,)| {
            let host = host_from(caller.data())?;
            host.set_dock_mode(mode);
            Ok(())
        },
    )?;

    dt.func_wrap(
        "get-dock-mode",
        move |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let host = host_from(caller.data())?;
            Ok((host.get_dock_mode(),))
        },
    )?;

    dt.func_wrap(
        "capture-screenshot",
        move |caller: StoreContextMut<'_, UiHostState>,
              (node_id, path): (Option<u32>, Option<String>)| {
            let host = host_from(caller.data())?;
            Ok((host.capture_screenshot(node_id, path.as_deref()),))
        },
    )?;

    Ok(())
}
