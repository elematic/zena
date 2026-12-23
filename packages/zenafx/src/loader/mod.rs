//! Loading a ZenaFX component and running it as a scene.
//!
//! The "Runtime linking" path at its smallest: compile a component, build a
//! `Linker` for it, bind its `zenafx:host` imports, instantiate, and call its
//! entry. Fetching over the network, caching by content hash and the policy
//! check come later.
//!
//! The entry is `main: async func()`, so its lift carries a callback and its
//! task can report WAIT. That is the only way the host can re-enter the
//! component to run work it started — a `sleep` from `zena:time`, a fetch,
//! anything parked on a waitable — and it is why the program's own `main` may
//! be an ordinary synchronous function that starts work and returns.
//!
//! ## Why the component runs on its own thread
//!
//! Driving a parked task means being inside `Store::run_concurrent`, which
//! holds `&mut Store` until the future it was given completes. Two
//! consequences follow, and together they decide the shape of this module:
//!
//! - The call has to be long-lived. Slicing it per frame does not work: a
//!   timeout around `run_concurrent` never fires, because its poll loop does
//!   not yield to the executor between guest steps, so the frame thread simply
//!   stops.
//! - Nothing else can touch the store while it runs. So the tree and the text
//!   engine live behind locks in [`UiHostState`] rather than inside the store,
//!   and a frame draws from those without entering the component at all.
//!
//! The window therefore keeps the main thread (winit requires it on macOS) and
//! the component gets a worker.

pub mod devtools;
pub mod driver_host;
pub mod embed;
pub mod http;
pub mod link;
pub mod listeners;
pub mod platform;
pub mod pty;
pub mod style;

pub use driver_host::{run_driver_component, run_test_component};
pub use link::Capabilities;
pub use platform::{BindingUpdate, PlatformRuntime, TemplateDef, TemplateRef};

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use anyhow::{Result, anyhow};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};

use crate::ui::clipboard::{Clipboard, Memory};
use crate::ui::events::{Delivery, KeyDelivery, KeyEvent, PointerInput};
use crate::ui::scene::Cursor;
use crate::ui::surface::{Scene, Wake};
use crate::ui::text::TextEngine;
use crate::ui::types::{Color, Command, FrameEvent, Size};
use devtools::DevToolsHost;
use embed::{
    ChannelState, EmbedHost, EmbeddedAppHandle, MAX_EMBED_DEPTH, MountOptions,
    cached_microapp_wasm_path, embed_memory_limit, persist_cached_microapp, sha256_hex,
};
use http::add_http_to_linker;
use link::{
    BrowserHost, UiHostState, add_browser_to_linker, add_capabilities_to_linker,
    add_devtools_to_linker, add_embedded_channel_to_linker, add_host_to_linker,
    build_component_state,
};
use listeners::{Heard, Listeners, Offered};
use zenafx_render::core::RenderCore;

/// The interface a component exports to hand over what it draws.
const APP: &str = "zenafx:host/app@0.1.0";

/// How long `load` waits for the component to say its tree is ready.
///
/// Bounded so a component that never does fails to load rather than hanging
/// the window.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(10);

/// How often `load` looks to see whether the component is ready.
const INSTALL_POLL: Duration = Duration::from_millis(1);

/// Maximum Wasm operand/call stack size per ZenaFX component store.
///
/// Wasmtime defaults to 512 KiB, which recursive compiler passes inside
/// embedded components (such as `compiler.wasm`) can exhaust on `aarch64`
/// (macOS Apple Silicon) due to larger Cranelift stack frames.
pub const COMPONENT_MAX_WASM_STACK: usize = 4 * 1024 * 1024;

/// Async fiber stack size for Wasmtime `run_concurrent` / `instantiate_async`
/// calls. Must exceed [`COMPONENT_MAX_WASM_STACK`] with headroom for Rust host
/// frames.
pub const COMPONENT_ASYNC_STACK_SIZE: usize = 8 * 1024 * 1024;

/// OS thread stack size for component worker threads (`zenafx-component`,
/// `zenafx-chrome`, `zenafx-microapp`).
pub const COMPONENT_THREAD_STACK_SIZE: usize = 8 * 1024 * 1024;

static ENGINE_RELEASE: OnceLock<Engine> = OnceLock::new();
static ENGINE_DEBUG: OnceLock<Engine> = OnceLock::new();

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct ComponentCacheKey {
    debug: bool,
    path: PathBuf,
    modified: Option<SystemTime>,
    len: u64,
}

static COMPONENT_CACHE: OnceLock<Mutex<HashMap<ComponentCacheKey, Component>>> = OnceLock::new();

/// The shared engine a ZenaFX component runs on, one per `debug` setting.
///
/// Zena's own settings from `zena-runtime` — GC, exceptions, typed function
/// references, tail calls — plus the component model and the concurrency
/// support `Store::run_concurrent` needs. Concurrency is what makes the entry's
/// `async func` lift mean anything: its task is what can report WAIT, and
/// without that the host would never re-enter the component to finish what it
/// started.
///
/// Sharing the engine across loads allows [`load_component_cached`] to reuse
/// compiled components in memory and across processes via `.zenafx.cwasm`
/// cache files instead of running Cranelift on every scene creation.
pub fn engine(debug: bool) -> Result<Engine> {
    let cell = if debug {
        &ENGINE_DEBUG
    } else {
        &ENGINE_RELEASE
    };
    if let Some(engine) = cell.get() {
        return Ok(engine.clone());
    }
    let mut config: Config = zena_runtime::engine::component_config(debug);
    config.concurrency_support(true);
    config.max_wasm_stack(COMPONENT_MAX_WASM_STACK);
    config.async_stack_size(COMPONENT_ASYNC_STACK_SIZE);
    let created =
        Engine::new(&config).map_err(|e| anyhow!("could not create the wasmtime engine: {e}"))?;
    Ok(cell.get_or_init(|| created).clone())
}

fn engine_debug_variant(engine: &Engine) -> Option<bool> {
    if ENGINE_RELEASE.get().is_some_and(|e| Engine::same(e, engine)) {
        Some(false)
    } else if ENGINE_DEBUG.get().is_some_and(|e| Engine::same(e, engine)) {
        Some(true)
    } else {
        None
    }
}

fn zenafx_cwasm_path(wasm_path: &Path, debug: bool) -> PathBuf {
    let mut suffix = String::new();
    if wasm_path.extension().is_some_and(|e| e == "wat") {
        suffix.push_str("wat.");
    }
    if debug {
        suffix.push_str("zenafx.debug.cwasm");
    } else {
        suffix.push_str("zenafx.cwasm");
    }
    wasm_path.with_extension(suffix)
}

/// Load a component from `path`, reusing both an in-process cache and a
/// beside-the-file `.zenafx.cwasm` cache when `engine` is one of [`engine`]'s
/// shared engines.
pub(crate) fn load_component_cached(engine: &Engine, path: &Path) -> Result<Component> {
    let Some(debug) = engine_debug_variant(engine) else {
        return Component::from_file(engine, path).map_err(anyhow::Error::from);
    };

    let meta = std::fs::metadata(path)
        .map_err(|e| anyhow!("could not stat {}: {e}", path.display()))?;
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let key = ComponentCacheKey {
        debug,
        path: canonical,
        modified: meta.modified().ok(),
        len: meta.len(),
    };

    let cache = COMPONENT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(component) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return Ok(component);
    }

    let cwasm_path = zenafx_cwasm_path(path, debug);
    let component = zena_runtime::cache::load_or_compile_component(engine, path, &cwasm_path)?;
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, component.clone());
    Ok(component)
}

/// Shared host state across all components (chrome + app) running over one
/// [`PlatformRuntime`].
#[derive(Clone)]
struct SharedHost {
    platform: Arc<Mutex<PlatformRuntime>>,
    core: Arc<Mutex<RenderCore>>,
    text: Arc<Mutex<TextEngine>>,
    writes: Arc<AtomicU32>,
    entries: Arc<AtomicU32>,
    app_gc_heap_bytes: Arc<AtomicU64>,
    guest_wit_calls_frame: Arc<AtomicU32>,
    wake: Arc<Mutex<Option<Wake>>>,
    listeners: Listeners,
    watchers: style::Watchers,
    next_instance_id: Arc<AtomicU32>,
}

impl SharedHost {
    fn new(platform: PlatformRuntime) -> Self {
        let core = platform.core().clone();
        let text = platform.text().clone();
        Self {
            platform: Arc::new(Mutex::new(platform)),
            core,
            text,
            writes: Arc::new(AtomicU32::new(0)),
            entries: Arc::new(AtomicU32::new(0)),
            app_gc_heap_bytes: Arc::new(AtomicU64::new(0)),
            guest_wit_calls_frame: Arc::new(AtomicU32::new(0)),
            wake: Arc::new(Mutex::new(None)),
            listeners: Listeners::default(),
            watchers: style::Watchers::default(),
            next_instance_id: Arc::new(AtomicU32::new(1)),
        }
    }

    fn state_for(
        &self,
        engine: &Engine,
        root_node: u32,
        browser: Option<Arc<dyn BrowserHost>>,
        capabilities: &Capabilities,
    ) -> Result<UiHostState> {
        let instance_id = self.next_instance_id.fetch_add(1, Ordering::Relaxed);
        let runtime = build_component_state(engine, capabilities)?;
        Ok(UiHostState::from_shared(
            self.text.clone(),
            self.platform.clone(),
            instance_id,
            root_node,
            browser,
            self.writes.clone(),
            self.entries.clone(),
            self.wake.clone(),
            self.listeners.clone(),
            self.watchers.clone(),
            runtime,
        )
        .with_allowed_http_hosts(&capabilities.allowed_http_hosts)
        .with_perf_counters(
            self.app_gc_heap_bytes.clone(),
            self.guest_wit_calls_frame.clone(),
        ))
    }
}

/// Live worker thread running one ZenaFX component instance.
///
/// Dropping `stop` asks the worker's `run_concurrent` loop to exit and drop its
/// `Store` (closing its listener streams and freeing detached host nodes).
struct ComponentHandle {
    stop: Option<oneshot::Sender<()>>,
    cancelled: Arc<AtomicBool>,
    ready: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ComponentHandle {
    fn signal_stop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        self.stop.take();
    }

    /// Signal stop and detach the worker thread handle so closing a child
    /// component never blocks the caller component's event loop on `join()`.
    fn detach_stop(&mut self) {
        self.signal_stop();
        let _ = self.thread.take();
    }
}

impl Drop for ComponentHandle {
    fn drop(&mut self) {
        self.stop.take();
        if let Some(handle) = self.thread.take() {
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

/// Host implementation of `zenafx:host/browser@0.1.0` for the browser chrome
/// component.
struct BrowserController {
    engine: Engine,
    shared: SharedHost,
    initial_location: String,
    base_dir: Mutex<Option<PathBuf>>,
    active_app: Arc<Mutex<Option<ComponentHandle>>>,
    embedded_apps: Arc<Mutex<HashMap<u32, ComponentHandle>>>,
    app_capabilities: Capabilities,
}

impl BrowserController {
    fn resolve_path(&self, raw: &str) -> Result<PathBuf, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("Enter a path to a .wasm component.".to_owned());
        }
        let path = Path::new(trimmed);
        if path.is_file() {
            return Ok(path.to_path_buf());
        }
        if !path.is_absolute() {
            if let Some(ref base) = *self.base_dir.lock().unwrap() {
                let candidate = base.join(path);
                if candidate.is_file() {
                    return Ok(candidate);
                }
            }
        }
        Err(format!("Component not found: {trimmed}"))
    }
}

impl BrowserHost for BrowserController {
    fn initial_location(&self) -> String {
        self.initial_location.clone()
    }

    fn navigate(&self, viewport: u32, location: &str) -> std::result::Result<String, String> {
        let resolved = self.resolve_path(location)?;
        let display = resolved.display().to_string();
        let component = load_component_cached(&self.engine, &resolved)
            .map_err(|e| format!("Could not load {display}: {e}"))?;
        let embed_host: Arc<dyn EmbedHost> = Arc::new(EmbedController::new(
            self.engine.clone(),
            self.shared.clone(),
            self.embedded_apps.clone(),
        ));
        let state = self
            .shared
            .state_for(&self.engine, viewport, None, &self.app_capabilities)
            .map_err(|e| format!("{e}"))?
            .with_embed(embed_host);
        let handle = spawn_component(
            &self.engine,
            component,
            display.clone(),
            state,
            false,
            self.app_capabilities.clone(),
        )
        .map_err(|e| format!("{e}"))?;

        let prev = self.active_app.lock().unwrap().replace(handle);
        drop(prev);

        if let Some(parent) = resolved.parent() {
            *self.base_dir.lock().unwrap() = Some(parent.to_path_buf());
        }
        Ok(display)
    }
}

/// Host implementation of `zenafx:host/embed@0.1.0` for mounting zero-capability
/// child ZenaFX components into arbitrary viewport nodes (including recursive
/// nesting up to [`MAX_EMBED_DEPTH`]).
struct EmbedController {
    engine: Engine,
    shared: SharedHost,
    embedded_apps: Arc<Mutex<HashMap<u32, ComponentHandle>>>,
    next_embed_id: Arc<AtomicU32>,
    depth: u8,
}

/// Deferred compilation/load source handled on the embedded component's own
/// worker thread so `mount-bytes` / `mount-cached` never block the caller UI.
enum EmbedSource {
    Bytes(Vec<u8>),
    Cached(PathBuf),
}

impl EmbedController {
    fn new(
        engine: Engine,
        shared: SharedHost,
        embedded_apps: Arc<Mutex<HashMap<u32, ComponentHandle>>>,
    ) -> Self {
        Self {
            engine,
            shared,
            embedded_apps,
            next_embed_id: Arc::new(AtomicU32::new(1)),
            depth: 0,
        }
    }

    fn child_controller(&self) -> Self {
        Self {
            engine: self.engine.clone(),
            shared: self.shared.clone(),
            embedded_apps: Arc::clone(&self.embedded_apps),
            next_embed_id: Arc::clone(&self.next_embed_id),
            depth: self.depth.saturating_add(1),
        }
    }

    /// Spawn an embedded component on its own `"zenafx-microapp"` OS thread
    /// without blocking the caller component's store thread on Cranelift
    /// compilation, `.cwasm` deserialization, or `ready()`.
    fn mount_async(
        &self,
        viewport: u32,
        source: EmbedSource,
        display: String,
        options: MountOptions,
    ) -> std::result::Result<Arc<EmbeddedAppHandle>, String> {
        if self.depth >= MAX_EMBED_DEPTH {
            return Err(format!(
                "Maximum embedded component nesting depth ({MAX_EMBED_DEPTH}) exceeded"
            ));
        }

        let embed_id = self.next_embed_id.fetch_add(1, Ordering::Relaxed);
        let (incoming_tx, incoming_rx) = unbounded_channel::<Vec<u8>>();
        let (outgoing_tx, outgoing_rx) = unbounded_channel::<Vec<u8>>();
        let (exit_tx, exit_rx) = tokio::sync::watch::channel(None);
        let exited = Arc::new(AtomicBool::new(false));
        let channel = Arc::new(ChannelState::new(
            options.init_data,
            incoming_rx,
            outgoing_tx,
            exited,
            exit_tx,
        ));

        // Embedded child components always run with zero ambient non-UI host
        // capabilities (UI, `channel`, and bounded recursive `embed` only).
        let zero_caps = Capabilities::default();
        let child_embed: Arc<dyn EmbedHost> = Arc::new(self.child_controller());
        let limits = wasmtime::StoreLimitsBuilder::new()
            .memory_size(embed_memory_limit())
            .build();
        let state = self
            .shared
            .state_for(&self.engine, viewport, None, &zero_caps)
            .map_err(|e| format!("{e}"))?
            .with_embed(child_embed)
            .with_channel(Arc::clone(&channel))
            .with_store_limits(limits);

        let (stop_tx, stop_rx) = oneshot::channel::<()>();
        let cancelled = Arc::new(AtomicBool::new(false));
        let ready = state.ready.clone();
        let thread_cancelled = Arc::clone(&cancelled);
        let engine = self.engine.clone();
        let thread_channel = Arc::clone(&channel);

        let thread = std::thread::Builder::new()
            .name("zenafx-microapp".into())
            .stack_size(COMPONENT_THREAD_STACK_SIZE)
            .spawn(move || {
                if thread_cancelled.load(Ordering::Acquire) {
                    return;
                }
                let component = match source {
                    EmbedSource::Bytes(wasm) => {
                        let digest = sha256_hex(&wasm);
                        match persist_cached_microapp(&digest, &wasm) {
                            Some(path) => {
                                let res = load_component_cached(&engine, &path)
                                    .map_err(|e| anyhow!("Could not compile {display}: {e}"));
                                if res.is_err() {
                                    let _ = std::fs::remove_file(&path);
                                }
                                res
                            }
                            None => Component::from_binary(&engine, &wasm)
                                .map_err(|e| anyhow!("Could not compile {display}: {e}")),
                        }
                    }
                    EmbedSource::Cached(path) => load_component_cached(&engine, &path)
                        .map_err(|e| anyhow!("Could not load cached {display}: {e}")),
                };
                if thread_cancelled.load(Ordering::Acquire) {
                    return;
                }
                match component {
                    Ok(component) => {
                        if let Err(e) = run_component(
                            &engine,
                            component,
                            state,
                            &display,
                            false,
                            &zero_caps,
                            stop_rx,
                        ) {
                            log::error!("{display} stopped: {e:?}");
                            thread_channel.report_trapped(format!("{e:#}"));
                        }
                    }
                    Err(e) => {
                        log::error!("{display} failed to load: {e:?}");
                        thread_channel.report_trapped(format!("{e:#}"));
                    }
                }
            })
            .map_err(|e| format!("could not start embedded component thread: {e}"))?;

        let handle = ComponentHandle {
            stop: Some(stop_tx),
            cancelled,
            ready,
            thread: Some(thread),
        };

        self.embedded_apps
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(embed_id, handle);

        let registry = Arc::clone(&self.embedded_apps);
        let stop_cb = Box::new(move || {
            if let Some(mut removed) = registry
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&embed_id)
            {
                removed.detach_stop();
            }
        });

        Ok(Arc::new(EmbeddedAppHandle::new(
            embed_id,
            incoming_tx,
            outgoing_rx,
            exit_rx,
            channel,
            stop_cb,
        )))
    }
}

impl EmbedHost for EmbedController {
    fn mount_bytes(
        &self,
        viewport: u32,
        wasm: Vec<u8>,
        options: MountOptions,
    ) -> std::result::Result<Arc<EmbeddedAppHandle>, String> {
        let display = options
            .title
            .clone()
            .unwrap_or_else(|| "microapp".to_owned());
        if wasm.len() < 8 || &wasm[..4] != b"\0asm" {
            return Err(format!(
                "Could not compile {display}: invalid WebAssembly binary header"
            ));
        }
        self.mount_async(viewport, EmbedSource::Bytes(wasm), display, options)
    }

    fn has_cached(&self, sha256: &str) -> bool {
        cached_microapp_wasm_path(sha256).is_some_and(|p| p.is_file())
    }

    fn mount_cached(
        &self,
        viewport: u32,
        sha256: &str,
        options: MountOptions,
    ) -> std::result::Result<Arc<EmbeddedAppHandle>, String> {
        let path = cached_microapp_wasm_path(sha256)
            .ok_or_else(|| format!("Invalid SHA-256 digest: {sha256}"))?;
        if !path.is_file() {
            return Err(format!("Cached micro-app not found: {sha256}"));
        }
        let display = options
            .title
            .clone()
            .unwrap_or_else(|| format!("microapp:{:.12}", sha256));
        self.mount_async(viewport, EmbedSource::Cached(path), display, options)
    }
}

/// Load the default browser chrome component: `ZENAFX_CHROME_WASM` if set,
/// otherwise the bundled bytes (with `--features bundled`), otherwise
/// `packages/zenafx/out/chrome.wasm` in the repository.
fn load_default_chrome(engine: &Engine) -> Result<(Component, String)> {
    if let Ok(path) = std::env::var("ZENAFX_CHROME_WASM") {
        let p = Path::new(&path);
        let component = load_component_cached(engine, p)
            .map_err(|e| anyhow!("could not load chrome component from {path}: {e:?}"))?;
        return Ok((component, path));
    }
    if let Some(bytes) = platform::bundled_chrome() {
        let component = Component::from_binary(engine, bytes)
            .map_err(|e| anyhow!("could not compile bundled chrome component: {e:?}"))?;
        return Ok((component, "<bundled chrome.wasm>".to_owned()));
    }
    let repo_wasm = platform::repo_package_dir().join("out/chrome.wasm");
    let display = repo_wasm.display().to_string();
    let component = load_component_cached(engine, &repo_wasm)
        .map_err(|e| anyhow!("could not load chrome component from {display}: {e:?}"))?;
    Ok((component, display))
}

/// The component(s) a window shows, and the tree they installed.
///
/// Holds no store for any component: each component's worker thread owns its
/// store for its lifetime. The Zena platform component runs synchronously over
/// [`RenderCore`] behind `platform`.
pub struct GuestScene {
    /// The Zena platform component sitting above [`RenderCore`].
    platform: Arc<Mutex<PlatformRuntime>>,
    /// The flat native render core owned by the platform component.
    core: Arc<Mutex<RenderCore>>,
    text: Arc<Mutex<TextEngine>>,
    writes: Arc<AtomicU32>,
    entries: Arc<AtomicU32>,
    app_gc_heap_bytes: Arc<AtomicU64>,
    guest_wit_calls_frame: Arc<AtomicU32>,
    watcher_updates_frame: AtomicU32,
    background: Color,
    /// Where the window thread hands the input dispatcher what an input leads
    /// to. Dropping it asks the dispatcher thread to stop.
    deliveries: Option<UnboundedSender<Input>>,
    /// Inputs handed to the dispatcher that have not been through all of their
    /// listeners yet.
    undelivered: Arc<AtomicU32>,
    /// The host's end of each listener's stream, for counting what was
    /// written to them.
    listeners: Listeners,
    /// Active condition and property watcher streams (`zenafx:host/style`).
    watchers: style::Watchers,
    /// Shared with the host functions, which call it when a component writes
    /// the tree.
    wake: Arc<Mutex<Option<Wake>>>,
    /// Where copied text goes and pasted text comes from. Only this thread
    /// uses it, and no component is handed it.
    clipboard: Box<dyn Clipboard>,
    /// Root component worker (either the standalone app or the browser chrome).
    root_component: Option<ComponentHandle>,
    /// Active application component mounted inside the browser chrome, if any.
    active_app: Arc<Mutex<Option<ComponentHandle>>>,
    /// Active micro-app components mounted via `zenafx:host/embed`.
    embedded_apps: Arc<Mutex<HashMap<u32, ComponentHandle>>>,
    /// Optional lazily-created DevTools controller attached to this scene.
    devtools: Arc<Mutex<Option<Arc<devtools::SceneDevToolsController>>>>,
    /// Last seen tree write count for DevTools tree-change notifications.
    last_notified_writes: AtomicU32,
    /// Dedicated input-delivery dispatcher thread.
    dispatcher: Option<std::thread::JoinHandle<()>>,
}

impl Drop for GuestScene {
    fn drop(&mut self) {
        // Signal all component workers to exit first so any pending listener
        // reply is dropped and cannot block the input dispatcher.
        if let Some(ref mut root) = self.root_component {
            root.signal_stop();
        }
        if let Ok(mut app) = self.active_app.lock() {
            if let Some(ref mut handle) = *app {
                handle.signal_stop();
            }
        }
        if let Ok(mut embedded) = self.embedded_apps.lock() {
            for handle in embedded.values_mut() {
                handle.signal_stop();
            }
        }
        self.deliveries.take();
        self.root_component.take();
        if let Ok(mut app) = self.active_app.lock() {
            app.take();
        }
        let drained_embedded: Vec<ComponentHandle> = self
            .embedded_apps
            .lock()
            .map(|mut map| map.drain().map(|(_, h)| h).collect())
            .unwrap_or_default();
        drop(drained_embedded);
        if let Some(dispatcher) = self.dispatcher.take() {
            let _ = dispatcher.join();
        }
    }
}

impl GuestScene {
    /// Compile and instantiate the app component at `path` above the default
    /// platform component, run its entry, and return once it has installed its
    /// tree.
    pub fn load(engine: &Engine, path: &Path) -> Result<Self> {
        Self::load_with_capabilities(engine, path, Capabilities::default())
    }

    /// As [`GuestScene::load`], granting explicit non-UI [`Capabilities`].
    pub fn load_with_capabilities(
        engine: &Engine,
        path: &Path,
        capabilities: Capabilities,
    ) -> Result<Self> {
        let platform = PlatformRuntime::load_default(engine)?;
        Self::load_with_runtime(engine, path, platform, capabilities)
    }

    /// As [`GuestScene::load`], using an explicit platform component `.wasm`
    /// file instead of the bundled/default one.
    pub fn load_with_platform(
        engine: &Engine,
        app_path: &Path,
        platform_path: &Path,
    ) -> Result<Self> {
        Self::load_with_options(engine, app_path, Some(platform_path), Capabilities::default())
    }

    /// As [`GuestScene::load`], with optional explicit platform component and
    /// explicit non-UI [`Capabilities`].
    pub fn load_with_options(
        engine: &Engine,
        app_path: &Path,
        platform_path: Option<&Path>,
        capabilities: Capabilities,
    ) -> Result<Self> {
        let platform = match platform_path {
            Some(p) => PlatformRuntime::load(engine, p)?,
            None => PlatformRuntime::load_default(engine)?,
        };
        Self::load_with_runtime(engine, app_path, platform, capabilities)
    }

    /// Launch the default browser chrome component above the default platform
    /// component, optionally loading `initial_app` into its viewport.
    pub fn load_browser_default(engine: &Engine, initial_app: Option<&Path>) -> Result<Self> {
        Self::load_browser_default_with_capabilities(engine, initial_app, Capabilities::default())
    }

    /// As [`GuestScene::load_browser_default`], passing explicit non-UI
    /// [`Capabilities`] to application components loaded in the viewport.
    pub fn load_browser_default_with_capabilities(
        engine: &Engine,
        initial_app: Option<&Path>,
        capabilities: Capabilities,
    ) -> Result<Self> {
        let platform = PlatformRuntime::load_default(engine)?;
        let (chrome, display) = load_default_chrome(engine)?;
        Self::load_browser_runtime(engine, chrome, display, initial_app, platform, capabilities)
    }

    /// Launch an explicit browser chrome component above either an explicit or
    /// default platform component, optionally loading `initial_app` into its
    /// viewport.
    pub fn load_browser(
        engine: &Engine,
        chrome_path: &Path,
        initial_app: Option<&Path>,
        platform_path: Option<&Path>,
    ) -> Result<Self> {
        Self::load_browser_with_capabilities(
            engine,
            chrome_path,
            initial_app,
            platform_path,
            Capabilities::default(),
        )
    }

    /// As [`GuestScene::load_browser`], passing explicit non-UI
    /// [`Capabilities`] to application components loaded in the viewport.
    pub fn load_browser_with_capabilities(
        engine: &Engine,
        chrome_path: &Path,
        initial_app: Option<&Path>,
        platform_path: Option<&Path>,
        capabilities: Capabilities,
    ) -> Result<Self> {
        let platform = match platform_path {
            Some(p) => PlatformRuntime::load(engine, p)?,
            None => PlatformRuntime::load_default(engine)?,
        };
        let display = chrome_path.display().to_string();
        let chrome = load_component_cached(engine, chrome_path)
            .map_err(|e| anyhow!("could not load chrome component from {display}: {e:?}"))?;
        Self::load_browser_runtime(engine, chrome, display, initial_app, platform, capabilities)
    }

    /// Load a ZenaFX DevTools inspector component (`devtools.wasm`) bound to
    /// `target_host` (`zenafx:host/devtools@0.1.0`).
    pub fn load_devtools(
        engine: &Engine,
        path: &Path,
        target_host: Arc<dyn devtools::DevToolsHost>,
    ) -> Result<Self> {
        let mut platform = PlatformRuntime::load_default(engine)?;
        let root_node = platform.root()?;
        let shared = SharedHost::new(platform);
        let embedded_apps = Arc::new(Mutex::new(HashMap::new()));
        let embed_host: Arc<dyn EmbedHost> = Arc::new(EmbedController::new(
            engine.clone(),
            shared.clone(),
            embedded_apps.clone(),
        ));
        let state = shared
            .state_for(engine, root_node, None, &Capabilities::default())?
            .with_devtools(target_host)
            .with_embed(embed_host);
        let display = path.display().to_string();
        let component = load_component_cached(engine, path)
            .map_err(|e| anyhow!("could not load devtools component from {display}: {e:?}"))?;
        let root_component =
            spawn_component(engine, component, display, state, false, Capabilities::default())?;
        let active_app = Arc::new(Mutex::new(None));
        Self::finish(shared, root_component, active_app, embedded_apps)
    }

    fn load_with_runtime(
        engine: &Engine,
        path: &Path,
        mut platform: PlatformRuntime,
        capabilities: Capabilities,
    ) -> Result<Self> {
        let root_node = platform.root()?;
        let shared = SharedHost::new(platform);
        let embedded_apps = Arc::new(Mutex::new(HashMap::new()));
        let embed_host: Arc<dyn EmbedHost> = Arc::new(EmbedController::new(
            engine.clone(),
            shared.clone(),
            embedded_apps.clone(),
        ));
        let state = shared
            .state_for(engine, root_node, None, &capabilities)?
            .with_embed(embed_host);
        let display = path.display().to_string();
        let component = load_component_cached(engine, path)
            .map_err(|e| anyhow!("could not load a component from {display}: {e:?}"))?;

        let root_component =
            spawn_component(engine, component, display, state, false, capabilities)?;
        let active_app = Arc::new(Mutex::new(None));
        Self::finish(shared, root_component, active_app, embedded_apps)
    }

    fn load_browser_runtime(
        engine: &Engine,
        chrome: Component,
        chrome_display: String,
        initial_app: Option<&Path>,
        mut platform: PlatformRuntime,
        app_capabilities: Capabilities,
    ) -> Result<Self> {
        let root_node = platform.root()?;
        let shared = SharedHost::new(platform);
        let active_app = Arc::new(Mutex::new(None));
        let embedded_apps = Arc::new(Mutex::new(HashMap::new()));
        let initial_location = initial_app
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let base_dir = initial_app
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .or_else(|| std::env::current_dir().ok());
        let controller: Arc<dyn BrowserHost> = Arc::new(BrowserController {
            engine: engine.clone(),
            shared: shared.clone(),
            initial_location,
            base_dir: Mutex::new(base_dir),
            active_app: active_app.clone(),
            embedded_apps: embedded_apps.clone(),
            app_capabilities,
        });
        let chrome_caps = Capabilities::default();
        let chrome_embed: Arc<dyn EmbedHost> = Arc::new(EmbedController::new(
            engine.clone(),
            shared.clone(),
            embedded_apps.clone(),
        ));
        let chrome_state = shared
            .state_for(engine, root_node, Some(controller), &chrome_caps)?
            .with_embed(chrome_embed);
        let root_component = spawn_component(
            engine,
            chrome,
            chrome_display,
            chrome_state,
            true,
            chrome_caps,
        )?;
        Self::finish(shared, root_component, active_app, embedded_apps)
    }

    fn finish(
        shared: SharedHost,
        root_component: ComponentHandle,
        active_app: Arc<Mutex<Option<ComponentHandle>>>,
        embedded_apps: Arc<Mutex<HashMap<u32, ComponentHandle>>>,
    ) -> Result<Self> {
        let undelivered = Arc::new(AtomicU32::new(0));
        let (deliveries_tx, deliveries_rx) = unbounded_channel::<Input>();
        let dispatcher = spawn_input_dispatcher(
            shared.listeners.clone(),
            shared.platform.clone(),
            shared.wake.clone(),
            deliveries_rx,
            undelivered.clone(),
        )?;

        Ok(Self {
            platform: shared.platform,
            core: shared.core,
            text: shared.text,
            writes: shared.writes,
            entries: shared.entries,
            app_gc_heap_bytes: shared.app_gc_heap_bytes,
            guest_wit_calls_frame: shared.guest_wit_calls_frame,
            watcher_updates_frame: AtomicU32::new(0),
            background: Color::rgb(1.0, 1.0, 1.0),
            deliveries: Some(deliveries_tx),
            undelivered,
            listeners: shared.listeners,
            watchers: shared.watchers,
            wake: shared.wake,
            clipboard: Box::new(Memory::default()),
            root_component: Some(root_component),
            active_app,
            embedded_apps,
            devtools: Arc::new(Mutex::new(None)),
            last_notified_writes: AtomicU32::new(0),
            dispatcher: Some(dispatcher),
        })
    }

    /// Return (or lazily create) the [`devtools::SceneDevToolsController`]
    /// backing `zenafx:host/devtools@0.1.0` for this scene.
    pub fn devtools_controller(&self) -> Arc<devtools::SceneDevToolsController> {
        let mut guard = self.devtools.lock().unwrap();
        if let Some(ctrl) = guard.as_ref() {
            return ctrl.clone();
        }
        let ctrl = Arc::new(devtools::SceneDevToolsController {
            platform: self.platform.clone(),
            core: self.core.clone(),
            text: self.text.clone(),
            writes: self.writes.clone(),
            guest_entries: self.entries.clone(),
            listeners: self.listeners.clone(),
            background: self.background,
            telemetry: Arc::new(Mutex::new(devtools::ViewportTelemetry::default())),
            inspect_enabled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            measure_enabled: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            dock_mode: Arc::new(Mutex::new(devtools::DevToolsDockMode::Right)),
            target_wake: self.wake.clone(),
            host_relayout: Arc::new(Mutex::new(None)),
            subscribers: devtools::InspectSubscribers::default(),
        });
        *guard = Some(ctrl.clone());
        ctrl
    }

    /// Give one key to the listeners it reaches, or act on it here if it
    /// reaches none. Returns whether a frame is owed.
    fn dispatch(&self, event: KeyEvent) -> bool {
        let mut platform = self.platform.lock().unwrap();
        let listeners = platform.route_key(&event).unwrap_or_default();
        let dismissals = platform.take_overlay_dismissals().unwrap_or_default();
        if listeners.is_empty() {
            let acted = platform.act_on_key(&event).unwrap_or(false);
            drop(platform);
            self.watchers.flush_overlays(dismissals);
            return acted;
        }
        drop(platform);
        self.watchers.flush_overlays(dismissals);
        self.send(Input::Key(KeyDelivery { event, listeners }));
        false
    }

    /// Copy to and paste from `clipboard` from now on. A scene starts with
    /// a clipboard of its own, which is right for one with no window. The
    /// program that opens a window gives it the platform's.
    pub fn use_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.clipboard = clipboard;
    }

    /// The clipboard this scene copies to and pastes from.
    pub fn clipboard(&mut self) -> &mut dyn Clipboard {
        self.clipboard.as_mut()
    }

    /// Every call into components since this scene was created. `main` is
    /// the only function the host calls, so a retained tree leaves this at
    /// one however often the window is resized. Re-entering the call's task
    /// through its callback, which is how a timer or an event on a
    /// listener's stream reaches the component, is not another call.
    pub fn guest_entries(&self) -> u32 {
        self.entries.load(Ordering::Relaxed)
    }

    /// How many events have been written to listeners' streams. Each one
    /// wakes the component, so a pointer crossing nodes that hear nothing
    /// leaves this where it was.
    pub fn events_delivered(&self) -> u32 {
        self.listeners.offered()
    }

    /// How many times components have written the tree, with a `render`,
    /// `content`, or `set-slot`.
    pub fn writes(&self) -> u32 {
        self.writes.load(Ordering::Relaxed)
    }

    /// How many inputs have been handed to the dispatcher thread and not
    /// yet been through all of their listeners.
    ///
    /// An input is delivered some time after [`Scene::pointer`] returns,
    /// because the window's thread does not wait on a component. This is how
    /// a test finds out that the listeners have run.
    pub fn undelivered(&self) -> u32 {
        self.undelivered.load(Ordering::Relaxed)
    }

    /// Whether every currently mounted embedded component has called `ready()`.
    pub fn all_embedded_ready(&self) -> bool {
        self.embedded_apps
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .all(|h| h.ready.load(Ordering::Acquire))
    }

    /// Return `(solves, last_draw_stats)` from the underlying [`RenderCore`].
    pub fn render_stats(&self) -> (u32, zenafx_render::core::DrawStats) {
        let core = self.core.lock().unwrap();
        (core.solves, core.last_draw_stats())
    }

    /// Snapshot all live render nodes reachable from the root in BFS order.
    pub fn inspect_render_tree(&self) -> Vec<zenafx_render::core::RenderNodeInspect> {
        self.core.lock().unwrap().inspect_tree()
    }

    /// Snapshot one render node by ID.
    pub fn inspect_render_node(&self, id: u32) -> Option<zenafx_render::core::RenderNodeInspect> {
        self.core.lock().unwrap().inspect_node(id)
    }

    /// Hit-test a point in window coordinates against the last painted tree.
    pub fn hit_test(&self, x: f32, y: f32) -> Option<u32> {
        self.core.lock().unwrap().hit_test(x, y)
    }

    /// Set (or clear) the DevTools box-model highlight on render node `id`.
    pub fn set_inspect_highlight(&mut self, id: Option<u32>) -> bool {
        self.core.lock().unwrap().set_inspect_highlight(id)
    }

    /// Update the live DevTools hover/select/measurement inspect state.
    pub fn set_inspect_state(&mut self, state: zenafx_render::core::InspectOverlayState) -> bool {
        let changed = self.core.lock().unwrap().set_inspect_state(state);
        if changed && let Some(ctrl) = self.devtools.lock().unwrap().as_ref() {
            ctrl.notify_state(false);
        }
        changed
    }

    /// Format a human-readable DevTools inspection dump for render node `id`.
    pub fn format_inspect_node(&self, id: u32) -> Option<String> {
        let core = self.core.lock().unwrap();
        crate::driver::format_node_inspection(&core, id)
    }

    /// Clear transient interaction and inspect state (hover, press, focus,
    /// selection, inspect highlight, and solve counter).
    pub fn reset_interaction(&mut self) {
        self.core.lock().unwrap().reset_interaction();
    }

    /// Produce the display list and explicit scroll-blit hints for one frame,
    /// releasing `self.platform` before locking `self.text` for rasterization
    /// so guest/input threads are not stalled across CPU raster.
    pub fn with_frame_blits<R>(
        &mut self,
        frame: FrameEvent,
        f: impl FnOnce(&[Command], &[zenafx_render::paint::ScrollBlit], &[Option<u32>], &TextEngine) -> R,
    ) -> R {
        let size = Size {
            width: frame.width as f32,
            height: frame.height as f32,
        };
        let (commands, scroll_blits, cmd_scrollers, owed, updates, dismissals) = {
            let mut rt = self.platform.lock().unwrap();
            let (commands, scroll_blits, cmd_scrollers, owed) =
                rt.draw_with_owed(size).unwrap_or_else(|e| {
                    log::error!("platform draw failed: {e:?}");
                    (Vec::new(), Vec::new(), Vec::new(), Vec::new())
                });
            let updates = rt.take_watcher_updates().unwrap_or_default();
            let dismissals = rt.take_overlay_dismissals().unwrap_or_default();
            (commands, scroll_blits, cmd_scrollers, owed, updates, dismissals)
        };
        let result = {
            let text = self.text.lock().unwrap();
            f(&commands, &scroll_blits, &cmd_scrollers, &text)
        };
        if !updates.is_empty() {
            self.watcher_updates_frame
                .fetch_add(updates.len() as u32, Ordering::Relaxed);
        }
        self.watchers.flush(updates);
        self.watchers.flush_overlays(dismissals);
        self.hand_over(owed);
        result
    }

    /// Produce the display list for one frame and invoke `f` with the locked
    /// [`TextEngine`].
    pub fn with_frame<R>(
        &mut self,
        frame: FrameEvent,
        f: impl FnOnce(&[Command], &TextEngine) -> R,
    ) -> R {
        self.with_frame_blits(frame, |commands, _, _, text| f(commands, text))
    }

    /// Gather and reset per-frame style, platform, WIT, memory, and damage
    /// counters into [`crate::driver::FramePerfExtras`].
    pub fn take_frame_extras(
        &self,
        dirty_rects: usize,
        scroll_blits: usize,
        damage_px: u64,
        tile_reallocs: usize,
        paint_cache_hits: u64,
    ) -> crate::driver::FramePerfExtras {
        let (pointer_style_us, draw_style_us, platform_wit, platform_gc, pstats) = {
            let mut rt = self.platform.lock().unwrap();
            let p_us = rt.take_pointer_style_us();
            let d_us = rt.take_draw_style_us();
            let p_wit = rt.take_wit_calls_frame();
            let p_gc = rt.platform_gc_heap_bytes();
            let stats = rt.take_platform_stats();
            (p_us, d_us, p_wit, p_gc, stats)
        };
        let render_ops = self.core.lock().unwrap().take_render_ops_count();
        let guest_wit = self.guest_wit_calls_frame.swap(0, Ordering::Relaxed);
        let watcher_updates = self.watcher_updates_frame.swap(0, Ordering::Relaxed);
        crate::driver::FramePerfExtras {
            pointer_style_us,
            draw_style_us,
            style_nodes_visited: pstats.style_nodes_visited,
            render_ops,
            dirty_rects: dirty_rects as u32,
            scroll_blits: scroll_blits as u32,
            damage_px,
            tile_reallocs: tile_reallocs as u32,
            paint_cache_hits,
            watcher_updates,
            wit_calls_frame: platform_wit.saturating_add(guest_wit),
            platform_gc_heap_bytes: platform_gc,
            app_gc_heap_bytes: self.app_gc_heap_bytes.load(Ordering::Relaxed),
            rss_kb: crate::driver::current_rss_kb(),
        }
    }

    /// Snapshot live focus/hover/capture/selection/caret/scroll and resource
    /// counts for `GET /state`.
    pub fn state_snapshot(&self) -> crate::driver::StateSnapshot {
        let (platform_gc, pstats) = {
            let mut rt = self.platform.lock().unwrap();
            let p_gc = rt.platform_gc_heap_bytes();
            let stats = rt.take_platform_stats();
            (p_gc, stats)
        };
        let core = self.core.lock().unwrap();
        let selection = core.active_selection().map(|(node, anchor, focus)| {
            crate::driver::SelectionSnapshot {
                node,
                anchor,
                focus,
            }
        });
        let carets = core
            .active_carets()
            .into_iter()
            .map(|(node, offset)| crate::driver::CaretSnapshot { node, offset })
            .collect();
        let scrolls = core
            .scrolled_nodes()
            .into_iter()
            .map(|(node, scroll_x, scroll_y, reach_x, reach_y)| {
                crate::driver::ScrollSnapshot {
                    node,
                    scroll_x,
                    scroll_y,
                    reach_x,
                    reach_y,
                }
            })
            .collect();
        crate::driver::StateSnapshot {
            focused_node: core.focused(),
            hovered_node: core.hovered(),
            captured_node: core.captured(),
            selection,
            carets,
            scrolls,
            render_nodes: core.len() as u32,
            logical_nodes: pstats.logical_nodes,
            stylesheets: pstats.stylesheets,
            listeners: pstats.listeners,
            watchers: pstats.watchers,
            svg_cache: core.svg_cache_len() as u32,
            images: core.images_len() as u32,
            platform_gc_heap_bytes: platform_gc,
            app_gc_heap_bytes: self.app_gc_heap_bytes.load(Ordering::Relaxed),
            rss_kb: crate::driver::current_rss_kb(),
        }
    }

    /// Current host environment facts from [`RenderCore`].
    pub fn env(&self) -> crate::ui::types::HostEnv {
        self.core.lock().unwrap().env()
    }

    /// Update host environment facts (dark mode, reduced motion, contrast, text scale).
    pub fn set_env(&mut self, env: crate::ui::types::HostEnv) -> bool {
        let (changed, updates) = {
            let mut rt = self.platform.lock().unwrap();
            let changed = rt.set_env(env).unwrap_or(false);
            let updates = rt.take_watcher_updates().unwrap_or_default();
            (changed, updates)
        };
        self.watchers.flush(updates);
        changed
    }

    /// Update active keyboard modifiers for subsequent pointer events.
    pub fn set_modifiers(&mut self, modifiers: crate::ui::events::Modifiers) {
        self.platform.lock().unwrap().set_modifiers(modifiers);
    }

    /// Give the dispatcher thread the calls an input or a frame led to.
    fn hand_over(&self, deliveries: Vec<Delivery>) {
        if !deliveries.is_empty() {
            self.send(Input::Pointer(deliveries));
        }
    }

    /// Give the dispatcher thread something to deliver.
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
}

/// Spawn a worker thread for one component instance and wait until it calls
/// `ready()` (or fails).
fn spawn_component(
    engine: &Engine,
    component: Component,
    display: String,
    state: UiHostState,
    grant_browser: bool,
    capabilities: Capabilities,
) -> Result<ComponentHandle> {
    let ready = state.ready.clone();
    let channel = state.channel.clone();
    let (failed_tx, failed_rx) = mpsc::channel::<anyhow::Error>();
    let (stop_tx, stop_rx) = oneshot::channel::<()>();

    let engine = engine.clone();
    let thread_display = display.clone();
    let thread_name = if grant_browser {
        "zenafx-chrome"
    } else if channel.is_some() {
        "zenafx-microapp"
    } else {
        "zenafx-component"
    };
    let thread = std::thread::Builder::new()
        .name(thread_name.into())
        .stack_size(COMPONENT_THREAD_STACK_SIZE)
        .spawn(move || {
            if let Err(e) = run_component(
                &engine,
                component,
                state,
                &thread_display,
                grant_browser,
                &capabilities,
                stop_rx,
            ) {
                log::error!("{thread_display} stopped: {e:?}");
                if let Some(ref ch) = channel {
                    ch.report_trapped(format!("{e:#}"));
                }
                let _ = failed_tx.send(e);
            }
        })
        .map_err(|e| anyhow!("could not start the component thread: {e}"))?;

    let mut handle = ComponentHandle {
        stop: Some(stop_tx),
        cancelled: Arc::new(AtomicBool::new(false)),
        ready: ready.clone(),
        thread: Some(thread),
    };

    let deadline = std::time::Instant::now() + INSTALL_TIMEOUT;
    loop {
        if let Ok(e) = failed_rx.try_recv() {
            return Err(e);
        }
        if ready.load(Ordering::Acquire) {
            return Ok(handle);
        }
        if std::time::Instant::now() > deadline {
            handle.signal_stop();
            return Err(anyhow!(
                "{display} did not call `ready` within {INSTALL_TIMEOUT:?}, so the \
                 host never learned its tree was complete"
            ));
        }
        std::thread::sleep(INSTALL_POLL);
    }
}

/// Spawn the dedicated thread that offers pointer and keyboard inputs to
/// listener streams one at a time across all running components.
fn spawn_input_dispatcher(
    listeners: Listeners,
    platform: Arc<Mutex<PlatformRuntime>>,
    wake: Arc<Mutex<Option<Wake>>>,
    mut deliveries: UnboundedReceiver<Input>,
    undelivered: Arc<AtomicU32>,
) -> Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("zenafx-input".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("could not create input dispatcher runtime");
            rt.block_on(async move {
                while let Some(input) = deliveries.recv().await {
                    match input {
                        Input::Pointer(input) => {
                            deliver(&listeners, &platform, &wake, &input).await;
                        }
                        Input::Key(key) => {
                            deliver_key(&listeners, &platform, &wake, key).await;
                        }
                    }
                    undelivered.fetch_sub(1, Ordering::Relaxed);
                }
            });
        })
        .map_err(|e| anyhow!("could not start the input dispatcher thread: {e}"))
}

/// Instantiate and run one component until `stop` resolves or `main` traps.
fn run_component(
    engine: &Engine,
    component: Component,
    state: UiHostState,
    display: &str,
    grant_browser: bool,
    capabilities: &Capabilities,
    stop: oneshot::Receiver<()>,
) -> Result<()> {
    let has_devtools = state.devtools.is_some();
    let has_channel = state.channel.is_some();
    let mut linker: Linker<UiHostState> = Linker::new(engine);
    add_host_to_linker(&mut linker)?;
    add_capabilities_to_linker(&mut linker, capabilities)?;
    if grant_browser {
        add_browser_to_linker(&mut linker)?;
    }
    if has_devtools {
        add_devtools_to_linker(&mut linker)?;
    }
    if has_channel {
        add_embedded_channel_to_linker(&mut linker)?;
    } else if !grant_browser && !has_devtools {
        // Only top-level application components may import `wasi:http/*`
        // (backed by fail-closed `ScopedHttpHooks`). Embedded micro-apps
        // (`has_channel`), browser chrome, and DevTools stay strictly
        // zero-network-capability.
        add_http_to_linker(&mut linker)?;
    }

    let entries = state.guest_entries.clone();
    let app_gc_heap_bytes = state.app_gc_heap_bytes.clone();
    let has_limits = state.store_limits.is_some();
    let mut store = Store::new(engine, state);
    if has_limits {
        store.limiter(|s| s.store_limits.as_mut().unwrap());
    }
    let _ = zena_runtime::engine::reserve_gc_heap_or(&mut store, 16);
    app_gc_heap_bytes.store(store.gc_heap_capacity() as u64, Ordering::Relaxed);
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| anyhow!("could not create a tokio runtime: {e}"))?;

    rt.block_on(async {
        let instance = linker
            .instantiate_async(&mut store, &component)
            .await
            .map_err(|e| anyhow!("could not instantiate {display}: {e:?}"))?;
        app_gc_heap_bytes.store(store.gc_heap_capacity() as u64, Ordering::Relaxed);

        let app = instance
            .get_export_index(&mut store, None, APP)
            .ok_or_else(|| anyhow!("{display} does not export {APP}"))?;
        let main_idx = instance
            .get_export_index(&mut store, Some(&app), "main")
            .ok_or_else(|| anyhow!("{display} exports no `main`"))?;
        let main = instance
            .get_typed_func::<(), ()>(&mut store, &main_idx)
            .map_err(|e| anyhow!("{display}'s `main` has the wrong type: {e:?}"))?;

        let trap = store
            .run_concurrent(async |accessor| {
                let entry = async {
                    entries.fetch_add(1, Ordering::Relaxed);
                    match main.call_concurrent(accessor, ()).await {
                        Err(e) => anyhow!("{display}'s `main` trapped: {e:?}"),
                        Ok(()) => std::future::pending().await,
                    }
                };
                tokio::select! {
                    trapped = entry => Some(trapped),
                    _ = stop => None,
                }
            })
            .await
            .map_err(|e| anyhow!("{display} trapped: {e:?}"))?;
        match trap {
            Some(e) => Err(e),
            None => Ok(()),
        }
    })
}

/// Write one input's events to the streams of the listeners it reaches.
///
/// A `down`, `up` or `move` goes to one listener at a time. The next is
/// offered it only once this one has answered, by dropping the reply that
/// came with it, and not at all if the answer was to stop. The wait is on
/// the component and has no limit, as a call into it would have none: a
/// component that does not read its streams stalls its own input and nobody
/// else's, because this is its own thread.
///
/// A listener whose answer is to capture the pointer has it captured here,
/// as soon as the answer arrives. Capturing the pointer can change its node's
/// state style, which asks the window for a frame.
///
/// `enter` and `leave` are written without waiting. Nothing a listener does
/// with one changes who else hears it.
async fn deliver(
    listeners: &Listeners,
    platform: &Mutex<PlatformRuntime>,
    wake: &Mutex<Option<Wake>>,
    input: &[Delivery],
) {
    for delivery in input {
        for call in &delivery.calls {
            if !delivery.stops_when_handled {
                listeners.offer(
                    call.listener,
                    Offered {
                        event: Heard::Pointer(call.event),
                        answered: None,
                    },
                );
                continue;
            }
            let (answered, answer) = tokio::sync::oneshot::channel();
            let offered = Offered {
                event: Heard::Pointer(call.event),
                answered: Some(answered),
            };
            // A listener whose stream has gone, or goes before it answers,
            // stopped nothing and captures nothing.
            if !listeners.offer(call.listener, offered) {
                continue;
            }
            let answer = answer.await.unwrap_or_default();
            if answer.capture {
                let (restyled, cancel_deliveries) = {
                    let mut rt = platform.lock().unwrap();
                    let (restyled, captured) = rt
                        .capture_listener(call.listener)
                        .unwrap_or((false, false));
                    let cancel_deliveries = if !captured {
                        let target = rt.capture_target(call.listener).ok().flatten();
                        let pos = rt.core().lock().unwrap().pointer_pos();
                        rt.route_pointer_with_capture(
                            crate::ui::events::PointerKind::Cancel,
                            target,
                            pos.0,
                            pos.1,
                            0,
                            0,
                            true,
                        )
                        .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    (restyled, cancel_deliveries)
                };
                for d in &cancel_deliveries {
                    for c in &d.calls {
                        listeners.offer(
                            c.listener,
                            Offered {
                                event: Heard::Pointer(c.event),
                                answered: None,
                            },
                        );
                    }
                }
                if let (true, Some(wake)) = (restyled, wake.lock().unwrap().as_ref()) {
                    wake();
                }
            }
            if answer.stop_propagation {
                break;
            }
        }
    }
}

async fn deliver_key(
    listeners: &Listeners,
    platform: &Mutex<PlatformRuntime>,
    wake: &Mutex<Option<Wake>>,
    key: KeyDelivery,
) {
    let mut prevented = false;
    for listener in &key.listeners {
        let (answered, answer) = tokio::sync::oneshot::channel();
        let offered = Offered {
            event: Heard::Key(key.event.clone()),
            answered: Some(answered),
        };
        if !listeners.offer(*listener, offered) {
            continue;
        }
        let answer = answer.await.unwrap_or_default();
        prevented |= answer.prevent_default;
        if answer.stop_propagation {
            break;
        }
    }
    if prevented {
        return;
    }
    let owed = platform
        .lock()
        .unwrap()
        .act_on_key(&key.event)
        .unwrap_or(false);
    if owed && let Some(wake) = wake.lock().unwrap().as_ref() {
        wake();
    }
}

/// What the window's thread hands the component's thread to deliver.
enum Input {
    /// What a pointer input, or a frame, found for the pointer's listeners.
    Pointer(Vec<Delivery>),
    /// A key, and the listeners it reaches.
    Key(KeyDelivery),
}

impl Scene for GuestScene {
    /// Solve and paint the tree the component installed.
    ///
    /// Never enters the component: the worker thread drives it, and this reads
    /// the tree the component writes. So a resize costs a solve and a paint.
    ///
    /// A frame can find that the tree moved under a pointer that did not. It
    /// draws what the pointer is over now, and the `enter` and `leave` calls
    /// that follow from it go to the component's thread as an input's do.
    fn frame(&mut self, frame: FrameEvent) -> Vec<Command> {
        let size = Size {
            width: frame.width as f32,
            height: frame.height as f32,
        };
        let (commands, owed, updates, dismissals) = {
            let mut rt = self.platform.lock().unwrap();
            let (commands, _, _, owed) = rt.draw_with_owed(size).unwrap_or_else(|e| {
                log::error!("platform draw failed: {e:?}");
                (Vec::new(), Vec::new(), Vec::new(), Vec::new())
            });
            let updates = rt.take_watcher_updates().unwrap_or_default();
            let dismissals = rt.take_overlay_dismissals().unwrap_or_default();
            (commands, owed, updates, dismissals)
        };
        if !updates.is_empty() {
            self.watcher_updates_frame
                .fetch_add(updates.len() as u32, Ordering::Relaxed);
        }
        self.watchers.flush(updates);
        self.watchers.flush_overlays(dismissals);
        self.hand_over(owed);
        commands
    }

    fn with_frame_text(&mut self, frame: FrameEvent, f: &mut dyn FnMut(&[Command], &TextEngine)) {
        self.with_frame(frame, |commands, text| f(commands, text));
    }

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
        self.with_frame_blits(frame, |commands, blits, scrollers, text| {
            f(commands, blits, scrollers, text)
        });
    }

    fn text(&self) -> Arc<Mutex<TextEngine>> {
        self.text.clone()
    }

    fn background(&self) -> Color {
        self.background
    }

    fn pointer(&mut self, input: PointerInput) -> bool {
        let (deliveries, restyled, updates, dismissals) = {
            let mut rt = self.platform.lock().unwrap();
            let (deliveries, restyled) = rt.pointer(input).unwrap_or_else(|e| {
                log::error!("platform pointer failed: {e:?}");
                (Vec::new(), false)
            });
            let updates = rt.take_watcher_updates().unwrap_or_default();
            let dismissals = rt.take_overlay_dismissals().unwrap_or_default();
            (deliveries, restyled, updates, dismissals)
        };
        if !updates.is_empty() {
            self.watcher_updates_frame
                .fetch_add(updates.len() as u32, Ordering::Relaxed);
        }
        self.watchers.flush(updates);
        self.watchers.flush_overlays(dismissals);
        self.hand_over(deliveries);
        restyled
    }

    fn key(&mut self, event: KeyEvent) -> bool {
        let copies = event.is_shortcut('c') || event.is_shortcut('x');
        let pasted = match event.is_shortcut('v') {
            true => self.clipboard.read(),
            false => None,
        };
        if copies {
            let selected = self.core.lock().unwrap().selected_text();
            if let Some(selected) = selected {
                self.clipboard.write(&selected);
            }
        }
        let mut owed = self.dispatch(event);
        if let Some(text) = pasted {
            owed |= self.dispatch(KeyEvent {
                down: true,
                key: "Paste".to_owned(),
                code: String::new(),
                modifiers: Default::default(),
                repeat: false,
                text: Some(text),
            });
        }
        owed
    }

    fn woken_by(&mut self, wake: Wake) {
        *self.wake.lock().unwrap() = Some(wake);
    }

    fn set_modifiers(&mut self, modifiers: crate::ui::events::Modifiers) {
        GuestScene::set_modifiers(self, modifiers);
    }

    fn set_env(&mut self, env: crate::ui::types::HostEnv) -> bool {
        GuestScene::set_env(self, env)
    }

    /// The cursor the tree names for what the pointer is over.
    fn cursor(&self) -> Cursor {
        self.core.lock().unwrap().cursor()
    }

    /// A component owes another frame while its tree is dirty.
    fn wants_another_frame(&self) -> bool {
        self.core.lock().unwrap().dirty
    }

    fn perf_snapshot(
        &self,
        frame_index: u64,
        width: u32,
        height: u32,
        scale: f32,
        raster_us: u64,
        present_us: u64,
        dirty_rects: usize,
        scroll_blits: usize,
        damage_px: u64,
        tile_reallocs: usize,
        paint_cache_hits: u64,
    ) -> Option<crate::driver::FramePerf> {
        let (solves, stats) = self.render_stats();
        let extras = self.take_frame_extras(
            dirty_rects,
            scroll_blits,
            damage_px,
            tile_reallocs,
            paint_cache_hits,
        );
        Some(crate::driver::FramePerf::from_parts(
            frame_index,
            width,
            height,
            scale,
            solves,
            stats,
            raster_us,
            present_us,
            self.guest_entries(),
            self.writes(),
            self.events_delivered(),
            extras,
        ))
    }

    fn inspect_hover(&mut self, x: f32, y: f32) -> bool {
        self.inspect_hover_measure(x, y, false)
    }

    fn inspect_hover_measure(&mut self, x: f32, y: f32, measure: bool) -> bool {
        let ctrl_opt = self.devtools.lock().unwrap().clone();
        if let Some(ctrl) = ctrl_opt {
            return ctrl.set_target_hover(x, y, measure);
        }
        let target = self.hit_test(x, y);
        let selected = self.core.lock().unwrap().inspect_state().selected;
        self.set_inspect_state(zenafx_render::core::InspectOverlayState {
            hovered: target,
            selected,
            measure,
        })
    }

    fn inspect_click(&mut self, x: f32, y: f32) -> Option<String> {
        let target = {
            let ctrl_opt = self.devtools.lock().unwrap().clone();
            if let Some(ctrl) = ctrl_opt {
                ctrl.click_target(x, y)
            } else {
                let target = self.hit_test(x, y);
                if let Some(tid) = target {
                    let measure = self.core.lock().unwrap().inspect_state().measure;
                    self.set_inspect_state(zenafx_render::core::InspectOverlayState {
                        hovered: Some(tid),
                        selected: Some(tid),
                        measure,
                    });
                }
                target
            }
        }?;
        self.format_inspect_node(target)
    }

    fn clear_inspect(&mut self) -> bool {
        let changed = self.set_inspect_state(zenafx_render::core::InspectOverlayState::default());
        if let Some(ctrl) = self.devtools.lock().unwrap().as_ref() {
            ctrl.inspect_enabled.store(false, Ordering::Relaxed);
            ctrl.measure_enabled.store(false, Ordering::Relaxed);
            ctrl.notify_state(false);
        }
        changed
    }

    fn set_inspect_mode(&mut self, enabled: bool, measure: bool) {
        let ctrl = self.devtools_controller();
        ctrl.set_inspect_mode(enabled, measure);
    }

    fn is_inspect_enabled(&self) -> bool {
        self.devtools
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|c| c.inspect_enabled.load(Ordering::Relaxed))
    }

    fn record_frame_telemetry(
        &self,
        frame_index: u64,
        width: u32,
        height: u32,
        scale: f32,
        raster_us: u64,
        present_us: u64,
        dirty_rects: usize,
        scroll_blits: usize,
        cache_hits: u64,
    ) {
        let cur_writes = self.writes.load(Ordering::Relaxed);
        let prev_writes = self.last_notified_writes.swap(cur_writes, Ordering::Relaxed);
        if let Some(ctrl) = self.devtools.lock().unwrap().as_ref() {
            let style_us = self.platform.lock().unwrap().take_style_us();
            ctrl.update_telemetry(devtools::ViewportTelemetry {
                width,
                height,
                scale,
                frame_index,
                guest_us: 0,
                style_us,
                raster_us,
                present_us,
                dirty_rects: dirty_rects as u32,
                scroll_blits: scroll_blits as u32,
                paint_cache_hits: cache_hits,
            });
            if cur_writes != prev_writes {
                ctrl.notify_state(true);
            }
        }
    }

    fn open_devtools(
        &mut self,
        devtools_path: &Path,
        dock_mode: devtools::DevToolsDockMode,
    ) -> Result<Option<Box<dyn Scene>>> {
        let ctrl = self.devtools_controller();
        ctrl.set_dock_mode(dock_mode);
        let engine = engine(false)?;
        let scene = GuestScene::load_devtools(&engine, devtools_path, ctrl)?;
        Ok(Some(Box::new(scene)))
    }

    fn devtools_dock_mode(&self) -> devtools::DevToolsDockMode {
        self.devtools
            .lock()
            .unwrap()
            .as_ref()
            .map(|c| c.get_dock_mode())
            .unwrap_or(devtools::DevToolsDockMode::Right)
    }

    fn set_devtools_host_relayout(&mut self, cb: Box<dyn Fn() + Send + Sync>) {
        self.devtools_controller().set_host_relayout(cb);
    }

    fn a11y_snapshot(&self, window_title: &str) -> Option<crate::ui::a11y::A11ySnapshot> {
        let core = self.core.lock().unwrap();
        Some(crate::ui::a11y::A11ySnapshot::from_core(&core, window_title))
    }

    fn a11y_action(&mut self, request: &accesskit::ActionRequest) -> bool {
        crate::ui::a11y::dispatch_action(self, request)
    }
}

impl crate::ui::a11y::A11yActionTarget for GuestScene {
    fn inspect_tree(&self) -> Vec<zenafx_render::core::RenderNodeInspect> {
        self.inspect_render_tree()
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<u32> {
        GuestScene::hit_test(self, x, y)
    }

    fn click_at(&mut self, x: f32, y: f32) -> bool {
        let mut redraw = Scene::pointer(self, PointerInput::Moved { x, y });
        redraw |= Scene::pointer(
            self,
            PointerInput::Button {
                x,
                y,
                button: 0,
                down: true,
            },
        );
        redraw |= Scene::pointer(
            self,
            PointerInput::Button {
                x,
                y,
                button: 0,
                down: false,
            },
        );
        redraw
    }

    fn click_node(&mut self, id: u32) -> bool {
        let mut redraw = self.focus_node(Some(id));
        let down = self
            .platform
            .lock()
            .unwrap()
            .route_pointer_to(crate::ui::events::PointerKind::Down, Some(id), 0.0, 0.0, 0, 1)
            .unwrap_or_default();
        let up = self
            .platform
            .lock()
            .unwrap()
            .route_pointer_to(crate::ui::events::PointerKind::Up, Some(id), 0.0, 0.0, 0, 1)
            .unwrap_or_default();
        self.hand_over(down);
        self.hand_over(up);
        redraw |= self.core.lock().unwrap().dirty;
        redraw
    }

    fn focus_node(&mut self, id: Option<u32>) -> bool {
        let (events, updates, dirty) = {
            let mut rt = self.platform.lock().unwrap();
            let events = rt.core().lock().unwrap().focus(id);
            let restyled = rt.on_core_events(events).unwrap_or(false);
            let updates = rt.take_watcher_updates().unwrap_or_default();
            let dirty = restyled || rt.core().lock().unwrap().dirty;
            (dirty, updates, rt.core().lock().unwrap().dirty)
        };
        self.watchers.flush(updates);
        events || dirty
    }

    fn set_scroll(&mut self, id: u32, x: f32, y: f32) -> bool {
        let mut core = self.core.lock().unwrap();
        core.set_scroll(id, x, y);
        core.dirty
    }

    fn set_text_value(&mut self, id: u32, value: &str) -> bool {
        let mut redraw = self.focus_node(Some(id));
        redraw |= Scene::key(
            self,
            KeyEvent {
                down: true,
                key: "a".to_owned(),
                code: "KeyA".to_owned(),
                modifiers: crate::ui::events::Modifiers {
                    control: true,
                    ..Default::default()
                },
                repeat: false,
                text: None,
            },
        );
        if value.is_empty() {
            redraw |= Scene::key(
                self,
                KeyEvent {
                    down: true,
                    key: "Backspace".to_owned(),
                    code: "Backspace".to_owned(),
                    modifiers: Default::default(),
                    repeat: false,
                    text: None,
                },
            );
        } else {
            redraw |= Scene::key(
                self,
                KeyEvent {
                    down: true,
                    key: "Paste".to_owned(),
                    code: String::new(),
                    modifiers: Default::default(),
                    repeat: false,
                    text: Some(value.to_owned()),
                },
            );
        }
        redraw
    }

    fn set_numeric_value(&mut self, id: u32, value: f64) -> bool {
        let mut core = self.core.lock().unwrap();
        let Some(inspect) = core.inspect_node(id) else {
            return false;
        };
        let Some(mut sem) = inspect.semantics else {
            return false;
        };
        let mut v = value;
        if let Some(min) = sem.value_min
            && min.is_finite()
        {
            v = v.max(f64::from(min));
        }
        if let Some(max) = sem.value_max
            && max.is_finite()
        {
            v = v.min(f64::from(max));
        }
        if !v.is_finite() {
            return false;
        }
        sem.value_now = Some(v as f32);
        let mut text = self.text.lock().unwrap();
        core.apply(
            &[zenafx_render::core::RenderOp::SetSemantics(
                zenafx_render::core::SemanticsOp {
                    id,
                    semantics: Some(sem),
                },
            )],
            &mut text,
        );
        true
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use super::*;
    use crate::ui::events::Modifiers;
    use crate::ui::scene::{NodeDef, NodeStyle};
    use crate::ui::types::{Layout, OwnBox};
    use listeners::{Answer, KeyDeliveryRecord};

    /// A platform runtime with one focusable node that does not yet have focus.
    fn focusable_platform() -> Arc<Mutex<PlatformRuntime>> {
        let eng = engine(false).expect("engine");
        let mut rt = PlatformRuntime::load_default(&eng).expect("platform.wasm");
        let root = rt.root().unwrap();
        rt.render(
            root,
            TemplateRef::Fresh(TemplateDef {
                id: 1,
                nodes: vec![NodeDef {
                    own_box: OwnBox::default(),
                    layout: Layout::default(),
                    style: NodeStyle::Nothing,
                    first_child: 0,
                    child_count: 0,
                    is_slot: false,
                    cursor: None,
                    focusable: true,
                    editable: false,
                    unselectable: false,
                    semantics: None,
                }],
                bindings: vec![],
            }),
            vec![],
        )
        .unwrap();
        Arc::new(Mutex::new(rt))
    }

    /// Deliver `Tab` to one key listener for each of `answers`, in that
    /// order, each giving its answer to every key it is offered. Returns
    /// whether the focus moved, and how many keys each listener was offered.
    fn tab_answered_with(answers: &[Answer]) -> (bool, Vec<u32>) {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("a runtime");
        runtime.block_on(async {
            let platform = focusable_platform();
            let core = platform.lock().unwrap().core().clone();
            let listeners = Listeners::default();
            let mut ids = Vec::new();
            let mut heard = Vec::new();
            for answer in answers.iter().copied() {
                let (id, mut stream) = listeners.open::<KeyDeliveryRecord>(platform.clone());
                let count = Arc::new(AtomicU32::new(0));
                ids.push(id);
                heard.push(count.clone());
                tokio::spawn(async move {
                    while let Some(offered) = stream.next_offered().await {
                        count.fetch_add(1, Ordering::Relaxed);
                        if let Some(answered) = offered.answered {
                            let _ = answered.send(answer);
                        }
                    }
                });
            }
            let tab = KeyEvent {
                down: true,
                key: "Tab".to_owned(),
                code: "Tab".to_owned(),
                modifiers: Modifiers::default(),
                repeat: false,
                text: None,
            };
            let key = KeyDelivery {
                event: tab,
                listeners: ids,
            };
            deliver_key(&listeners, &platform, &Mutex::new(None), key).await;
            let moved = core.lock().unwrap().has_focus();
            let heard = heard.iter().map(|n| n.load(Ordering::Relaxed)).collect();
            (moved, heard)
        })
    }

    /// Listeners that pass a key on are each offered it, and the host then
    /// does what it does with the key.
    #[test]
    fn a_key_every_listener_passes_on_is_acted_on() {
        let pass = Answer::default();
        assert_eq!(tab_answered_with(&[pass, pass]), (true, vec![1, 1]));
    }

    /// Stopping propagation keeps the key from later listeners and changes
    /// nothing else: the focus still moves.
    #[test]
    fn stopping_propagation_does_not_prevent_the_default() {
        let stop = Answer {
            stop_propagation: true,
            ..Answer::default()
        };
        assert_eq!(
            tab_answered_with(&[stop, Answer::default()]),
            (true, vec![1, 0])
        );
    }

    /// Preventing the default keeps the focus where it is, and later
    /// listeners are still offered the key.
    #[test]
    fn preventing_the_default_does_not_stop_propagation() {
        let prevent = Answer {
            prevent_default: true,
            ..Answer::default()
        };
        assert_eq!(
            tab_answered_with(&[prevent, Answer::default()]),
            (false, vec![1, 1])
        );
    }

    #[test]
    fn engine_is_shared_per_debug_setting_and_caches_components() {
        let a = engine(false).expect("release engine");
        let b = engine(false).expect("release engine");
        assert!(Engine::same(&a, &b));

        let dbg = engine(true).expect("debug engine");
        assert!(!Engine::same(&a, &dbg));

        let platform_wasm = platform::repo_package_dir().join("out/platform.wasm");
        if platform_wasm.exists() {
            let first = load_component_cached(&a, &platform_wasm).expect("first cached load");
            let second = load_component_cached(&b, &platform_wasm).expect("second cached load");
            assert!(
                zenafx_cwasm_path(&platform_wasm, false).exists(),
                "expected beside-the-file .zenafx.cwasm cache"
            );
            // Both loads produce valid instantiable components for the shared engine.
            let _ = PlatformRuntime::from_component(&a, &first).expect("instantiate first");
            let _ = PlatformRuntime::from_component(&b, &second).expect("instantiate second");
        }
    }

    #[test]
    fn component_stack_limits_provide_arm64_headroom() {
        assert_eq!(COMPONENT_MAX_WASM_STACK, 4 * 1024 * 1024);
        assert_eq!(COMPONENT_ASYNC_STACK_SIZE, 8 * 1024 * 1024);
        assert_eq!(COMPONENT_THREAD_STACK_SIZE, 8 * 1024 * 1024);
        assert!(COMPONENT_MAX_WASM_STACK < COMPONENT_ASYNC_STACK_SIZE);
        let _ = engine(false).expect("release engine with raised stack limits");
    }

    #[test]
    fn embed_mount_bytes_rejects_invalid_header_and_surfaces_async_compile_error() {
        let eng = engine(false).expect("engine");
        let mut rt = PlatformRuntime::load_default(&eng).expect("platform.wasm");
        let root = rt.root().expect("root node");
        let shared = SharedHost::new(rt);
        let embedded_apps = Arc::new(Mutex::new(HashMap::new()));
        let controller = EmbedController::new(eng, shared, embedded_apps);

        let err = controller
            .mount_bytes(
                root,
                b"not-wasm".to_vec(),
                MountOptions {
                    init_data: vec![],
                    title: Some("bad-header".to_owned()),
                },
            )
            .err()
            .expect("invalid header should fail synchronously");
        assert!(
            err.contains("invalid WebAssembly binary header"),
            "unexpected error: {err}"
        );

        // Valid `\0asm` magic followed by a corrupt body: `mount_bytes` must
        // return promptly and surface the compile error through `wait()`.
        let started = std::time::Instant::now();
        let handle = controller
            .mount_bytes(
                root,
                vec![0x00, 0x61, 0x73, 0x6d, 0xff, 0xff, 0xff, 0xff, 0xde, 0xad],
                MountOptions {
                    init_data: vec![],
                    title: Some("corrupt-worker".to_owned()),
                },
            )
            .expect("mount_bytes should return handle immediately");
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "mount_bytes blocked for {:?}",
            started.elapsed()
        );

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        let exit = runtime.block_on(async {
            let mut rx = handle.exit_watcher();
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    if let Some(exit) = rx.borrow_and_update().clone() {
                        return exit;
                    }
                    rx.changed().await.expect("exit watch open");
                }
            })
            .await
            .expect("worker trap exit reported")
        });
        assert_eq!(exit.kind, embed::EmbedExitKind::Trapped);
        assert!(
            exit.message.contains("corrupt-worker"),
            "expected worker label & compile error in message, got: {}",
            exit.message
        );
    }

    #[test]
    fn embed_close_does_not_block_on_busy_worker_thread() {
        let embedded_apps: Arc<Mutex<HashMap<u32, ComponentHandle>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let release = Arc::new(AtomicBool::new(false));
        let release_worker = Arc::clone(&release);
        let cancelled = Arc::new(AtomicBool::new(false));
        let (stop_tx, _stop_rx) = oneshot::channel::<()>();
        let worker = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while !release_worker.load(Ordering::Acquire) && std::time::Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        embedded_apps.lock().unwrap().insert(
            1,
            ComponentHandle {
                stop: Some(stop_tx),
                cancelled: Arc::clone(&cancelled),
                ready: Arc::new(AtomicBool::new(false)),
                thread: Some(worker),
            },
        );

        let (incoming_tx, incoming_rx) = unbounded_channel::<Vec<u8>>();
        let (outgoing_tx, outgoing_rx) = unbounded_channel::<Vec<u8>>();
        let (exit_tx, exit_rx) = tokio::sync::watch::channel(None);
        let channel = Arc::new(ChannelState::new(
            vec![],
            incoming_rx,
            outgoing_tx,
            Arc::new(AtomicBool::new(false)),
            exit_tx,
        ));
        let registry = Arc::clone(&embedded_apps);
        let stop_cb = Box::new(move || {
            if let Some(mut removed) = registry.lock().unwrap().remove(&1) {
                removed.detach_stop();
            }
        });
        let handle = EmbeddedAppHandle::new(1, incoming_tx, outgoing_rx, exit_rx, channel, stop_cb);

        let started = std::time::Instant::now();
        handle.close();
        let elapsed = started.elapsed();
        release.store(true, Ordering::Release);

        assert!(
            elapsed < Duration::from_millis(200),
            "close() blocked caller thread for {elapsed:?}"
        );
        assert!(cancelled.load(Ordering::Acquire));
        assert!(embedded_apps.lock().unwrap().is_empty());
        let exit = handle
            .exit_watcher()
            .borrow()
            .clone()
            .expect("close should report Closed exit");
        assert_eq!(exit.kind, embed::EmbedExitKind::Closed);
    }
}
