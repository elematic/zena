//! Host side of a Zena component: WASI 0.3 through `wasmtime-wasi`, plus
//! the `zena:host` interfaces the `zena-component` target imports —
//! stack traces for `Error`, process spawning behind `zena:process`, and
//! running other components and core modules behind `zena:wasm` (a core
//! module runs with no imports; see [`crate::core_module`]). The WIT is
//! `packages/stdlib/zena/host-wit/host.wit`; the guest side is the
//! standard library's `component.zena` files for those modules.
//!
//! A component's `main` may be an async export, so calling it goes
//! through wasmtime's concurrent machinery: [`run_main`] builds a
//! current-thread tokio runtime around the instantiation and the call.
//! Everything blocking a program does — reading a file, waiting on a
//! child — blocks inside that call, which the Component Model allows a
//! call to an async export to do.
//!
//! Spawning processes and running programs are granted together, and
//! loading extensions ([`crate::extensions`]) on its
//! own ([`crate::Grant`]); without a grant, the guest's calls trap with
//! an explanation.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use wasmtime::component::{Component, HasSelf, Instance, Linker, Resource, ResourceTable, Val};
use wasmtime::error::Context as _;
use wasmtime::{AsContextMut, Engine, Result, Store, StoreContextMut, Trap, UpdateDeadline, format_err};
use wasmtime_wasi::cli::{IsTerminal, StdinStream, StdoutStream};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

use crate::engine::{EPOCH_TICK, NO_DEADLINE};
use crate::{Grant, PathMap};

pub(crate) mod bindings {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "zena:runtime/command",
        imports: {
            default: trappable,
            "zena:host/process.[method]process.wait": async | trappable | store,
            "zena:host/process.[method]process.read-line": async | trappable | store,
            "zena:host/process.[method]process.stop": async | trappable | store,
            "zena:host/process.wait-signal": async | trappable | store,
            "zena:host/wasm.[method]run.wait": async | trappable | store,
            "zena:wasm/run.[method]run.wait": async | trappable | store,
            "zena:wasm/run-interactive.[method]session.stdout": trappable | store,
            "zena:wasm/run-interactive.[method]session.stderr": trappable | store,
            "zena:wasm/run-interactive.[method]session.raw-mode-events": trappable | store,
            "zena:wasm/run-interactive.[method]session.write-stdin": async | trappable | store,
            "zena:wasm/run-interactive.[method]session.wait": async | trappable | store,
            "zena:wasm/vfs.[method]bridge.next-request": async | trappable | store,
            "zena:host/http-server.[method]server.listen": async | trappable | store,
            "zena:host/http-server.[static]response-writer.respond": trappable | store,
            "zena:host/extensions.load": async | trappable | store,
            "zena:host/extensions.load-trusted": async | trappable | store,
            "zena:host/extensions.drop": trappable | store,
            "zena:host/channels.[method]sender.send": async | trappable | store,
            "zena:host/channels.[method]receiver.receive": async | trappable | store,
            "zena:host/workers.[method]worker.wait": async | trappable | store,
            "zena:host/workers.stopped": async | trappable | store,
        },
        with: {
            "zena:host/process.command": super::CommandState,
            "zena:host/process.process": super::ProcessState,
            "zena:host/wasm.run": super::RunState,
            "zena:wasm/run.run": super::RunState,
            "zena:wasm/run-interactive.session": super::SessionState,
            "zena:wasm/vfs.bridge": crate::vfs::VfsBridgeHandle,
            "zena:host/http-server.server": super::ServerState,
            "zena:host/http-server.response-writer": super::ResponseWriterState,
            "zena:host/terminal.raw-mode": crate::terminal::RawMode,
            "zena:host/channels.sender": crate::workers::SenderState,
            "zena:host/channels.receiver": crate::workers::ReceiverState,
            "zena:host/workers.worker": crate::workers::WorkerState,
            "wasi:http/types.request": wasmtime_wasi_http::p3::bindings::http::types::Request,
            "wasi:http/types.response": wasmtime_wasi_http::p3::bindings::http::types::Response,
            "wasi:clocks/system-clock": wasmtime_wasi::p3::bindings::clocks::system_clock,
            "wasi:filesystem/types": crate::vfs::wasi_fs::wasi::filesystem::types,
        },
    });
}

use bindings::zena::host::{extensions, http_server, permissions, process, secrets, terminal, wasm};
use bindings::zena::wasm::{run as wasm_run, run_interactive as wasm_interactive, vfs as wasm_vfs};

/// The most output a captured run keeps from each stream.
const CAPTURE_LIMIT: usize = 64 << 20;

/// How a store answers `zena:host/terminal` calls.
#[derive(Clone)]
pub(crate) enum TerminalBackend {
    /// The host process's real OS terminal (`crate::terminal`).
    Host,
    /// A virtual terminal supplied by an interactive `zena:wasm/run-interactive` session.
    Virtual(Arc<crate::terminal::VirtualTerminal>),
    /// Non-TTY pipes: `stdout-size` returns `None`, `raw-mode.enter` refuses.
    None,
}

/// Interactive session stdio channels inherited by nested `inherit_stdio` runs.
#[derive(Clone)]
pub(crate) struct InheritedStdio {
    stdin: ChannelStdin,
    stdout: ChannelStdout,
    stderr: ChannelStdout,
}

/// The store data of every component this crate runs: the WASI context
/// and resource table `wasmtime-wasi` reads, the grant the host
/// interfaces check, the engine a granted run starts children on, and
/// what `zena:extensions` keeps on each side of a load.
pub struct ComponentState {
    pub wasi: WasiCtx,
    pub http: wasmtime_wasi_http::WasiHttpCtx,
    /// How outgoing requests are sent: the process-wide pooled client
    /// unless the embedder sets other hooks.
    pub http_hooks: crate::http_client::HttpHooks,
    pub table: ResourceTable,
    grant: Option<Grant>,
    pub(crate) engine: Engine,
    /// The component and instance this store runs, once [`run_main`]
    /// has them: what a load checks types against and what a call back
    /// enters.
    pub(crate) component: Option<Component>,
    pub(crate) instance: Option<Instance>,
    /// The extensions this program loaded, by handle minus one; a
    /// dropped one leaves its slot empty so handles are never reused.
    pub(crate) extensions: Vec<Option<crate::extensions::Extension>>,
    /// In an extension's store: where its calls to the program go, by
    /// the task group of the call from the program that is in flight.
    pub(crate) callbacks: crate::extensions::Callbacks,
    /// In an extension's store: the task group running now.
    pub(crate) current_group: crate::extensions::CurrentGroup,
    /// In an extension's store: its own channel, which a call it makes
    /// to another extension names as the caller.
    pub(crate) my_calls: Option<crate::extensions::ExtensionSender>,
    /// This store's proxies to other stores' resources.
    pub(crate) proxies: crate::extensions::Proxies,
    /// In an extension's store: its memory limit, when it has one.
    pub(crate) limits: wasmtime::StoreLimits,
    /// Termination signal state (`SIGINT` / `SIGTERM`) shared with spawned child processes.
    pub(crate) signals: Arc<SignalState>,
    /// Terminal backing `zena:host/terminal` for this component instance.
    pub(crate) terminal: TerminalBackend,
    /// Redirected stdio channels from an enclosing interactive session, forwarded
    /// to nested `zena:wasm/run` children started with `inherit_stdio: true`.
    pub(crate) inherited_stdio: Option<InheritedStdio>,
    /// VFS bridges registered by this component (`zena:wasm/vfs`), keyed by id.
    vfs_bridges: HashMap<u32, Arc<crate::vfs::VfsBridge>>,
    next_vfs_id: u32,
    /// When this component runs with a mounted VFS from its parent, the bridge
    /// and mount table backing `wasi:filesystem@0.3.0` and nested child spawns.
    pub(crate) mounted_vfs: Option<crate::vfs::MountedVfs>,
    /// What builds the store data of this program's workers
    /// (`zena:worker`); without one, its workers fail to start.
    pub(crate) worker_seed: Option<crate::workers::WorkerSeed>,
    /// In a worker's store: the entry number, the start message and the
    /// channel ends its parent started it with, until the worker takes
    /// them.
    pub(crate) worker_connection: Option<(
        u32,
        Vec<u8>,
        crate::workers::ReceiverState,
        crate::workers::SenderState,
    )>,
    /// In a worker's store: the error its entry threw, as the worker
    /// reported it with `fail`: the bytes the program chose and the
    /// error as text.
    pub(crate) worker_failure: Option<(Vec<u8>, String)>,
    /// Whether this store is a worker's.
    pub(crate) is_worker: bool,
    /// In a worker's store: becomes true when the worker's parent asks
    /// it to stop.
    pub(crate) worker_stop: Option<tokio::sync::watch::Receiver<bool>>,
    /// In a worker's store: the worker said, with `cancelled`, that its
    /// entry ended because it was asked to stop.
    pub(crate) worker_cancelled: bool,
}

impl ComponentState {
    pub fn new(engine: &Engine, wasi: WasiCtx, grant: Option<Grant>) -> ComponentState {
        ComponentState {
            wasi,
            http: wasmtime_wasi_http::WasiHttpCtx::new(),
            http_hooks: Default::default(),
            table: ResourceTable::new(),
            grant,
            engine: engine.clone(),
            component: None,
            instance: None,
            extensions: Vec::new(),
            callbacks: Default::default(),
            current_group: Default::default(),
            my_calls: None,
            proxies: Default::default(),
            limits: wasmtime::StoreLimits::default(),
            signals: Arc::new(SignalState::new()),
            terminal: TerminalBackend::Host,
            inherited_stdio: None,
            vfs_bridges: HashMap::new(),
            next_vfs_id: 1,
            mounted_vfs: None,
            worker_seed: None,
            worker_connection: None,
            worker_failure: None,
            is_worker: false,
            worker_stop: None,
            worker_cancelled: false,
        }
    }

    /// Lets the program this store runs start workers: `seed` builds
    /// the store data of each one.
    pub fn with_worker_seed(mut self, seed: crate::workers::WorkerSeed) -> ComponentState {
        self.worker_seed = Some(seed);
        self
    }

    pub(crate) fn with_terminal(mut self, terminal: TerminalBackend) -> ComponentState {
        self.terminal = terminal;
        self
    }

    pub(crate) fn with_inherited_stdio(mut self, stdio: InheritedStdio) -> ComponentState {
        self.inherited_stdio = Some(stdio);
        self
    }

    pub(crate) fn with_vfs(mut self, mounted: crate::vfs::MountedVfs) -> ComponentState {
        self.mounted_vfs = Some(mounted);
        self
    }

    pub(crate) fn register_vfs_bridge(&mut self, bridge: Arc<crate::vfs::VfsBridge>) -> u32 {
        let id = self.next_vfs_id;
        self.next_vfs_id = self.next_vfs_id.wrapping_add(1).max(1);
        self.vfs_bridges.insert(id, bridge);
        id
    }

    pub(crate) fn unregister_vfs_bridge(&mut self, id: u32) {
        self.vfs_bridges.remove(&id);
    }

    pub(crate) fn vfs_bridge(&self, id: u32) -> Option<Arc<crate::vfs::VfsBridge>> {
        self.vfs_bridges.get(&id).cloned()
    }

    /// The grant, when spawning is granted.
    fn granted(&self, what: &str) -> Result<&Grant> {
        match &self.grant {
            Some(grant) if grant.spawn => Ok(grant),
            _ => Err(format_err!(
                "{what} is not enabled for this invocation; zena:process and \
                 zena:wasm need an explicit grant from the host (pass \
                 --allow-spawn or set ZENA_ALLOW_SPAWN=1 to opt in)"
            )),
        }
    }

    /// The grant, when loading extensions is granted.
    pub(crate) fn extensions_granted(&self) -> Result<&Grant> {
        match &self.grant {
            Some(grant) if grant.extensions => Ok(grant),
            _ => Err(format_err!(
                "loading extensions is not enabled for this invocation; \
                 zena:extensions needs an explicit grant from the host (pass \
                 --allow-extensions or set ZENA_ALLOW_EXTENSIONS=1 to opt in)"
            )),
        }
    }
}

impl WasiView for ComponentState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl wasmtime_wasi_http::WasiHttpView for ComponentState {
    fn http(&mut self) -> wasmtime_wasi_http::WasiHttpCtxView<'_> {
        wasmtime_wasi_http::WasiHttpCtxView {
            ctx: &mut self.http,
            table: &mut self.table,
            hooks: &mut self.http_hooks,
        }
    }
}

/// `HasData` projection for embedding [`ComponentState`] inside another
/// host's store data (such as ZenaFX's `UiHostState`).
pub struct ComponentData;

impl wasmtime::component::HasData for ComponentData {
    type Data<'a> = &'a mut ComponentState;
}

/// Bind `zena:host/stack-trace@1.0.0` onto `linker`.
pub fn add_stack_trace_to_linker<T: 'static>(linker: &mut Linker<T>) -> Result<()> {
    // `capture` needs the store, for the backtrace: linked by hand
    // rather than through the generated trait.
    linker
        .instance("zena:host/stack-trace@1.0.0")?
        .func_wrap(
            "capture",
            |store: StoreContextMut<'_, T>, (): ()| -> Result<(String,)> {
                Ok((format!("{}", wasmtime::WasmBacktrace::capture(&store)),))
            },
        )?;
    Ok(())
}

/// Bind `zena:host/wasm@1.0.0` and `zena:wasm/{types,run,run-interactive,vfs}@0.1.0`
/// onto `linker`, projecting store data `T` to its embedded [`ComponentState`].
pub fn add_wasm_to_linker<T: Send + 'static>(
    linker: &mut Linker<T>,
    get: fn(&mut T) -> &mut ComponentState,
) -> Result<()> {
    wasm::add_to_linker::<T, ComponentData>(linker, get)?;
    linker.instance("zena:wasm/types@0.1.0")?;
    wasm_run::add_to_linker::<T, ComponentData>(linker, get)?;
    wasm_interactive::add_to_linker::<T, ComponentData>(linker, get)?;
    wasm_vfs::add_to_linker::<T, ComponentData>(linker, get)?;
    Ok(())
}

/// Redefine `wasi:filesystem/types#[method]descriptor.read-via-stream` with the
/// larger 256 KiB read size on a linker that already holds wasmtime-wasi's p3
/// filesystem.
pub fn add_fs_read_to_linker<T: WasiView + 'static>(linker: &mut Linker<T>) -> Result<()> {
    crate::fs_read::add_to_linker(linker)
}

/// A linker with everything a Zena component imports: WASI 0.3 and the
/// `zena:host` / `zena:wasm` interfaces.
pub fn linker(engine: &Engine) -> Result<Linker<ComponentState>> {
    linker_inner(engine, false)
}

fn linker_inner(engine: &Engine, use_vfs: bool) -> Result<Linker<ComponentState>> {
    let mut linker: Linker<ComponentState> = Linker::new(engine);
    if use_vfs {
        wasmtime_wasi::p3::cli::add_to_linker(&mut linker)?;
        wasmtime_wasi::p3::clocks::add_to_linker(&mut linker)?;
        wasmtime_wasi::p3::random::add_to_linker(&mut linker)?;
        wasmtime_wasi::p3::sockets::add_to_linker(&mut linker)?;
        crate::vfs::add_to_linker(&mut linker)?;
    } else {
        wasmtime_wasi::p3::add_to_linker(&mut linker)?;
        crate::fs_read::add_to_linker(&mut linker)?;
    }
    wasmtime_wasi_http::p3::add_to_linker(&mut linker)?;
    process::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    add_wasm_to_linker(&mut linker, |state| state)?;
    http_server::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    secrets::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    permissions::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    terminal::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    extensions::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    // Only for a store whose data is a `ComponentState`: a worker is
    // another store like its parent's, which `crate::workers` builds.
    bindings::zena::host::channels::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    bindings::zena::host::workers::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state)?;
    add_stack_trace_to_linker(&mut linker)?;
    Ok(linker)
}

/// [`linker`], plus a forwarder for every function of every extension
/// interface `component` imports: an interface that is neither WASI's
/// nor this host's, through which a program calls an extension it loaded
/// with `zena:extensions` ([`crate::extensions`]).
pub fn linker_for(engine: &Engine, component: &Component) -> Result<Linker<ComponentState>> {
    linker_for_with_vfs(engine, component, false)
}

/// The linker of a worker of `component` ([`crate::workers`]).
pub(crate) fn linker_for_worker(
    engine: &Engine,
    component: &Component,
    use_vfs: bool,
) -> Result<Linker<ComponentState>> {
    linker_for_with_vfs(engine, component, use_vfs)
}

fn linker_for_with_vfs(
    engine: &Engine,
    component: &Component,
    use_vfs: bool,
) -> Result<Linker<ComponentState>> {
    let mut linker = linker_inner(engine, use_vfs)?;
    crate::extensions::define_extension_imports(&mut linker, engine, component)?;
    Ok(linker)
}

/// Instantiates `component` and calls its nullary export `name`, on a
/// runtime of its own, returning the export's results. The error stays a
/// `wasmtime::Error` so callers can still ask it for the guest's exit
/// status ([`crate::exit_code`]) or a backtrace ([`crate::report_trap`]).
pub fn run_main(
    store: &mut Store<ComponentState>,
    linker: &Linker<ComponentState>,
    component: &Component,
    name: &str,
) -> Result<Vec<Val>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format_err!("failed to start a runtime: {e}"))?;
    // Headroom for the GC heap, as for a core module (ZENA_GC_RESERVE_MB).
    let _ = crate::engine::reserve_gc_heap(store);
    runtime.block_on(call_export(store, linker, component, name))
}

/// [`run_main`], given up when `ended` completes: the call is dropped
/// where it waits, and the answer is `None`. `ended` gets a turn only
/// while the call waits for the host, since the two share one thread. A
/// call that is running Wasm code is ended by the store's epoch
/// deadline instead, and that arrives as an error.
pub(crate) fn run_main_until(
    store: &mut Store<ComponentState>,
    linker: &Linker<ComponentState>,
    component: &Component,
    name: &str,
    ended: impl Future<Output = ()>,
) -> Result<Option<Vec<Val>>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format_err!("failed to start a runtime: {e}"))?;
    let _ = crate::engine::reserve_gc_heap(store);
    runtime.block_on(async {
        tokio::select! {
            biased;
            _ = ended => Ok(None),
            results = call_export(store, linker, component, name) => results.map(Some),
        }
    })
}

/// Instantiates `component` in `store` and calls its nullary export
/// `name`.
async fn call_export(
    store: &mut Store<ComponentState>,
    linker: &Linker<ComponentState>,
    component: &Component,
    name: &str,
) -> Result<Vec<Val>> {
    let instance: Instance = linker.instantiate_async(&mut *store, component).await?;
    store.data_mut().component = Some(component.clone());
    store.data_mut().instance = Some(instance);
    let func = instance
        .get_func(&mut *store, name)
        .ok_or_else(|| format_err!("failed to find `{name}` export"))?;
    let count = func.ty(&*store).results().len();
    let mut results = vec![Val::Bool(false); count];
    func.call_async(&mut *store, &[], &mut results).await?;
    Ok(results)
}

// ============================================================================
// zena:host/process
// ============================================================================

/// A process being configured.
pub struct CommandState {
    argv: Vec<String>,
    cwd: Option<String>,
    inherit_stdio: bool,
    process_group: bool,
    /// Written to the child's stdin, which is then closed.
    input: Option<Vec<u8>>,
    /// Changes to the inherited environment, in order: a variable set to
    /// a value, or removed.
    env: Vec<(String, Option<String>)>,
}

/// How a child ended, and what it wrote; the host side of `finished`.
#[derive(Clone)]
struct Finished {
    exit_code: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    wall_nanos: i64,
    timed_out: bool,
}

impl From<Finished> for process::Finished {
    fn from(f: Finished) -> process::Finished {
        process::Finished {
            exit_code: f.exit_code,
            stdout: f.stdout,
            stderr: f.stderr,
            wall_nanos: f.wall_nanos,
            timed_out: f.timed_out,
        }
    }
}

type ReapResult = std::result::Result<Finished, String>;

fn withheld_timeout(dur: Duration) -> Finished {
    Finished {
        exit_code: -1,
        stdout: Vec::new(),
        stderr: b"(killed on timeout; output withheld by a surviving child)".to_vec(),
        wall_nanos: dur.as_nanos() as i64,
        timed_out: true,
    }
}

/// Maximum bytes of unread lines buffered for `read_line` so processes
/// whose lines are never read do not accumulate unbounded duplicate buffers.
const LINE_QUEUE_LIMIT: usize = 8 << 20;

type LineFeed = (
    tokio::sync::mpsc::UnboundedSender<(String, usize)>,
    Arc<std::sync::atomic::AtomicUsize>,
);

enum ChildSlot {
    Running(std::process::Child),
    Exited(std::io::Result<std::process::ExitStatus>),
    Taken,
}

/// Tracks `SIGINT` (2) and `SIGTERM` (15) once a guest opts in via
/// `listen-signals` or `wait-signal`.
pub(crate) struct SignalState {
    listening: Mutex<bool>,
    tx: tokio::sync::watch::Sender<i32>,
    rx: tokio::sync::watch::Receiver<i32>,
}

impl SignalState {
    pub(crate) fn new() -> Self {
        let (tx, rx) = tokio::sync::watch::channel(0);
        SignalState {
            listening: Mutex::new(false),
            tx,
            rx,
        }
    }

    fn listen(&self) {
        let mut listening = self.listening.lock().unwrap();
        if *listening {
            return;
        }
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            return;
        };
        #[cfg(unix)]
        {
            let _guard = handle.enter();
            if let Ok(mut sigint) =
                tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt())
                && let Ok(mut sigterm) =
                    tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            {
                *listening = true;
                let tx = self.tx.clone();
                handle.spawn(async move {
                    loop {
                        let sig = tokio::select! {
                            _ = sigint.recv() => 2,
                            _ = sigterm.recv() => 15,
                        };
                        if *tx.borrow() == 0 {
                            let _ = tx.send(sig);
                        }
                    }
                });
            }
        }
        #[cfg(not(unix))]
        {
            *listening = true;
            let tx = self.tx.clone();
            handle.spawn(async move {
                if tokio::signal::ctrl_c().await.is_ok() && *tx.borrow() == 0 {
                    let _ = tx.send(2);
                }
            });
        }
    }

    fn current(&self) -> i32 {
        *self.rx.borrow()
    }

    fn subscribe(&self) -> tokio::sync::watch::Receiver<i32> {
        self.rx.clone()
    }

    async fn wait(&self, timeout: Option<Duration>) -> i32 {
        let cur = *self.rx.borrow();
        if cur != 0 {
            return cur;
        }
        let mut rx = self.rx.clone();
        let wait_changed = async {
            loop {
                let val = *rx.borrow_and_update();
                if val != 0 {
                    return val;
                }
                if rx.changed().await.is_err() {
                    return 0;
                }
            }
        };
        match timeout {
            None => wait_changed.await,
            Some(dur) => tokio::time::timeout(dur, wait_changed).await.unwrap_or(0),
        }
    }
}

/// Shared state between the reap worker thread and async waiters.
struct ProcessInner {
    pid: u32,
    process_group: bool,
    child: Mutex<ChildSlot>,
    reaped_watch: tokio::sync::watch::Receiver<Option<ReapResult>>,
    done: Mutex<Option<ReapResult>>,
    line_rx: tokio::sync::Mutex<tokio::sync::mpsc::UnboundedReceiver<(String, usize)>>,
    unread_line_bytes: Arc<std::sync::atomic::AtomicUsize>,
    signal_rx: tokio::sync::watch::Receiver<i32>,
}

/// A running process, then its result.
pub struct ProcessState {
    inner: Arc<ProcessInner>,
}

fn push_line(raw: &[u8], feed: &LineFeed) {
    let trimmed = raw.strip_suffix(b"\r").unwrap_or(raw);
    let (tx, unread) = feed;
    if unread.load(std::sync::atomic::Ordering::Relaxed) >= LINE_QUEUE_LIMIT {
        return;
    }
    let line = String::from_utf8_lossy(trimmed).into_owned();
    let credit = line.len() + 1;
    unread.fetch_add(credit, std::sync::atomic::Ordering::Relaxed);
    if tx.send((line, credit)).is_err() {
        unread.fetch_sub(credit, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Drains one of a child's pipes on its own thread. Reading them
/// sequentially would deadlock on a child that fills the other first.
fn drain<R: std::io::Read + Send + 'static>(
    mut pipe: Option<R>,
    lines: Option<LineFeed>,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut pending_line = Vec::new();
        if let Some(pipe) = pipe.as_mut() {
            let mut chunk = [0u8; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        let slice = &chunk[..n];
                        buf.extend_from_slice(slice);
                        if let Some(feed) = &lines {
                            let mut start = 0;
                            for (i, &b) in slice.iter().enumerate() {
                                if b == b'\n' {
                                    if pending_line.is_empty() {
                                        push_line(&slice[start..i], feed);
                                    } else {
                                        pending_line.extend_from_slice(&slice[start..i]);
                                        push_line(&pending_line, feed);
                                        pending_line.clear();
                                    }
                                    start = i + 1;
                                }
                            }
                            if start < slice.len() {
                                pending_line.extend_from_slice(&slice[start..]);
                            }
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }
        }
        if let Some(feed) = &lines
            && !pending_line.is_empty()
        {
            push_line(&pending_line, feed);
        }
        buf
    })
}

/// Translates a guest cwd to a host path: relative paths resolve under
/// the '.' preopen, absolute paths take their longest matching preopen
/// prefix. An unmapped path passes through unchanged.
fn translate_cwd(cwd: &str, map: &PathMap) -> PathBuf {
    if !cwd.starts_with('/') {
        if let Some((_, host)) = map.iter().find(|(guest, _)| guest == ".") {
            return if cwd == "." { host.clone() } else { host.join(cwd) };
        }
        return PathBuf::from(cwd);
    }
    match translate(cwd, map) {
        Some(host) => host,
        None => PathBuf::from(cwd),
    }
}

/// Translates a path in the caller's view to a host path, through the
/// caller's preopens. Relative paths are under the '.' preopen; an
/// absolute path takes its longest matching preopen. A path outside
/// every preopen is refused, and so is any path with a `..` segment,
/// which could climb out of the preopen it starts in.
pub(crate) fn translate(path: &str, map: &PathMap) -> Option<PathBuf> {
    if path.split('/').any(|segment| segment == "..") {
        return None;
    }
    if !path.starts_with('/') {
        let (_, host) = map.iter().find(|(guest, _)| guest == ".")?;
        return Some(if path == "." { host.clone() } else { host.join(path) });
    }
    let mut best: Option<(usize, &PathBuf)> = None;
    for (guest, host) in map {
        let matched = if guest == "/" {
            true
        } else {
            path == guest
                || (path.starts_with(guest.as_str())
                    && path.as_bytes().get(guest.len()) == Some(&b'/'))
        };
        if matched && best.is_none_or(|(len, _)| guest.len() > len) {
            best = Some((guest.len(), host));
        }
    }
    let (len, host) = best?;
    let rest = path[len..].trim_start_matches('/');
    Some(if rest.is_empty() { host.clone() } else { host.join(rest) })
}

impl process::Host for ComponentState {
    fn listen_signals(&mut self) -> Result<()> {
        self.granted("process spawning")?;
        self.signals.listen();
        Ok(())
    }

    fn check_signal(&mut self) -> Result<i32> {
        self.granted("process spawning")?;
        Ok(self.signals.current())
    }
}

impl process::HostWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn wait_signal(
        accessor: &wasmtime::component::Accessor<ComponentState, Self>,
        millis: i64,
    ) -> Result<i32> {
        let signals = accessor.with(|mut access| -> Result<Arc<SignalState>> {
            access.get().granted("process spawning")?;
            let signals = access.get().signals.clone();
            signals.listen();
            Ok(signals)
        })?;
        Ok(signals.wait(timeout_from_millis(millis)).await)
    }
}

impl process::HostCommand for ComponentState {
    fn new(&mut self, argv: Vec<String>) -> Result<Resource<CommandState>> {
        self.granted("process spawning")?;
        if argv.is_empty() {
            return Err(format_err!("command: empty argv"));
        }
        self.table
            .push(CommandState {
                argv,
                cwd: None,
                inherit_stdio: false,
                process_group: false,
                input: None,
                env: Vec::new(),
            })
            .context("failed to push the command resource")
    }

    fn input(&mut self, this: Resource<CommandState>, data: Vec<u8>) -> Result<()> {
        self.table.get_mut(&this).context("command")?.input = Some(data);
        Ok(())
    }

    fn cwd(&mut self, this: Resource<CommandState>, path: String) -> Result<()> {
        self.table.get_mut(&this).context("command")?.cwd = Some(path);
        Ok(())
    }

    fn inherit_stdio(&mut self, this: Resource<CommandState>) -> Result<()> {
        self.table.get_mut(&this).context("command")?.inherit_stdio = true;
        Ok(())
    }

    fn process_group(&mut self, this: Resource<CommandState>) -> Result<()> {
        self.table.get_mut(&this).context("command")?.process_group = true;
        Ok(())
    }

    fn env(&mut self, this: Resource<CommandState>, name: String, value: String) -> Result<()> {
        let cmd = self.table.get_mut(&this).context("command")?;
        cmd.env.push((name, Some(value)));
        Ok(())
    }

    fn env_remove(&mut self, this: Resource<CommandState>, name: String) -> Result<()> {
        let cmd = self.table.get_mut(&this).context("command")?;
        cmd.env.push((name, None));
        Ok(())
    }

    fn spawn(
        &mut self,
        this: Resource<CommandState>,
    ) -> Result<std::result::Result<Resource<ProcessState>, String>> {
        let path_map = self.granted("process spawning")?.path_map.clone();
        let cmd = self.table.get(&this).context("command")?;
        let argv = cmd.argv.clone();
        let cwd = cmd.cwd.clone();
        let inherit_stdio = cmd.inherit_stdio;
        let process_group = cmd.process_group;
        let input = cmd.input.clone();
        let env = cmd.env.clone();
        // The child is spawned here rather than inside the worker
        // thread so its handle is reachable for a deadline to kill.
        // Both pipes are read on their own threads: a child that fills
        // one while the parent reads the other would otherwise deadlock.
        let t0 = Instant::now();
        let mut command = std::process::Command::new(&argv[0]);
        command.args(&argv[1..]);
        #[cfg(unix)]
        if process_group {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        if inherit_stdio {
            command
                .stdin(std::process::Stdio::inherit())
                .stdout(std::process::Stdio::inherit())
                .stderr(std::process::Stdio::inherit());
        } else {
            let stdin = if input.is_some() {
                std::process::Stdio::piped()
            } else {
                std::process::Stdio::null()
            };
            command
                .stdin(stdin)
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
        }
        if let Some(cwd) = &cwd {
            command.current_dir(translate_cwd(cwd, &path_map));
        }
        for (name, value) in &env {
            match value {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => return Ok(Err(format!("{}: {e}", argv[0]))),
        };
        let pid = child.id();
        // The input is written on its own thread, like the output is
        // read: a child that fills its stdout before reading all of its
        // stdin would otherwise deadlock. Dropping the pipe closes it.
        if let (Some(data), Some(mut stdin)) = (input, child.stdin.take()) {
            std::thread::spawn(move || {
                use std::io::Write;
                let _ = stdin.write_all(&data);
            });
        }
        let out = child.stdout.take();
        let err = child.stderr.take();
        let (watch_tx, watch_rx) = tokio::sync::watch::channel(None);
        let (line_tx, line_rx) = tokio::sync::mpsc::unbounded_channel();
        let unread_line_bytes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (out_feed, err_feed) = if inherit_stdio {
            drop(line_tx);
            (None, None)
        } else {
            let out_f = out.as_ref().map(|_| (line_tx.clone(), unread_line_bytes.clone()));
            let err_f = err.as_ref().map(|_| (line_tx, unread_line_bytes.clone()));
            (out_f, err_f)
        };
        let inner = Arc::new(ProcessInner {
            pid,
            process_group,
            child: Mutex::new(ChildSlot::Running(child)),
            reaped_watch: watch_rx,
            done: Mutex::new(None),
            line_rx: tokio::sync::Mutex::new(line_rx),
            unread_line_bytes,
            signal_rx: self.signals.subscribe(),
        });
        let worker_inner = inner.clone();
        std::thread::spawn(move || {
            let out_t = drain(out, out_feed);
            let err_t = drain(err, err_feed);
            // Poll rather than block in `wait()`: the lock has to be
            // free between polls, or a deadline could never acquire it
            // to kill the child it is waiting on.
            let status = loop {
                if worker_inner.has_exited() {
                    let mut guard = worker_inner.child.lock().unwrap();
                    break match std::mem::replace(&mut *guard, ChildSlot::Taken) {
                        ChildSlot::Exited(res) => Some(res),
                        _ => None,
                    };
                }
                std::thread::sleep(Duration::from_millis(2));
            };
            let stdout = out_t.join().unwrap_or_default();
            let stderr = err_t.join().unwrap_or_default();
            let result = match status {
                Some(Ok(status)) => Ok(Finished {
                    exit_code: status.code().unwrap_or(-1),
                    stdout,
                    stderr,
                    wall_nanos: t0.elapsed().as_nanos() as i64,
                    timed_out: false,
                }),
                Some(Err(e)) => Err(format!("waiting for the process: {e}")),
                None => Err("the process handle was taken".to_string()),
            };
            let _ = watch_tx.send(Some(result));
        });
        let proc = self
            .table
            .push(ProcessState { inner })
            .context("failed to push the process resource")?;
        Ok(Ok(proc))
    }

    fn drop(&mut self, rep: Resource<CommandState>) -> Result<()> {
        self.table.delete(rep).context("command")?;
        Ok(())
    }
}

impl ProcessInner {
    fn has_exited(&self) -> bool {
        if self.reaped_watch.borrow().is_some() {
            return true;
        }
        let mut guard = self.child.lock().unwrap();
        match &mut *guard {
            ChildSlot::Running(child) => match child.try_wait() {
                Ok(Some(status)) => {
                    *guard = ChildSlot::Exited(Ok(status));
                    true
                }
                Err(e) => {
                    *guard = ChildSlot::Exited(Err(e));
                    true
                }
                Ok(None) => false,
            },
            ChildSlot::Exited(_) | ChildSlot::Taken => true,
        }
    }

    fn terminate_child(&self) {
        #[cfg(unix)]
        {
            let guard = self.child.lock().unwrap();
            if self.reaped_watch.borrow().is_some() {
                return;
            }
            let pid = self.pid as libc::pid_t;
            if self.process_group {
                unsafe {
                    libc::kill(-pid, libc::SIGTERM);
                }
            } else if matches!(&*guard, ChildSlot::Running(_)) {
                unsafe {
                    libc::kill(pid, libc::SIGTERM);
                }
            }
        }
        #[cfg(not(unix))]
        {
            self.kill_child();
        }
    }

    fn kill_child(&self) {
        let mut guard = self.child.lock().unwrap();
        if self.reaped_watch.borrow().is_some() {
            return;
        }
        #[cfg(unix)]
        if self.process_group {
            let pid = self.pid as libc::pid_t;
            unsafe {
                libc::kill(-pid, libc::SIGKILL);
            }
            return;
        }
        if let ChildSlot::Running(child) = &mut *guard {
            let _ = child.kill();
        }
    }

    async fn wait_signal(sig_rx: &mut tokio::sync::watch::Receiver<i32>) -> i32 {
        loop {
            let sig = *sig_rx.borrow_and_update();
            if sig != 0 {
                return sig;
            }
            if sig_rx.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    }

    async fn read_line(&self) -> Option<String> {
        let mut rx = self.line_rx.lock().await;
        let mut sig_rx = self.signal_rx.clone();
        if *sig_rx.borrow_and_update() != 0 {
            return None;
        }
        let item = tokio::select! {
            item = rx.recv() => item?,
            _ = Self::wait_signal(&mut sig_rx) => return None,
        };
        let (line, credit) = item;
        self.unread_line_bytes
            .fetch_sub(credit, std::sync::atomic::Ordering::Relaxed);
        Some(line)
    }

    async fn stop_on_signal(&self, sig: i32) -> ReapResult {
        let res = self.stop(2000).await;
        res.map(|mut fin| {
            if fin.exit_code == 0 {
                fin.exit_code = 128 + sig;
            }
            fin
        })
    }

    async fn stop(&self, grace_millis: i64) -> ReapResult {
        if let Some(res) = self.done.lock().unwrap().clone() {
            return res;
        }
        let mut rx = self.reaped_watch.clone();
        if let Some(res) = rx.borrow_and_update().clone() {
            return self.record_done(res, false);
        }
        self.terminate_child();
        let grace = if grace_millis > 0 {
            Duration::from_millis(grace_millis as u64)
        } else {
            Duration::ZERO
        };
        match tokio::time::timeout(grace, Self::recv_reaped(&mut rx)).await {
            Ok(res) => self.record_done(res, false),
            Err(_) => {
                self.kill_child();
                let reaped = tokio::time::timeout(
                    Duration::from_secs(2),
                    Self::recv_reaped(&mut rx),
                )
                .await
                .unwrap_or_else(|_| Ok(withheld_timeout(grace)));
                self.record_done(reaped, false)
            }
        }
    }

    fn record_done(&self, result: ReapResult, killed: bool) -> ReapResult {
        let mut done = self.done.lock().unwrap();
        done.get_or_insert_with(|| {
            result.map(|mut fin| {
                fin.timed_out = fin.timed_out || killed;
                fin
            })
        })
        .clone()
    }

    async fn recv_reaped(
        rx: &mut tokio::sync::watch::Receiver<Option<ReapResult>>,
    ) -> ReapResult {
        loop {
            if let Some(res) = rx.borrow_and_update().clone() {
                return res;
            }
            if rx.changed().await.is_err() {
                return Err("process wait thread vanished".to_string());
            }
        }
    }

    async fn finish(&self, timeout: Option<Duration>) -> ReapResult {
        if let Some(res) = self.done.lock().unwrap().clone() {
            return res;
        }
        let mut rx = self.reaped_watch.clone();
        if let Some(res) = rx.borrow_and_update().clone() {
            return self.record_done(res, false);
        }
        let mut sig_rx = self.signal_rx.clone();
        if *sig_rx.borrow_and_update() != 0 {
            let sig = *sig_rx.borrow();
            return self.stop_on_signal(sig).await;
        }
        match timeout {
            None => {
                tokio::select! {
                    res = Self::recv_reaped(&mut rx) => self.record_done(res, false),
                    sig = Self::wait_signal(&mut sig_rx) => self.stop_on_signal(sig).await,
                }
            }
            Some(dur) => {
                tokio::select! {
                    res = tokio::time::timeout(dur, Self::recv_reaped(&mut rx)) => match res {
                        Ok(res) => self.record_done(res, false),
                        Err(_) => {
                            // Kill, then take the result the worker sends once the
                            // child is reaped, so stdout and stderr captured before
                            // the deadline are preserved. A grandchild the kill did
                            // not reach can hold a pipe open, so give up after a
                            // grace period rather than hanging on it.
                            self.kill_child();
                            let reaped = tokio::time::timeout(
                                Duration::from_secs(2),
                                Self::recv_reaped(&mut rx),
                            )
                            .await
                            .unwrap_or_else(|_| Ok(withheld_timeout(dur)));
                            self.record_done(reaped, true)
                        }
                    },
                    sig = Self::wait_signal(&mut sig_rx) => self.stop_on_signal(sig).await,
                }
            }
        }
    }
}

fn timeout_from_millis(millis: i64) -> Option<Duration> {
    // A non-positive deadline means "no deadline", so a caller can
    // disable its timeout without branching.
    if millis > 0 {
        Some(Duration::from_millis(millis as u64))
    } else {
        None
    }
}

impl process::HostProcess for ComponentState {
    fn has_exited(&mut self, this: Resource<ProcessState>) -> Result<bool> {
        let inner = self.table.get(&this).context("process")?.inner.clone();
        Ok(inner.has_exited())
    }

    fn drop(&mut self, rep: Resource<ProcessState>) -> Result<()> {
        self.table.delete(rep).context("process")?;
        Ok(())
    }
}

impl process::HostProcessWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn wait(
        accessor: &wasmtime::component::Accessor<ComponentState, Self>,
        this: Resource<ProcessState>,
        millis: i64,
    ) -> Result<process::Finished> {
        let inner = accessor.with(|mut access| -> Result<Arc<ProcessInner>> {
            Ok(access.get().table.get(&this).context("process")?.inner.clone())
        })?;
        let fin = inner
            .finish(timeout_from_millis(millis))
            .await
            .map_err(|msg| format_err!("wait: {msg}"))?;
        Ok(fin.into())
    }

    async fn read_line(
        accessor: &wasmtime::component::Accessor<ComponentState, Self>,
        this: Resource<ProcessState>,
    ) -> Result<Option<String>> {
        let inner = accessor.with(|mut access| -> Result<Arc<ProcessInner>> {
            Ok(access.get().table.get(&this).context("process")?.inner.clone())
        })?;
        Ok(inner.read_line().await)
    }

    async fn stop(
        accessor: &wasmtime::component::Accessor<ComponentState, Self>,
        this: Resource<ProcessState>,
        grace_millis: i64,
    ) -> Result<process::Finished> {
        let inner = accessor.with(|mut access| -> Result<Arc<ProcessInner>> {
            Ok(access.get().table.get(&this).context("process")?.inner.clone())
        })?;
        let fin = inner
            .stop(grace_millis)
            .await
            .map_err(|msg| format_err!("stop: {msg}"))?;
        Ok(fin.into())
    }
}

// ============================================================================
// zena:host/wasm
// ============================================================================

/// How a run ended. The numbers are what the WIT enum carries.
#[derive(Clone, Copy)]
pub(crate) enum Outcome {
    Returned,
    Trapped,
    TimedOut,
    Failed,
    Exited,
}

impl From<Outcome> for wasm::Outcome {
    fn from(o: Outcome) -> wasm::Outcome {
        match o {
            Outcome::Returned => wasm::Outcome::Returned,
            Outcome::Trapped => wasm::Outcome::Trapped,
            Outcome::TimedOut => wasm::Outcome::TimedOut,
            Outcome::Failed => wasm::Outcome::Failed,
            Outcome::Exited => wasm::Outcome::Exited,
        }
    }
}

impl From<Outcome> for wasm_run::Outcome {
    fn from(o: Outcome) -> wasm_run::Outcome {
        match o {
            Outcome::Returned => wasm_run::Outcome::Returned,
            Outcome::Trapped => wasm_run::Outcome::Trapped,
            Outcome::TimedOut => wasm_run::Outcome::TimedOut,
            Outcome::Failed => wasm_run::Outcome::Failed,
            Outcome::Exited => wasm_run::Outcome::Exited,
        }
    }
}

/// What a finished run reports.
#[derive(Clone)]
pub(crate) struct RunFinished {
    pub(crate) outcome: Outcome,
    pub(crate) exit_code: i32,
    pub(crate) result_text: String,
    pub(crate) message: String,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) call_nanos: i64,
}

impl RunFinished {
    pub(crate) fn failed(message: String) -> RunFinished {
        RunFinished {
            outcome: Outcome::Failed,
            exit_code: -1,
            result_text: String::new(),
            message,
            stdout: Vec::new(),
            stderr: Vec::new(),
            call_nanos: 0,
        }
    }

    fn to_wit(&self) -> wasm::RunResult {
        wasm::RunResult {
            outcome: self.outcome.into(),
            exit_code: self.exit_code,
            result_text: self.result_text.clone(),
            message: self.message.clone(),
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            call_nanos: self.call_nanos,
        }
    }

    fn to_wasm_run_wit(&self) -> wasm_run::RunResult {
        wasm_run::RunResult {
            outcome: self.outcome.into(),
            exit_code: self.exit_code,
            result_text: self.result_text.clone(),
            message: self.message.clone(),
            stdout: self.stdout.clone(),
            stderr: self.stderr.clone(),
            call_nanos: self.call_nanos,
        }
    }
}

/// A run in progress, then its result.
pub struct RunState {
    rx: tokio::sync::watch::Receiver<Option<RunFinished>>,
}

/// Everything a run needs, with the caller's paths already translated
/// to the host's.
pub struct RunConfig {
    pub path: PathBuf,
    pub bytes: Option<Vec<u8>>,
    pub vfs_binary: Option<(Arc<crate::vfs::VfsBridge>, String)>,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    pub inherit_env: bool,
    /// (directory in the run's view, host directory)
    pub dirs: PathMap,
    /// Optional mounted VFS backing `wasi:filesystem@0.3.0` for this run.
    pub vfs: Option<crate::vfs::MountedVfs>,
    pub invoke: String,
    pub inherit_stdio: bool,
    /// Parent interactive session stdio channels when `inherit_stdio` is set.
    pub(crate) inherited_stdio: Option<InheritedStdio>,
    /// Parent terminal backend when `inherit_stdio` is set.
    pub(crate) terminal: Option<TerminalBackend>,
    /// What the run is granted: spawning, and loading extensions.
    pub spawn: bool,
    pub extensions: bool,
    pub timeout: Option<Duration>,
    /// Run on a debug engine: no inlining, so backtraces name every
    /// function.
    pub debug: bool,
}

/// Resolves a child's `.wasm` binary path against the caller's mounted VFS,
/// host `path_map`, or explicitly attached `vfs_id`.
fn resolve_child_binary(
    state: &ComponentState,
    path: &str,
    vfs_id: Option<u32>,
) -> Result<(PathBuf, Option<(Arc<crate::vfs::VfsBridge>, String)>, Option<String>)> {
    let grant = state.granted("running components")?;
    if let Some(parent_vfs) = &state.mounted_vfs {
        if let Some((vfs_path, _)) = crate::vfs::resolve_guest_path(&parent_vfs.mounts, path) {
            return Ok((
                PathBuf::new(),
                Some((Arc::clone(&parent_vfs.bridge), vfs_path)),
                None,
            ));
        }
    }
    if let Some(host) = translate(path, &grant.path_map) {
        return Ok((host, None, None));
    }
    if let Some(id) = vfs_id {
        if let Some(bridge) = state.vfs_bridge(id) {
            if let Some((vfs_path, _)) = crate::vfs::resolve_guest_path(bridge.mounts(), path) {
                return Ok((PathBuf::new(), Some((bridge, vfs_path)), None));
            }
        }
    }
    Ok((
        PathBuf::new(),
        None,
        Some(format!(
            "{path} is outside every directory this program can reach"
        )),
    ))
}

/// Resolves a child's host `dirs` and virtual `MountedVfs`, supporting explicit
/// `vfs_id` attachment, combined host + virtual preopens, and nested propagation.
fn resolve_child_mounts(
    state: &ComponentState,
    raw_dirs: &[(String, String)],
    vfs_id: Option<u32>,
    mut refused: Option<String>,
) -> Result<(PathMap, Option<crate::vfs::MountedVfs>, Option<String>)> {
    let grant = state.granted("running components")?;
    if let Some(id) = vfs_id {
        let mut host_dirs: PathMap = Vec::new();
        for (source, target) in raw_dirs {
            match translate(source, &grant.path_map) {
                Some(host) => host_dirs.push((target.clone(), host)),
                None => {
                    refused.get_or_insert_with(|| {
                        format!(
                            "directory {} is outside every directory this program can reach",
                            source
                        )
                    });
                }
            }
        }
        let mounted = match state.vfs_bridge(id) {
            Some(bridge) => Some(crate::vfs::MountedVfs {
                mounts: bridge.mounts().to_vec(),
                bridge,
                host_dirs: host_dirs.clone(),
            }),
            None => {
                refused.get_or_insert_with(|| format!("unknown VFS bridge id {id}"));
                None
            }
        };
        return Ok((host_dirs, mounted, refused));
    }

    if let Some(parent_vfs) = &state.mounted_vfs {
        let mut vfs_mounts: Vec<crate::vfs::VfsMount> = Vec::new();
        let mut host_dirs: PathMap = Vec::new();
        for (source, target) in raw_dirs {
            if let Some((root, read_only)) =
                crate::vfs::resolve_guest_path(&parent_vfs.mounts, source)
            {
                vfs_mounts.push(crate::vfs::VfsMount {
                    guest: target.clone(),
                    root,
                    read_only,
                });
            } else if let Some(host) = translate(source, &grant.path_map) {
                host_dirs.push((target.clone(), host));
            } else {
                refused.get_or_insert_with(|| {
                    format!(
                        "directory {} is outside every directory this program can reach",
                        source
                    )
                });
            }
        }
        let mounted = if !vfs_mounts.is_empty() {
            Some(crate::vfs::MountedVfs {
                bridge: Arc::clone(&parent_vfs.bridge),
                mounts: vfs_mounts,
                host_dirs: host_dirs.clone(),
            })
        } else {
            None
        };
        return Ok((host_dirs, mounted, refused));
    }

    let mut host_dirs: PathMap = Vec::new();
    for (source, target) in raw_dirs {
        match translate(source, &grant.path_map) {
            Some(host) => host_dirs.push((target.clone(), host)),
            None => {
                refused.get_or_insert_with(|| {
                    format!(
                        "directory {} is outside every directory this program can reach",
                        source
                    )
                });
            }
        }
    }
    Ok((host_dirs, None, refused))
}

fn precompile_path(state: &ComponentState, path: &str, debug: bool) -> Result<String> {
    let grant = state.granted("running components")?;
    Ok(match translate(path, &grant.path_map) {
        Some(host) => {
            if crate::core_module::is_core_module_file(&host).unwrap_or(false) {
                return Ok(match precompile_core_module(&host, debug) {
                    Ok(()) => String::new(),
                    Err(e) => format!("{e:#}"),
                });
            }
            match precompile_component(&host, debug) {
                Ok(()) => String::new(),
                Err(e) => format!("{e:#}"),
            }
        }
        None => format!("{path} is outside every directory this program can reach"),
    })
}

fn spawn_batch_run(
    state: &mut ComponentState,
    path: PathBuf,
    bytes: Option<Vec<u8>>,
    vfs_binary: Option<(Arc<crate::vfs::VfsBridge>, String)>,
    refused: Option<String>,
    raw_dirs: &[(String, String)],
    vfs_id: Option<u32>,
    args: Vec<String>,
    env: Vec<(String, String)>,
    inherit_env: bool,
    invoke: String,
    inherit_stdio: bool,
    grant_spawn: bool,
    grant_extensions: bool,
    debug: bool,
    timeout_nanos: i64,
) -> Result<Resource<RunState>> {
    let grant = state.granted("running components")?;
    let (dirs, vfs, refused) = resolve_child_mounts(state, raw_dirs, vfs_id, refused)?;
    let config = RunConfig {
        path,
        bytes,
        vfs_binary,
        args,
        env,
        inherit_env,
        dirs,
        vfs,
        invoke,
        inherit_stdio,
        inherited_stdio: if inherit_stdio {
            state.inherited_stdio.clone()
        } else {
            None
        },
        terminal: if inherit_stdio {
            Some(state.terminal.clone())
        } else {
            None
        },
        // A run gets what its caller holds, and only what it asks
        // to pass on.
        spawn: grant_spawn && grant.spawn,
        extensions: grant_extensions && grant.extensions,
        timeout: if timeout_nanos > 0 {
            Some(Duration::from_nanos(timeout_nanos as u64))
        } else {
            None
        },
        debug,
    };
    let same_as_caller = config.debug == grant.debug;
    let engine = state.engine.clone();
    let (tx, rx) = tokio::sync::watch::channel(None);
    std::thread::Builder::new()
        .stack_size(crate::engine::DEFAULT_ASYNC_STACK_SIZE)
        .spawn(move || {
            let finished = match refused {
                Some(message) => RunFinished::failed(message),
                None => {
                    // A time limit needs the engine whose code checks the
                    // epoch. Without one, the run shares its caller's
                    // engine, unless it asked for a different debug
                    // setting.
                    let engine = if config.timeout.is_some() {
                        crate::engine::interruptible_component_engine(config.debug)
                    } else if same_as_caller {
                        Ok(engine)
                    } else {
                        crate::engine::shared_component_engine(config.debug)
                    };
                    match engine {
                        Ok(engine) => run(&engine, &config),
                        Err(e) => RunFinished::failed(format!("{e:#}")),
                    }
                }
            };
            let _ = tx.send(Some(finished));
        })
        .context("failed to spawn run thread")?;
    state
        .table
        .push(RunState { rx })
        .context("failed to push the run resource")
}

async fn wait_batch_run<T: 'static>(
    accessor: &wasmtime::component::Accessor<T, ComponentData>,
    this: Resource<RunState>,
) -> Result<RunFinished> {
    let mut rx = accessor.with(|mut access| -> Result<_> {
        Ok(access.get().table.get(&this).context("run")?.rx.clone())
    })?;
    loop {
        if let Some(finished) = rx.borrow_and_update().as_ref() {
            return Ok(finished.clone());
        }
        if rx.changed().await.is_err() {
            return Ok(RunFinished::failed("the run's thread vanished".to_string()));
        }
    }
}

impl wasm::Host for ComponentState {
    fn precompile(&mut self, path: String, debug: bool) -> Result<String> {
        precompile_path(self, &path, debug)
    }
}

impl wasm::HostRun for ComponentState {
    fn new(&mut self, path: String, options: wasm::RunOptions) -> Result<Resource<RunState>> {
        let (module_path, vfs_binary, refused) = resolve_child_binary(self, &path, None)?;
        let dirs: Vec<(String, String)> = options
            .dirs
            .into_iter()
            .map(|d| (d.source, d.target))
            .collect();
        spawn_batch_run(
            self,
            module_path,
            None,
            vfs_binary,
            refused,
            &dirs,
            None,
            options.args,
            options.env,
            options.inherit_env,
            options.invoke,
            options.inherit_stdio,
            options.grant,
            options.grant_extensions,
            options.debug,
            options.timeout_nanos,
        )
    }

    fn drop(&mut self, rep: Resource<RunState>) -> Result<()> {
        self.table.delete(rep).context("run")?;
        Ok(())
    }
}

impl<T: 'static> wasm::HostRunWithStore<T> for ComponentData {
    async fn wait(
        accessor: &wasmtime::component::Accessor<T, Self>,
        this: Resource<RunState>,
    ) -> Result<wasm::RunResult> {
        Ok(wait_batch_run(accessor, this).await?.to_wit())
    }
}

impl wasm_run::Host for ComponentState {
    fn precompile(&mut self, path: String, debug: bool) -> Result<String> {
        precompile_path(self, &path, debug)
    }
}

impl wasm_run::HostRun for ComponentState {
    fn from_path(
        &mut self,
        path: String,
        options: wasm_run::RunOptions,
    ) -> Result<Resource<RunState>> {
        let (module_path, vfs_binary, refused) = resolve_child_binary(self, &path, options.vfs)?;
        let dirs: Vec<(String, String)> = options
            .dirs
            .into_iter()
            .map(|d| (d.source, d.target))
            .collect();
        spawn_batch_run(
            self,
            module_path,
            None,
            vfs_binary,
            refused,
            &dirs,
            options.vfs,
            options.args,
            options.env,
            options.inherit_env,
            options.invoke,
            options.inherit_stdio,
            options.grant,
            options.grant_extensions,
            options.debug,
            options.timeout_nanos,
        )
    }

    fn from_bytes(
        &mut self,
        bytes: Vec<u8>,
        options: wasm_run::RunOptions,
    ) -> Result<Resource<RunState>> {
        let _ = self.granted("running components")?;
        let dirs: Vec<(String, String)> = options
            .dirs
            .into_iter()
            .map(|d| (d.source, d.target))
            .collect();
        spawn_batch_run(
            self,
            PathBuf::new(),
            Some(bytes),
            None,
            None,
            &dirs,
            options.vfs,
            options.args,
            options.env,
            options.inherit_env,
            options.invoke,
            options.inherit_stdio,
            options.grant,
            options.grant_extensions,
            options.debug,
            options.timeout_nanos,
        )
    }

    fn drop(&mut self, rep: Resource<RunState>) -> Result<()> {
        self.table.delete(rep).context("run")?;
        Ok(())
    }
}

impl<T: 'static> wasm_run::HostRunWithStore<T> for ComponentData {
    async fn wait(
        accessor: &wasmtime::component::Accessor<T, Self>,
        this: Resource<RunState>,
    ) -> Result<wasm_run::RunResult> {
        Ok(wait_batch_run(accessor, this).await?.to_wasm_run_wit())
    }
}

/// What the store data of a run is built from. A run builds its own
/// from one, and each of its workers gets another from the same one.
struct StateRecipe {
    args: Vec<String>,
    env: Vec<(String, String)>,
    inherit_env: bool,
    dirs: PathMap,
    vfs: Option<crate::vfs::MountedVfs>,
    inherited_stdio: Option<InheritedStdio>,
    terminal: Option<TerminalBackend>,
    spawn: bool,
    extensions: bool,
    debug: bool,
    /// Where standard output and standard error go when the run's
    /// output is captured; the process's own streams otherwise.
    captured: Option<(MemoryOutputPipe, MemoryOutputPipe)>,
}

impl StateRecipe {
    /// Writes a line to the standard error that `build` gives an
    /// instance: the host's own messages about the program go where the
    /// program's do.
    fn write_stderr_line(&self, line: &str) {
        match (&self.captured, &self.inherited_stdio) {
            (Some((_, err)), _) => {
                use wasmtime_wasi::p2::OutputStream as _;
                // A pipe that is full drops the line, as it drops what
                // the program writes.
                let _ = err.clone().write(bytes::Bytes::from(format!("{line}\n")));
            }
            (None, Some(stdio)) => stdio.stderr.push(format!("{line}\n").as_bytes()),
            (None, None) => eprintln!("{line}"),
        }
    }

    fn build(&self, engine: &Engine) -> Result<ComponentState> {
        let mut wasi = WasiCtxBuilder::new();
        wasi.args(&self.args);
        if self.inherit_env {
            wasi.envs(&crate::inherited_env_with(&self.env));
        } else {
            wasi.envs(&self.env);
        }
        if self.vfs.is_none() {
            for (guest, host) in &self.dirs {
                wasi.preopened_dir(host, guest, FsPerms::ReadWrite)
                    .map_err(|e| format_err!("preopening {}: {e:#}", host.display()))?;
            }
        }
        match (&self.captured, &self.inherited_stdio) {
            (Some((out, err)), _) => {
                wasi.stdout(out.clone());
                wasi.stderr(err.clone());
            }
            (None, Some(stdio)) => {
                wasi.stdin(stdio.stdin.clone());
                wasi.stdout(stdio.stdout.clone());
                wasi.stderr(stdio.stderr.clone());
            }
            (None, None) => {
                wasi.inherit_stdio();
            }
        }
        let grant = if self.spawn || self.extensions {
            Some(Grant {
                path_map: self.dirs.clone(),
                debug: self.debug,
                spawn: self.spawn,
                extensions: self.extensions,
            })
        } else {
            None
        };
        let mut state = ComponentState::new(engine, wasi.build(), grant);
        if let Some(stdio) = self.inherited_stdio.clone() {
            state = state.with_inherited_stdio(stdio);
        }
        if let Some(terminal) = self.terminal.clone() {
            state = state.with_terminal(terminal);
        }
        if let Some(mounted) = self.vfs.clone() {
            state = state.with_vfs(mounted);
        }
        Ok(state)
    }
}

/// Loads, instantiates and calls one component, and reports how it ended.
fn run(engine: &Engine, config: &RunConfig) -> RunFinished {
    let interruptible = crate::engine::is_interruptible(engine);
    let fetched_bytes = if let Some((bridge, vfs_path)) = &config.vfs_binary {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => return RunFinished::failed(format!("failed to start a runtime: {e}")),
        };
        match rt.block_on(bridge.read_file(vfs_path.clone())) {
            Ok(bytes) => Some(bytes),
            Err(code) => return RunFinished::failed(format!("reading {vfs_path}: {code:?}")),
        }
    } else {
        None
    };
    let in_memory = config.bytes.as_deref().or(fetched_bytes.as_deref());
    let component = match in_memory {
        Some(bytes) => {
            if crate::core_module::is_core_module_bytes(bytes) {
                let mut core_config = RunConfig {
                    path: config.path.clone(),
                    bytes: Some(bytes.to_vec()),
                    vfs_binary: None,
                    args: config.args.clone(),
                    env: config.env.clone(),
                    inherit_env: config.inherit_env,
                    dirs: config.dirs.clone(),
                    vfs: None,
                    invoke: config.invoke.clone(),
                    inherit_stdio: config.inherit_stdio,
                    inherited_stdio: None,
                    terminal: None,
                    spawn: config.spawn,
                    extensions: config.extensions,
                    timeout: config.timeout,
                    debug: config.debug,
                };
                let _ = &mut core_config;
                return crate::core_module::run(engine, &core_config);
            }
            match Component::new(engine, bytes) {
                Ok(c) => c,
                Err(e) => return RunFinished::failed(format!("{e:#}")),
            }
        }
        None => {
            let path = &config.path;
            // Checked first because the cache takes a lock file beside the path
            // before it reads the component, and would leave one next to a
            // component that does not exist.
            if !path.is_file() {
                return RunFinished::failed(format!("no such file: {}", path.display()));
            }
            if crate::core_module::is_core_module_file(path).unwrap_or(false) {
                return crate::core_module::run(engine, config);
            }
            match crate::cache::load_component_variant(engine, path, config.debug, interruptible) {
                Ok(c) => c,
                Err(e) => return RunFinished::failed(format!("{e:#}")),
            }
        }
    };
    let captured = if config.inherit_stdio {
        None
    } else {
        Some((
            MemoryOutputPipe::new(CAPTURE_LIMIT),
            MemoryOutputPipe::new(CAPTURE_LIMIT),
        ))
    };
    let recipe = Arc::new(StateRecipe {
        args: config.args.clone(),
        env: config.env.clone(),
        inherit_env: config.inherit_env,
        dirs: config.dirs.clone(),
        vfs: config.vfs.clone(),
        inherited_stdio: config.inherited_stdio.clone(),
        terminal: config.terminal.clone(),
        spawn: config.spawn,
        extensions: config.extensions,
        debug: config.debug,
        captured: captured.clone(),
    });
    let use_vfs = config.vfs.is_some();
    let state = match recipe.build(engine) {
        Ok(state) => state,
        Err(e) => return RunFinished::failed(format!("{e:#}")),
    };
    // The run's workers get store data built the same way, so they
    // write to the same captured output, and so does the host when it
    // reports a worker's failure.
    let seed = crate::workers::WorkerSeed::new({
        let recipe = Arc::clone(&recipe);
        move |engine| recipe.build(engine)
    })
    .with_report({
        let recipe = Arc::clone(&recipe);
        move |line| recipe.write_stderr_line(line)
    })
    .with_vfs(use_vfs);
    // A program that can start workers gets what the host needs to
    // compile it again, for workers that the host can end by force.
    let seed = if crate::workers::can_start_workers(&component) {
        let source = match in_memory {
            Some(bytes) => crate::workers::ProgramSource::Bytes(Arc::from(bytes)),
            None => crate::workers::ProgramSource::Path(config.path.clone()),
        };
        seed.with_program(source, config.debug)
    } else {
        seed
    };
    let mut store = Store::new(engine, state.with_worker_seed(seed));
    if interruptible {
        // A store on the interruptible engine traps at its first call
        // unless it has a deadline.
        let ticks = match config.timeout {
            Some(limit) => limit.as_nanos().div_ceil(EPOCH_TICK.as_nanos()).max(1) as u64,
            None => NO_DEADLINE,
        };
        store.set_epoch_deadline(ticks);
        store.epoch_deadline_trap();
    }
    let linker = match linker_for_with_vfs(engine, &component, use_vfs) {
        Ok(l) => l,
        Err(e) => return RunFinished::failed(format!("{e:#}")),
    };
    // Before `run_main`, whose own reserve is this process's: the heap
    // only grows, so the larger of the two stands.
    let _ = crate::engine::reserve_gc_heap_for_run(&mut store, &config.env);
    let t0 = Instant::now();
    let called = run_main(&mut store, &linker, &component, &config.invoke);
    let call_nanos = t0.elapsed().as_nanos() as i64;
    let (outcome, exit_code, result_text, message) = match called {
        Ok(results) => {
            // A Zena program's `main` returns its status.
            let code = match results.first() {
                Some(Val::S32(code)) => *code,
                Some(Val::U32(code)) => *code as i32,
                _ => 0,
            };
            let text = results.first().map(format_val).unwrap_or_default();
            (Outcome::Returned, code, text, String::new())
        }
        Err(e) => {
            if let Some(code) = crate::exit_code(&e) {
                (Outcome::Exited, code, String::new(), String::new())
            } else if e.downcast_ref::<Trap>() == Some(&Trap::Interrupt) {
                (
                    Outcome::TimedOut,
                    -1,
                    String::new(),
                    "stopped at its time limit".to_string(),
                )
            } else {
                let mut message = format!("{e:?}");
                if let Some(bt) = e.downcast_ref::<wasmtime::WasmBacktrace>() {
                    message.push_str(&format!("\nWasm Backtrace:\n{bt}"));
                }
                (Outcome::Trapped, -1, String::new(), message)
            }
        }
    };
    drop(store);
    drop(linker);
    drop(component);
    crate::trim_allocator();
    let (stdout, stderr) = match captured {
        Some((out, err)) => (out.contents().to_vec(), err.contents().to_vec()),
        None => (Vec::new(), Vec::new()),
    };
    RunFinished {
        outcome,
        exit_code,
        result_text,
        message,
        stdout,
        stderr,
        call_nanos,
    }
}

// ============================================================================
// zena:wasm/run-interactive
// ============================================================================

/// How an interactive session ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SessionOutcome {
    Returned,
    Exited,
    Trapped,
    TimedOut,
    Stopped,
    Failed,
}

impl From<SessionOutcome> for wasm_interactive::SessionOutcome {
    fn from(o: SessionOutcome) -> wasm_interactive::SessionOutcome {
        match o {
            SessionOutcome::Returned => wasm_interactive::SessionOutcome::Returned,
            SessionOutcome::Exited => wasm_interactive::SessionOutcome::Exited,
            SessionOutcome::Trapped => wasm_interactive::SessionOutcome::Trapped,
            SessionOutcome::TimedOut => wasm_interactive::SessionOutcome::TimedOut,
            SessionOutcome::Stopped => wasm_interactive::SessionOutcome::Stopped,
            SessionOutcome::Failed => wasm_interactive::SessionOutcome::Failed,
        }
    }
}

/// Final status of an interactive session.
#[derive(Clone, Debug)]
pub(crate) struct SessionFinished {
    pub(crate) outcome: SessionOutcome,
    pub(crate) exit_code: i32,
    pub(crate) result_text: String,
    pub(crate) message: String,
    pub(crate) call_nanos: i64,
}

impl SessionFinished {
    pub(crate) fn failed(message: String) -> SessionFinished {
        SessionFinished {
            outcome: SessionOutcome::Failed,
            exit_code: -1,
            result_text: String::new(),
            message,
            call_nanos: 0,
        }
    }

    pub(crate) fn stopped(call_nanos: i64) -> SessionFinished {
        SessionFinished {
            outcome: SessionOutcome::Stopped,
            exit_code: -1,
            result_text: String::new(),
            message: "stopped".to_string(),
            call_nanos,
        }
    }

    fn to_wit(&self) -> wasm_interactive::SessionResult {
        wasm_interactive::SessionResult {
            outcome: self.outcome.into(),
            exit_code: self.exit_code,
            result_text: self.result_text.clone(),
            message: self.message.clone(),
            call_nanos: self.call_nanos,
        }
    }
}

enum SessionSource {
    Path(PathBuf),
    Bytes(Vec<u8>),
    VfsPath(Arc<crate::vfs::VfsBridge>, String),
}

struct SessionConfig {
    source: SessionSource,
    args: Vec<String>,
    env: Vec<(String, String)>,
    inherit_env: bool,
    dirs: PathMap,
    vfs: Option<crate::vfs::MountedVfs>,
    invoke: String,
    spawn: bool,
    extensions: bool,
    timeout: Option<Duration>,
    debug: bool,
    virtual_terminal: Option<Arc<crate::terminal::VirtualTerminal>>,
}

struct StdinPipeInner {
    rx: tokio::sync::mpsc::Receiver<Vec<u8>>,
    buf: Vec<u8>,
    pos: usize,
}

#[derive(Clone)]
struct ChannelStdin {
    inner: Arc<Mutex<StdinPipeInner>>,
    is_tty: bool,
}

impl ChannelStdin {
    fn new(rx: tokio::sync::mpsc::Receiver<Vec<u8>>, is_tty: bool) -> Self {
        Self {
            inner: Arc::new(Mutex::new(StdinPipeInner {
                rx,
                buf: Vec::new(),
                pos: 0,
            })),
            is_tty,
        }
    }
}

impl IsTerminal for ChannelStdin {
    fn is_terminal(&self) -> bool {
        self.is_tty
    }
}

impl StdinStream for ChannelStdin {
    fn async_stream(&self) -> Box<dyn tokio::io::AsyncRead + Send + Sync> {
        Box::new(self.clone())
    }
}

impl tokio::io::AsyncRead for ChannelStdin {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        dst: &mut tokio::io::ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if inner.pos < inner.buf.len() {
                let avail = &inner.buf[inner.pos..];
                let n = avail.len().min(dst.remaining());
                dst.put_slice(&avail[..n]);
                inner.pos += n;
                if inner.pos == inner.buf.len() {
                    inner.buf.clear();
                    inner.pos = 0;
                }
                return Poll::Ready(Ok(()));
            }
            match inner.rx.poll_recv(cx) {
                Poll::Ready(Some(chunk)) => {
                    if chunk.is_empty() {
                        continue;
                    }
                    inner.buf = chunk;
                    inner.pos = 0;
                }
                Poll::Ready(None) => return Poll::Ready(Ok(())),
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

#[derive(Clone)]
struct ChannelStdout {
    tx: tokio::sync::mpsc::UnboundedSender<bytes::BytesMut>,
    queued: Arc<AtomicUsize>,
    is_tty: bool,
}

impl ChannelStdout {
    fn new(
        tx: tokio::sync::mpsc::UnboundedSender<bytes::BytesMut>,
        queued: Arc<AtomicUsize>,
        is_tty: bool,
    ) -> Self {
        Self { tx, queued, is_tty }
    }

    /// Queues `buf` for the session, or drops it when too much is
    /// already waiting.
    fn push(&self, buf: &[u8]) {
        if !buf.is_empty() && self.queued.load(Ordering::Relaxed) < CAPTURE_LIMIT {
            self.queued.fetch_add(buf.len(), Ordering::Relaxed);
            let _ = self.tx.send(bytes::BytesMut::from(buf));
        }
    }
}

impl IsTerminal for ChannelStdout {
    fn is_terminal(&self) -> bool {
        self.is_tty
    }
}

impl StdoutStream for ChannelStdout {
    fn async_stream(&self) -> Box<dyn tokio::io::AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }
}

impl tokio::io::AsyncWrite for ChannelStdout {
    fn poll_write(
        self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        self.push(buf);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

struct BytesChannelProducer {
    rx: tokio::sync::mpsc::UnboundedReceiver<bytes::BytesMut>,
    queued: Arc<AtomicUsize>,
}

impl<D> wasmtime::component::StreamProducer<D> for BytesChannelProducer {
    type Item = u8;
    type Buffer = bytes::BytesMut;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<'a, D>,
        mut dst: wasmtime::component::Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<Result<wasmtime::component::StreamResult>> {
        if dst.remaining(&mut store)? == Some(0) {
            return Poll::Ready(Ok(wasmtime::component::StreamResult::Completed));
        }
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(chunk)) => {
                self.queued.fetch_sub(chunk.len(), Ordering::Relaxed);
                dst.set_buffer(chunk);
                Poll::Ready(Ok(wasmtime::component::StreamResult::Completed))
            }
            Poll::Ready(None) => Poll::Ready(Ok(wasmtime::component::StreamResult::Dropped)),
            Poll::Pending if finish => {
                Poll::Ready(Ok(wasmtime::component::StreamResult::Cancelled))
            }
            Poll::Pending => Poll::Pending,
        }
    }
}

struct BoolChannelProducer {
    rx: tokio::sync::mpsc::UnboundedReceiver<bool>,
}

impl<D> wasmtime::component::StreamProducer<D> for BoolChannelProducer {
    type Item = bool;
    type Buffer = wasmtime::component::VecBuffer<bool>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<'a, D>,
        mut dst: wasmtime::component::Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<Result<wasmtime::component::StreamResult>> {
        let max_items = dst.remaining(&mut store)?.unwrap_or(16);
        if max_items == 0 {
            return Poll::Ready(Ok(wasmtime::component::StreamResult::Completed));
        }
        let first = match self.rx.poll_recv(cx) {
            Poll::Ready(Some(v)) => v,
            Poll::Ready(None) => {
                return Poll::Ready(Ok(wasmtime::component::StreamResult::Dropped));
            }
            Poll::Pending if finish => {
                return Poll::Ready(Ok(wasmtime::component::StreamResult::Cancelled));
            }
            Poll::Pending => return Poll::Pending,
        };
        let mut batch = Vec::with_capacity(max_items.min(16));
        batch.push(first);
        while batch.len() < max_items {
            match self.rx.try_recv() {
                Ok(v) => batch.push(v),
                Err(_) => break,
            }
        }
        dst.set_buffer(batch.into());
        Poll::Ready(Ok(wasmtime::component::StreamResult::Completed))
    }
}

/// An interactive component session in progress.
pub struct SessionState {
    result_rx: tokio::sync::watch::Receiver<Option<SessionFinished>>,
    stdin_tx: Arc<Mutex<Option<tokio::sync::mpsc::Sender<Vec<u8>>>>>,
    stdout_rx: Option<(tokio::sync::mpsc::UnboundedReceiver<bytes::BytesMut>, Arc<AtomicUsize>)>,
    stderr_rx: Option<(tokio::sync::mpsc::UnboundedReceiver<bytes::BytesMut>, Arc<AtomicUsize>)>,
    raw_mode_rx: Option<tokio::sync::mpsc::UnboundedReceiver<bool>>,
    virtual_terminal: Option<Arc<crate::terminal::VirtualTerminal>>,
    stop_flag: Arc<AtomicBool>,
    stop_tx: Arc<Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
}

impl SessionState {
    fn stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(tx) = self.stop_tx.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = tx.send(());
        }
        let _ = self.stdin_tx.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

fn start_session(
    state: &mut ComponentState,
    source: SessionSource,
    refused: Option<String>,
    options: wasm_interactive::SpawnOptions,
) -> Result<Resource<SessionState>> {
    let grant = state.granted("running components")?;
    let raw_dirs: Vec<(String, String)> = options
        .dirs
        .iter()
        .map(|m| (m.source.clone(), m.target.clone()))
        .collect();
    let (dirs, vfs, refused) = resolve_child_mounts(state, &raw_dirs, options.vfs, refused)?;
    let (virtual_terminal, raw_mode_rx) = match options.terminal {
        Some(size) => {
            let (vt, rx) = crate::terminal::VirtualTerminal::new(size.columns, size.rows);
            (Some(vt), Some(rx))
        }
        None => (None, None),
    };
    let config = SessionConfig {
        source,
        args: options.args,
        env: options.env,
        inherit_env: options.inherit_env,
        dirs,
        vfs,
        invoke: options.invoke,
        spawn: options.grant && grant.spawn,
        extensions: options.grant_extensions && grant.extensions,
        timeout: if options.timeout_nanos > 0 {
            Some(Duration::from_nanos(options.timeout_nanos as u64))
        } else {
            None
        },
        debug: options.debug,
        virtual_terminal: virtual_terminal.clone(),
    };
    let (stdin_tx, stdin_rx) = tokio::sync::mpsc::channel::<Vec<u8>>(64);
    let (stdout_tx, stdout_rx) = tokio::sync::mpsc::unbounded_channel::<bytes::BytesMut>();
    let (stderr_tx, stderr_rx) = tokio::sync::mpsc::unbounded_channel::<bytes::BytesMut>();
    let stdout_queued = Arc::new(AtomicUsize::new(0));
    let stderr_queued = Arc::new(AtomicUsize::new(0));
    let (result_tx, result_rx) = tokio::sync::watch::channel(None);
    let stop_flag = Arc::new(AtomicBool::new(false));
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();

    let is_tty = virtual_terminal.is_some();
    let child_stdin = ChannelStdin::new(stdin_rx, is_tty);
    let child_stdout = ChannelStdout::new(stdout_tx, Arc::clone(&stdout_queued), is_tty);
    let child_stderr = ChannelStdout::new(stderr_tx, Arc::clone(&stderr_queued), is_tty);
    let thread_stop_flag = Arc::clone(&stop_flag);
    let thread_vt = virtual_terminal.clone();

    std::thread::Builder::new()
        .stack_size(crate::engine::DEFAULT_ASYNC_STACK_SIZE)
        .spawn(move || {
            let finished = match refused {
                Some(message) => SessionFinished::failed(message),
                None => match crate::engine::interruptible_component_engine(config.debug) {
                    Ok(engine) => run_session(
                        &engine,
                        config,
                        child_stdin,
                        child_stdout,
                        child_stderr,
                        thread_stop_flag,
                        stop_rx,
                    ),
                    Err(e) => SessionFinished::failed(format!("{e:#}")),
                },
            };
            if let Some(vt) = thread_vt {
                vt.close();
            }
            let _ = result_tx.send(Some(finished));
        })
        .context("failed to spawn interactive session thread")?;

    state
        .table
        .push(SessionState {
            result_rx,
            stdin_tx: Arc::new(Mutex::new(Some(stdin_tx))),
            stdout_rx: Some((stdout_rx, stdout_queued)),
            stderr_rx: Some((stderr_rx, stderr_queued)),
            raw_mode_rx,
            virtual_terminal,
            stop_flag,
            stop_tx: Arc::new(Mutex::new(Some(stop_tx))),
        })
        .context("failed to push the session resource")
}

impl wasm_interactive::Host for ComponentState {}

impl wasm_interactive::HostSession for ComponentState {
    fn from_path(
        &mut self,
        path: String,
        options: wasm_interactive::SpawnOptions,
    ) -> Result<Resource<SessionState>> {
        let (module_path, vfs_binary, refused) = resolve_child_binary(self, &path, options.vfs)?;
        let source = match vfs_binary {
            Some((bridge, vfs_path)) => SessionSource::VfsPath(bridge, vfs_path),
            None => SessionSource::Path(module_path),
        };
        start_session(self, source, refused, options)
    }

    fn from_bytes(
        &mut self,
        bytes: Vec<u8>,
        options: wasm_interactive::SpawnOptions,
    ) -> Result<Resource<SessionState>> {
        let _ = self.granted("running components")?;
        start_session(self, SessionSource::Bytes(bytes), None, options)
    }

    fn close_stdin(&mut self, this: Resource<SessionState>) -> Result<()> {
        let session = self.table.get(&this).context("session")?;
        let _ = session
            .stdin_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        Ok(())
    }

    fn resize_terminal(
        &mut self,
        this: Resource<SessionState>,
        size: wasm_interactive::TerminalSize,
    ) -> Result<()> {
        let session = self.table.get(&this).context("session")?;
        if let Some(vt) = &session.virtual_terminal {
            vt.resize(size.columns, size.rows);
        }
        Ok(())
    }

    fn is_raw_mode(&mut self, this: Resource<SessionState>) -> Result<bool> {
        let session = self.table.get(&this).context("session")?;
        Ok(session
            .virtual_terminal
            .as_ref()
            .is_some_and(|vt| vt.is_raw_mode()))
    }

    fn stop(&mut self, this: Resource<SessionState>) -> Result<()> {
        let session = self.table.get(&this).context("session")?;
        session.stop();
        Ok(())
    }

    fn drop(&mut self, rep: Resource<SessionState>) -> Result<()> {
        let session = self.table.delete(rep).context("session")?;
        session.stop();
        Ok(())
    }
}

impl<T: 'static> wasm_interactive::HostSessionWithStore<T> for ComponentData {
    fn stdout(
        mut host: wasmtime::component::Access<'_, T, Self>,
        this: Resource<SessionState>,
    ) -> Result<wasmtime::component::StreamReader<u8>> {
        let taken = host
            .get()
            .table
            .get_mut(&this)
            .context("session")?
            .stdout_rx
            .take();
        match taken {
            Some((rx, queued)) => {
                wasmtime::component::StreamReader::new(&mut host, BytesChannelProducer { rx, queued })
            }
            None => wasmtime::component::StreamReader::new(&mut host, std::iter::empty::<u8>()),
        }
    }

    fn stderr(
        mut host: wasmtime::component::Access<'_, T, Self>,
        this: Resource<SessionState>,
    ) -> Result<wasmtime::component::StreamReader<u8>> {
        let taken = host
            .get()
            .table
            .get_mut(&this)
            .context("session")?
            .stderr_rx
            .take();
        match taken {
            Some((rx, queued)) => {
                wasmtime::component::StreamReader::new(&mut host, BytesChannelProducer { rx, queued })
            }
            None => wasmtime::component::StreamReader::new(&mut host, std::iter::empty::<u8>()),
        }
    }

    fn raw_mode_events(
        mut host: wasmtime::component::Access<'_, T, Self>,
        this: Resource<SessionState>,
    ) -> Result<wasmtime::component::StreamReader<bool>> {
        let taken = host
            .get()
            .table
            .get_mut(&this)
            .context("session")?
            .raw_mode_rx
            .take();
        match taken {
            Some(rx) => {
                wasmtime::component::StreamReader::new(&mut host, BoolChannelProducer { rx })
            }
            None => wasmtime::component::StreamReader::new(&mut host, std::iter::empty::<bool>()),
        }
    }

    async fn write_stdin(
        accessor: &wasmtime::component::Accessor<T, Self>,
        this: Resource<SessionState>,
        data: Vec<u8>,
    ) -> Result<bool> {
        let tx = accessor.with(|mut access| -> Result<_> {
            let session = access.get().table.get(&this).context("session")?;
            let guard = session.stdin_tx.lock().unwrap_or_else(|e| e.into_inner());
            Ok(guard.clone())
        })?;
        let Some(tx) = tx else {
            return Ok(false);
        };
        if data.is_empty() {
            return Ok(!tx.is_closed());
        }
        Ok(tx.send(data).await.is_ok())
    }

    async fn wait(
        accessor: &wasmtime::component::Accessor<T, Self>,
        this: Resource<SessionState>,
    ) -> Result<wasm_interactive::SessionResult> {
        let mut rx = accessor.with(|mut access| -> Result<_> {
            Ok(access
                .get()
                .table
                .get(&this)
                .context("session")?
                .result_rx
                .clone())
        })?;
        loop {
            if let Some(finished) = rx.borrow_and_update().as_ref() {
                return Ok(finished.to_wit());
            }
            if rx.changed().await.is_err() {
                return Ok(
                    SessionFinished::failed("the session's thread vanished".to_string()).to_wit(),
                );
            }
        }
    }
}

/// Runs an interactive session (component or core module) with streaming stdio,
/// virtual terminal support, and cooperative + epoch-based cancellation.
fn run_session(
    engine: &Engine,
    config: SessionConfig,
    child_stdin: ChannelStdin,
    child_stdout: ChannelStdout,
    child_stderr: ChannelStdout,
    stop_flag: Arc<AtomicBool>,
    mut stop_rx: tokio::sync::oneshot::Receiver<()>,
) -> SessionFinished {
    if stop_flag.load(Ordering::Acquire) {
        return SessionFinished::stopped(0);
    }
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => return SessionFinished::failed(format!("failed to start a runtime: {e}")),
    };
    let component = match &config.source {
        SessionSource::Path(path) => {
            if !path.is_file() {
                return SessionFinished::failed(format!("no such file: {}", path.display()));
            }
            if crate::core_module::is_core_module_file(path).unwrap_or(false) {
                let module = match crate::cache::load_module_variant(engine, path, config.debug, true)
                {
                    Ok(m) => m,
                    Err(e) => return SessionFinished::failed(format!("{e:#}")),
                };
                return crate::core_module::run_session_module(
                    engine,
                    module,
                    &config.invoke,
                    &config.env,
                    config.timeout,
                    stop_flag,
                );
            }
            match crate::cache::load_component_variant(engine, path, config.debug, true) {
                Ok(c) => c,
                Err(e) => return SessionFinished::failed(format!("{e:#}")),
            }
        }
        SessionSource::Bytes(bytes) => {
            if crate::core_module::is_core_module_bytes(bytes) {
                let module = match wasmtime::Module::new(engine, bytes) {
                    Ok(m) => m,
                    Err(e) => return SessionFinished::failed(format!("{e:#}")),
                };
                return crate::core_module::run_session_module(
                    engine,
                    module,
                    &config.invoke,
                    &config.env,
                    config.timeout,
                    stop_flag,
                );
            }
            match Component::new(engine, bytes) {
                Ok(c) => c,
                Err(e) => return SessionFinished::failed(format!("{e:#}")),
            }
        }
        SessionSource::VfsPath(bridge, vfs_path) => {
            let bytes = match runtime.block_on(bridge.read_file(vfs_path.clone())) {
                Ok(b) => b,
                Err(code) => return SessionFinished::failed(format!("reading {vfs_path}: {code:?}")),
            };
            if crate::core_module::is_core_module_bytes(&bytes) {
                let module = match wasmtime::Module::new(engine, &bytes) {
                    Ok(m) => m,
                    Err(e) => return SessionFinished::failed(format!("{e:#}")),
                };
                return crate::core_module::run_session_module(
                    engine,
                    module,
                    &config.invoke,
                    &config.env,
                    config.timeout,
                    stop_flag,
                );
            }
            match Component::new(engine, &bytes) {
                Ok(c) => c,
                Err(e) => return SessionFinished::failed(format!("{e:#}")),
            }
        }
    };

    if stop_flag.load(Ordering::Acquire) {
        return SessionFinished::stopped(0);
    }

    let mut wasi = WasiCtxBuilder::new();
    wasi.args(&config.args);
    if config.inherit_env {
        wasi.envs(&crate::inherited_env_with(&config.env));
    } else {
        wasi.envs(&config.env);
    }
    if config.vfs.is_none() {
        for (guest, host) in &config.dirs {
            if let Err(e) = wasi.preopened_dir(host, guest, FsPerms::ReadWrite) {
                return SessionFinished::failed(format!("preopening {}: {e:#}", host.display()));
            }
        }
    }
    let inherited_stdio = InheritedStdio {
        stdin: child_stdin.clone(),
        stdout: child_stdout.clone(),
        stderr: child_stderr.clone(),
    };
    wasi.stdin(child_stdin);
    wasi.stdout(child_stdout);
    wasi.stderr(child_stderr);

    let grant = if config.spawn || config.extensions {
        Some(Grant {
            path_map: config.dirs.clone(),
            debug: config.debug,
            spawn: config.spawn,
            extensions: config.extensions,
        })
    } else {
        None
    };

    let terminal_backend = match config.virtual_terminal {
        Some(vt) => TerminalBackend::Virtual(vt),
        None => TerminalBackend::None,
    };

    let mut state = ComponentState::new(engine, wasi.build(), grant)
        .with_terminal(terminal_backend)
        .with_inherited_stdio(inherited_stdio);
    let use_vfs = if let Some(mounted) = config.vfs {
        state = state.with_vfs(mounted);
        true
    } else {
        false
    };
    let mut store = Store::new(engine, state);
    let linker = match linker_for_with_vfs(engine, &component, use_vfs) {
        Ok(l) => l,
        Err(e) => return SessionFinished::failed(format!("{e:#}")),
    };
    let _ = crate::engine::reserve_gc_heap(&mut store);
    let _ = crate::engine::reserve_gc_heap_for_run(&mut store, &config.env);

    let t0 = Instant::now();
    let deadline = config.timeout.map(|limit| t0 + limit);
    let stop_for_cb = Arc::clone(&stop_flag);
    store.set_epoch_deadline(1);
    store.epoch_deadline_callback(move |_| {
        if stop_for_cb.load(Ordering::Acquire)
            || deadline.is_some_and(|limit| Instant::now() >= limit)
        {
            Ok(UpdateDeadline::Interrupt)
        } else {
            Ok(UpdateDeadline::Continue(1))
        }
    });

    enum CallExit {
        Completed(Result<Vec<Val>>),
        Stopped,
        TimedOut,
    }

    let exit = runtime.block_on(async {
        let invoke_fut = async {
            let instance: Instance = linker.instantiate_async(&mut store, &component).await?;
            store.data_mut().component = Some(component.clone());
            store.data_mut().instance = Some(instance);
            let func = instance
                .get_func(&mut store, &config.invoke)
                .ok_or_else(|| format_err!("failed to find `{}` export", config.invoke))?;
            let count = func.ty(&store).results().len();
            let mut results = vec![Val::Bool(false); count];
            func.call_async(&mut store, &[], &mut results).await?;
            Ok(results)
        };
        if let Some(limit) = deadline {
            let sleep = tokio::time::sleep_until(tokio::time::Instant::from_std(limit));
            tokio::select! {
                biased;
                _ = &mut stop_rx => CallExit::Stopped,
                _ = sleep => CallExit::TimedOut,
                res = invoke_fut => CallExit::Completed(res),
            }
        } else {
            tokio::select! {
                biased;
                _ = &mut stop_rx => CallExit::Stopped,
                res = invoke_fut => CallExit::Completed(res),
            }
        }
    });

    let call_nanos = t0.elapsed().as_nanos() as i64;
    let (outcome, exit_code, result_text, message) = match exit {
        CallExit::Stopped => (SessionOutcome::Stopped, -1, String::new(), "stopped".to_string()),
        CallExit::TimedOut => (
            SessionOutcome::TimedOut,
            -1,
            String::new(),
            "stopped at its time limit".to_string(),
        ),
        CallExit::Completed(Ok(results)) => {
            let code = match results.first() {
                Some(Val::S32(code)) => *code,
                Some(Val::U32(code)) => *code as i32,
                _ => 0,
            };
            let text = results.first().map(format_val).unwrap_or_default();
            (SessionOutcome::Returned, code, text, String::new())
        }
        CallExit::Completed(Err(e)) => {
            if let Some(code) = crate::exit_code(&e) {
                (SessionOutcome::Exited, code, String::new(), String::new())
            } else if e.downcast_ref::<Trap>() == Some(&Trap::Interrupt) {
                if stop_flag.load(Ordering::Acquire) {
                    (SessionOutcome::Stopped, -1, String::new(), "stopped".to_string())
                } else {
                    (
                        SessionOutcome::TimedOut,
                        -1,
                        String::new(),
                        "stopped at its time limit".to_string(),
                    )
                }
            } else {
                let mut message = format!("{e:?}");
                if let Some(bt) = e.downcast_ref::<wasmtime::WasmBacktrace>() {
                    message.push_str(&format!("\nWasm Backtrace:\n{bt}"));
                }
                (SessionOutcome::Trapped, -1, String::new(), message)
            }
        }
    };

    drop(store);
    drop(linker);
    drop(component);
    crate::trim_allocator();

    SessionFinished {
        outcome,
        exit_code,
        result_text,
        message,
        call_nanos,
    }
}

/// Formats a component value the way `zena run` prints a program's
/// return value: scalars plainly, anything else in its debug form.
pub fn format_val(val: &Val) -> String {
    match val {
        Val::Bool(b) => b.to_string(),
        Val::S8(i) => i.to_string(),
        Val::U8(i) => i.to_string(),
        Val::S16(i) => i.to_string(),
        Val::U16(i) => i.to_string(),
        Val::S32(i) => i.to_string(),
        Val::U32(i) => i.to_string(),
        Val::S64(i) => i.to_string(),
        Val::U64(i) => i.to_string(),
        Val::Float32(f) => f.to_string(),
        Val::Float64(f) => f.to_string(),
        Val::String(s) => s.clone(),
        other => format!("{other:?}"),
    }
}

/// The exit status a component's `main` returned: its first result when
/// that is an integer, else 0.
pub fn exit_status(results: &[Val]) -> i32 {
    match results.first() {
        Some(Val::S32(code)) => *code,
        Some(Val::U32(code)) => *code as i32,
        Some(Val::S64(code)) => *code as i32,
        Some(Val::U64(code)) => *code as i32,
        _ => 0,
    }
}

/// Writes a component's `.cwasm` beside it now, so later runs skip
/// Cranelift.
fn precompile_component(path: &Path, debug: bool) -> anyhow::Result<()> {
    if !path.is_file() {
        return Err(anyhow::anyhow!("no such file: {}", path.display()));
    }
    let engine = crate::engine::shared_component_engine(debug)?;
    crate::cache::precompile_component(&engine, path, debug)?;
    Ok(())
}

/// [`precompile_component`], for a core module. It compiles on the same
/// engine, whose settings are a superset of what a core module needs,
/// so its cache file is the one a later run reads.
fn precompile_core_module(path: &Path, debug: bool) -> anyhow::Result<()> {
    let engine = crate::engine::shared_component_engine(debug)?;
    crate::cache::precompile_module(&engine, path, debug)?;
    Ok(())
}

// ============================================================================
// zena:host/http-server
// ============================================================================

type ResponseBody =
    http_body_util::combinators::UnsyncBoxBody<bytes::Bytes, wasmtime_wasi_http::Error>;

type PendingResponseSender = tokio::sync::oneshot::Sender<http::Response<ResponseBody>>;

struct SharedIncomingState {
    body: Option<hyper::body::Incoming>,
    polled: bool,
    abandoned: Arc<std::sync::atomic::AtomicBool>,
}

/// Shares a non-empty `hyper::body::Incoming` between the WASI request
/// resource and the Hyper response lifecycle so dropping either one drops the
/// unread body. Hyper's `poll_drain_or_close_read` then drains a buffered body
/// in place to keep HTTP/1.1 keep-alive open, or disables keep-alive and
/// writes `Connection: close` when unread bytes remain.
#[derive(Clone, Default)]
struct SharedIncomingBody(Option<Arc<Mutex<SharedIncomingState>>>);

impl SharedIncomingBody {
    fn new(body: hyper::body::Incoming, abandoned: Arc<std::sync::atomic::AtomicBool>) -> Self {
        if http_body::Body::is_end_stream(&body) {
            Self(None)
        } else {
            Self(Some(Arc::new(Mutex::new(SharedIncomingState {
                body: Some(body),
                polled: false,
                abandoned,
            }))))
        }
    }

    fn release(&self) {
        let Some(state) = &self.0 else {
            return;
        };
        let body = {
            let mut guard = state.lock().unwrap();
            let taken = guard.body.take();
            if taken
                .as_ref()
                .is_some_and(|b| !http_body::Body::is_end_stream(b))
            {
                guard
                    .abandoned
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            taken
        };
        drop(body);
    }

    fn release_if_unpolled(&self) {
        let Some(state) = &self.0 else {
            return;
        };
        let body = {
            let mut guard = state.lock().unwrap();
            if !guard.polled {
                let taken = guard.body.take();
                if taken
                    .as_ref()
                    .is_some_and(|b| !http_body::Body::is_end_stream(b))
                {
                    guard
                        .abandoned
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                }
                taken
            } else {
                None
            }
        };
        drop(body);
    }
}

impl http_body::Body for SharedIncomingBody {
    type Data = bytes::Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        let Some(state) = &self.0 else {
            return std::task::Poll::Ready(None);
        };
        let mut guard = state.lock().unwrap();
        guard.polled = true;
        let Some(inner) = guard.body.as_mut() else {
            return std::task::Poll::Ready(None);
        };
        let poll = std::pin::Pin::new(&mut *inner).poll_frame(cx);
        match &poll {
            std::task::Poll::Ready(None) => guard.body = None,
            std::task::Poll::Ready(Some(Ok(_))) if http_body::Body::is_end_stream(inner) => {
                guard.body = None;
            }
            _ => {}
        }
        poll
    }

    fn is_end_stream(&self) -> bool {
        let Some(state) = &self.0 else {
            return true;
        };
        state
            .lock()
            .unwrap()
            .body
            .as_ref()
            .is_none_or(http_body::Body::is_end_stream)
    }

    fn size_hint(&self) -> http_body::SizeHint {
        let Some(state) = &self.0 else {
            return http_body::SizeHint::with_exact(0);
        };
        match state.lock().unwrap().body.as_ref() {
            Some(inner) => http_body::Body::size_hint(inner),
            None => http_body::SizeHint::with_exact(0),
        }
    }
}

impl Drop for SharedIncomingBody {
    fn drop(&mut self) {
        self.release();
    }
}

struct ReleaseIncomingOnFinish {
    inner: ResponseBody,
    req_body: SharedIncomingBody,
}

impl http_body::Body for ReleaseIncomingOnFinish {
    type Data = bytes::Bytes;
    type Error = wasmtime_wasi_http::Error;

    fn poll_frame(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<std::result::Result<http_body::Frame<Self::Data>, Self::Error>>>
    {
        let poll = std::pin::Pin::new(&mut self.inner).poll_frame(cx);
        match &poll {
            std::task::Poll::Ready(None) => self.req_body.release(),
            std::task::Poll::Ready(Some(Ok(_))) if http_body::Body::is_end_stream(&self.inner) => {
                self.req_body.release();
            }
            _ => {}
        }
        poll
    }

    fn is_end_stream(&self) -> bool {
        http_body::Body::is_end_stream(&self.inner)
    }

    fn size_hint(&self) -> http_body::SizeHint {
        http_body::Body::size_hint(&self.inner)
    }
}

impl Drop for ReleaseIncomingOnFinish {
    fn drop(&mut self) {
        self.req_body.release();
    }
}

struct IncomingRequest {
    req: http::Request<SharedIncomingBody>,
    authority: Option<http::uri::Authority>,
    res_tx: PendingResponseSender,
}

pub struct ResponseWriterState {
    tx: Option<PendingResponseSender>,
}

impl Drop for ResponseWriterState {
    fn drop(&mut self) {
        if let Some(sender) = self.tx.take() {
            use http_body_util::BodyExt as _;
            let err_resp = http::Response::builder()
                .status(http::StatusCode::INTERNAL_SERVER_ERROR)
                .body(
                    http_body_util::Full::new(bytes::Bytes::from_static(b"request handler aborted"))
                        .map_err(|e: std::convert::Infallible| -> wasmtime_wasi_http::Error { match e {} })
                        .boxed_unsync(),
                )
                .unwrap();
            let _ = sender.send(err_resp);
        }
    }
}

/// Host-side state for a bound `zena:http-server/server` resource.
pub struct ServerState {
    port: u16,
    request_rx: Arc<Mutex<tokio::sync::mpsc::Receiver<IncomingRequest>>>,
    shutdown_flag: Arc<std::sync::atomic::AtomicBool>,
    /// Oneshot sender paired with the accept loop's `tokio::select!`.
    /// Dropping it wakes the accept loop so it drops the `TcpListener`, aborts
    /// active connection tasks, and exits.
    shutdown_tx: Option<tokio::sync::oneshot::Sender<()>>,
    /// Signals once the accept task has dropped the listener and joined its
    /// connection tasks on the shared HTTP runtime.
    closed_rx: Option<std::sync::mpsc::Receiver<()>>,
}

impl ServerState {
    /// Stops the accept loop, closes the request channel, and waits for the
    /// accept task to drop the listener and abort its connections so the OS
    /// port is unbound before `server.close()` or `drop` returns.
    fn shutdown(&mut self) {
        self.shutdown_flag
            .store(true, std::sync::atomic::Ordering::Relaxed);
        // Dropping `shutdown_tx` resolves `shutdown_rx` in the accept loop's
        // `tokio::select!`, causing it to break and drop the `TcpListener`.
        let _ = self.shutdown_tx.take();
        if let Ok(mut rx) = self.request_rx.lock() {
            rx.close();
        }
        if let Some(rx) = self.closed_rx.take() {
            let _ = rx.recv();
        }
    }
}

struct RequestStreamProducer {
    rx: Arc<Mutex<tokio::sync::mpsc::Receiver<IncomingRequest>>>,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
}

impl wasmtime::component::StreamProducer<ComponentState> for RequestStreamProducer {
    type Item = (
        Resource<wasmtime_wasi_http::p3::Request>,
        Resource<ResponseWriterState>,
    );
    type Buffer = wasmtime::component::VecBuffer<Self::Item>;

    fn poll_produce<'a>(
        self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        mut store: StoreContextMut<'a, ComponentState>,
        mut destination: wasmtime::component::Destination<'a, Self::Item, Self::Buffer>,
        _finish: bool,
    ) -> std::task::Poll<Result<wasmtime::component::StreamResult>> {
        let max_items = destination.remaining(&mut store)?.unwrap_or(64).max(1);
        let mut rx = self.rx.lock().unwrap();
        let first = match rx.poll_recv(cx) {
            std::task::Poll::Ready(Some(item)) => item,
            std::task::Poll::Ready(None) => {
                return std::task::Poll::Ready(Ok(wasmtime::component::StreamResult::Dropped));
            }
            std::task::Poll::Pending => {
                if self.shutdown.load(std::sync::atomic::Ordering::Relaxed) {
                    return std::task::Poll::Ready(Ok(wasmtime::component::StreamResult::Dropped));
                }
                return std::task::Poll::Pending;
            }
        };
        let mut batch = Vec::with_capacity(max_items.min(16));
        let push_item = |store: &mut StoreContextMut<'_, ComponentState>,
                         IncomingRequest {
                             req,
                             authority,
                             res_tx,
                         }|
         -> Result<Self::Item> {
            let (mut wasi_req, _body_fut) = wasmtime_wasi_http::p3::Request::from_http(
                &mut store.data_mut().http_hooks,
                req,
            );
            if wasi_req.scheme.is_none() {
                wasi_req.scheme = Some(http::uri::Scheme::HTTP);
            }
            if wasi_req.authority.is_none() {
                wasi_req.authority = authority;
            }
            let req_res = store.data_mut().table.push(wasi_req)?;
            let writer_res = store.data_mut().table.push(ResponseWriterState {
                tx: Some(res_tx),
            })?;
            Ok((req_res, writer_res))
        };
        batch.push(push_item(&mut store, first)?);
        while batch.len() < max_items {
            match rx.try_recv() {
                Ok(item) => batch.push(push_item(&mut store, item)?),
                Err(_) => break,
            }
        }
        drop(rx);
        destination.set_buffer(wasmtime::component::VecBuffer::from(batch));
        std::task::Poll::Ready(Ok(wasmtime::component::StreamResult::Completed))
    }
}

impl http_server::Host for ComponentState {}

// ============================================================================
// zena:host/secrets
// ============================================================================

impl secrets::Host for ComponentState {
    fn write_private(
        &mut self,
        path: String,
        contents: Vec<u8>,
    ) -> Result<std::result::Result<(), String>> {
        let grant = self.granted("writing private files")?;
        let Some(host) = translate(&path, &grant.path_map) else {
            return Ok(Err(format!("{path} is outside the preopened directories")));
        };
        Ok(write_private(&host, &contents).map_err(|e| format!("{path}: {e}")))
    }

    fn read_hidden(&mut self, prompt: String) -> Result<std::result::Result<String, String>> {
        self.granted("reading from the terminal")?;
        Ok(read_hidden(&prompt).map_err(|e| e.to_string()))
    }
}

/// Writes `contents` to `path` as a file only its owner can read or
/// write. The mode is set before anything is written, so the contents
/// are never readable by others, whether the file is new or not.
#[cfg(unix)]
fn write_private(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    file.set_len(0)?;
    file.write_all(contents)?;
    file.sync_all()
}

/// Writes `contents` to `path`. Outside Unix the file keeps the
/// permissions its directory gives it.
#[cfg(not(unix))]
fn write_private(path: &std::path::Path, contents: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, contents)
}

// ============================================================================
// zena:host/permissions
// ============================================================================

impl permissions::Host for ComponentState {
    fn is_executable(&mut self, path: String) -> Result<std::result::Result<bool, String>> {
        let grant = self.granted("reading file permissions")?;
        let Some(host) = translate(&path, &grant.path_map) else {
            return Ok(Err(format!("{path} is outside the preopened directories")));
        };
        Ok(file_is_executable(&host).map_err(|e| format!("{path}: {e}")))
    }

    fn set_executable(
        &mut self,
        path: String,
        executable: bool,
    ) -> Result<std::result::Result<(), String>> {
        let grant = self.granted("setting file permissions")?;
        let Some(host) = translate(&path, &grant.path_map) else {
            return Ok(Err(format!("{path} is outside the preopened directories")));
        };
        Ok(set_file_executable(&host, executable).map_err(|e| format!("{path}: {e}")))
    }
}

#[cfg(unix)]
fn file_is_executable(path: &std::path::Path) -> std::io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    Ok((mode & 0o111) != 0)
}

#[cfg(not(unix))]
fn file_is_executable(path: &std::path::Path) -> std::io::Result<bool> {
    let _ = std::fs::metadata(path)?;
    Ok(false)
}

#[cfg(unix)]
fn set_file_executable(path: &std::path::Path, executable: bool) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)?.permissions().mode();
    let next = if executable {
        // Grant execute wherever read is set (e.g. 0644 -> 0755, 0600 -> 0700),
        // always including owner execute.
        mode | ((mode & 0o444) >> 2) | 0o100
    } else {
        mode & !0o111
    };
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(next))
}

#[cfg(not(unix))]
fn set_file_executable(path: &std::path::Path, _executable: bool) -> std::io::Result<()> {
    let _ = std::fs::metadata(path)?;
    Ok(())
}

/// Writes `prompt` to stderr and reads a line from stdin with the
/// terminal's echo off, restoring it afterwards.
#[cfg(unix)]
fn read_hidden(prompt: &str) -> std::io::Result<String> {
    use std::io::{BufRead, Write};
    // SAFETY: `isatty`, `tcgetattr` and `tcsetattr` only read and write
    // the `termios` passed to them, which lives on this stack frame.
    unsafe {
        if libc::isatty(libc::STDIN_FILENO) != 1 {
            return Err(std::io::Error::other("stdin is not a terminal"));
        }
        let mut saved: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(libc::STDIN_FILENO, &mut saved) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        let mut hidden = saved;
        hidden.c_lflag &= !libc::ECHO;
        hidden.c_lflag |= libc::ECHONL;
        if libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &hidden) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        eprint!("{prompt}");
        let _ = std::io::stderr().flush();
        let mut line = String::new();
        let read = std::io::stdin().lock().read_line(&mut line);
        libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &saved);
        read?;
        Ok(line.trim_end_matches(['\r', '\n']).to_string())
    }
}

#[cfg(not(unix))]
fn read_hidden(_prompt: &str) -> std::io::Result<String> {
    Err(std::io::Error::other(
        "reading from the terminal without echo is not supported on this platform",
    ))
}

// ============================================================================
// zena:host/terminal
// ============================================================================

impl terminal::Host for ComponentState {
    fn stdout_size(&mut self) -> Result<Option<terminal::Size>> {
        let size = match &self.terminal {
            TerminalBackend::Host => crate::terminal::stdout_size(),
            TerminalBackend::Virtual(vt) => Some(vt.size()),
            TerminalBackend::None => None,
        };
        Ok(size.map(|(columns, rows)| terminal::Size { columns, rows }))
    }
}

impl terminal::HostRawMode for ComponentState {
    fn enter(
        &mut self,
    ) -> Result<std::result::Result<Resource<crate::terminal::RawMode>, String>> {
        let entered = match &self.terminal {
            TerminalBackend::Host => crate::terminal::RawMode::enter(),
            TerminalBackend::Virtual(vt) => crate::terminal::RawMode::enter_virtual(Arc::clone(vt)),
            TerminalBackend::None => Err("stdin is not a terminal".into()),
        };
        Ok(match entered {
            Ok(raw) => Ok(self.table.push(raw)?),
            Err(why) => Err(why),
        })
    }

    fn drop(&mut self, raw: Resource<crate::terminal::RawMode>) -> Result<()> {
        self.table.delete(raw)?;
        Ok(())
    }
}

impl http_server::HostResponseWriterWithStore<ComponentState> for HasSelf<ComponentState> {
    fn respond(
        mut host: wasmtime::component::Access<'_, ComponentState, Self>,
        writer: Resource<ResponseWriterState>,
        response: Resource<wasmtime_wasi_http::p3::Response>,
    ) -> Result<()> {
        let mut writer_state = host.as_context_mut().data_mut().table.delete(writer)?;
        let resp = host.as_context_mut().data_mut().table.delete(response)?;
        if let Some(sender) = writer_state.tx.take() {
            let http_res = resp.into_http(&mut host, async { Ok(()) })?;
            let _ = sender.send(http_res);
        }
        Ok(())
    }
}

fn internal_error_response() -> http::Response<ResponseBody> {
    use http_body_util::BodyExt as _;
    http::Response::builder()
        .status(http::StatusCode::INTERNAL_SERVER_ERROR)
        .header(http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(
            http_body_util::Full::new(bytes::Bytes::from_static(b"Internal Server Error\n"))
                .map_err(|e: std::convert::Infallible| -> wasmtime_wasi_http::Error { match e {} })
                .boxed_unsync(),
        )
        .unwrap()
}

/// Default maximum byte budget for a `wasmtime_wasi_http::FieldMap`, matching
/// `WasiHttpCtx::new()`.
const WASI_HTTP_FIELD_SIZE_LIMIT: usize = 128 * 1024;

fn build_text_response(
    hooks: &mut dyn wasmtime_wasi_http::WasiHttpHooks,
    status: u16,
    content_type: String,
    headers: Vec<(String, String)>,
    body: String,
) -> Option<http::Response<ResponseBody>> {
    use http_body_util::BodyExt as _;
    if !(100..=599).contains(&status) {
        return None;
    }
    let status_code = http::StatusCode::from_u16(status).ok()?;
    let mut fields = wasmtime_wasi_http::FieldMap::new_mutable(WASI_HTTP_FIELD_SIZE_LIMIT);
    if !content_type.is_empty() {
        let ct_val = match content_type.as_str() {
            "application/json; charset=utf-8" => {
                http::HeaderValue::from_static("application/json; charset=utf-8")
            }
            "application/json" => http::HeaderValue::from_static("application/json"),
            "text/plain; charset=utf-8" => {
                http::HeaderValue::from_static("text/plain; charset=utf-8")
            }
            "text/html; charset=utf-8" => {
                http::HeaderValue::from_static("text/html; charset=utf-8")
            }
            _ => http::HeaderValue::try_from(content_type).ok()?,
        };
        fields
            .append_raw(http::header::CONTENT_TYPE, ct_val)
            .ok()?;
    }
    for (k, v) in headers {
        fields.append(hooks, k, v.into_bytes()).ok()?;
    }
    let body_bytes = bytes::Bytes::from(body.into_bytes());
    let body_len = body_bytes.len();
    if let Some(cl_val) = fields.get(http::header::CONTENT_LENGTH) {
        if status_code.is_informational() || status_code == http::StatusCode::NO_CONTENT {
            return None;
        }
        let cl: u64 = cl_val.to_str().ok()?.parse().ok()?;
        if body_len > 0 && cl != body_len as u64 {
            return None;
        }
    } else if body_len > 0
        && !status_code.is_informational()
        && status_code != http::StatusCode::NO_CONTENT
        && status_code != http::StatusCode::NOT_MODIFIED
    {
        fields
            .append_raw(
                http::header::CONTENT_LENGTH,
                http::HeaderValue::from(body_len),
            )
            .ok()?;
    }
    let mut resp = http::Response::new(
        http_body_util::Full::new(body_bytes)
            .map_err(|e: std::convert::Infallible| -> wasmtime_wasi_http::Error { match e {} })
            .boxed_unsync(),
    );
    *resp.status_mut() = status_code;
    *resp.headers_mut() = http::HeaderMap::from(fields);
    Some(resp)
}

impl http_server::HostResponseWriter for ComponentState {
    fn complete_text(
        &mut self,
        writer: Resource<ResponseWriterState>,
        status: u16,
        content_type: String,
        headers: Vec<(String, String)>,
        body: String,
    ) -> Result<()> {
        let mut writer_state = self.table.delete(writer)?;
        if let Some(sender) = writer_state.tx.take() {
            let resp = build_text_response(
                &mut self.http_hooks,
                status,
                content_type,
                headers,
                body,
            )
            .unwrap_or_else(internal_error_response);
            let _ = sender.send(resp);
        }
        Ok(())
    }

    fn drop(&mut self, rep: Resource<ResponseWriterState>) -> Result<()> {
        self.table.delete(rep)?;
        Ok(())
    }
}

impl http_server::HostServerWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn listen(
        mut host: wasmtime::component::Access<'_, ComponentState, Self>,
        self_: Resource<ServerState>,
    ) -> Result<
        wasmtime::component::StreamReader<(
            Resource<wasmtime_wasi_http::p3::Request>,
            Resource<ResponseWriterState>,
        )>,
    > {
        let (rx, shutdown) = {
            let server = host.get().table.get(&self_)?;
            (server.request_rx.clone(), server.shutdown_flag.clone())
        };
        let producer = RequestStreamProducer { rx, shutdown };
        wasmtime::component::StreamReader::new(&mut host, producer)
    }
}

/// What the inbound server allows each connection: how long it may take to
/// send a request's headers, the first request's or the next one's on a
/// kept-alive connection, before it is closed, and how many connections
/// may be open at once, the next waiting, unaccepted, for one to close.
/// Without them a slow client holds a connection as long as it likes, and
/// many hold every one.
#[derive(Clone, Copy, Debug)]
pub struct ServerLimits {
    pub header_read_timeout: Duration,
    pub max_connections: usize,
}

impl Default for ServerLimits {
    fn default() -> ServerLimits {
        ServerLimits {
            header_read_timeout: Duration::from_secs(30),
            max_connections: 1024,
        }
    }
}

impl ServerLimits {
    /// The defaults, with `ZENA_HTTP_HEADER_TIMEOUT_SECONDS` and
    /// `ZENA_HTTP_MAX_CONNECTIONS` in place of either when set to a
    /// positive whole number.
    pub fn from_env() -> ServerLimits {
        ServerLimits::from_vars(
            std::env::var("ZENA_HTTP_HEADER_TIMEOUT_SECONDS").ok(),
            std::env::var("ZENA_HTTP_MAX_CONNECTIONS").ok(),
        )
    }

    fn from_vars(timeout: Option<String>, connections: Option<String>) -> ServerLimits {
        let positive = |value: Option<String>| {
            value
                .and_then(|text| text.trim().parse::<u64>().ok())
                .filter(|n| *n > 0)
        };
        let mut limits = ServerLimits::default();
        if let Some(seconds) = positive(timeout) {
            limits.header_read_timeout = Duration::from_secs(seconds);
        }
        if let Some(count) = positive(connections) {
            limits.max_connections = count as usize;
        }
        limits
    }
}

fn parse_authority(authority: &str) -> Option<http::uri::Authority> {
    let authority = authority.trim();
    if authority.is_empty() {
        return None;
    }
    let has_port = match authority.rfind(']') {
        Some(i) => authority[i..].contains(':'),
        None => authority.contains(':'),
    };
    let parsed = http::uri::Authority::try_from(authority).ok()?;
    if has_port && parsed.port_u16().is_none() {
        return None;
    }
    Some(parsed)
}

/// Populates the `http` scheme and `Host` authority on incoming HTTP/1.x
/// requests before `Request::from_http` strips `Host` from the header map.
///
/// Rejects requests that violate RFC 9112 §3.2 (`HTTP/1.1` without `Host`,
/// multiple `Host` header fields, or a malformed `Host` authority) so the
/// accept loop answers `400 Bad Request` without invoking the guest. Returns
/// the resolved authority so request targets whose URI form cannot hold an
/// authority in `http::Uri` (such as `OPTIONS *`) still carry it onto
/// `wasmtime_wasi_http::p3::Request`.
fn populate_http1_uri(
    parts: &mut http::request::Parts,
) -> std::result::Result<Option<http::uri::Authority>, ()> {
    let mut hosts = parts.headers.get_all(http::header::HOST).iter();
    let host_authority = match hosts.next() {
        Some(val) => {
            if hosts.next().is_some() {
                return Err(());
            }
            let text = val.to_str().map_err(|_| ())?;
            Some(parse_authority(text).ok_or(())?)
        }
        None if parts.version >= http::Version::HTTP_11 => return Err(()),
        None => None,
    };
    let authority = parts.uri.authority().cloned().or(host_authority);
    if parts.uri.scheme().is_none()
        && parts.uri.path() != "*"
        && let Some(ref auth) = authority
    {
        let mut uri_parts = parts.uri.clone().into_parts();
        uri_parts.scheme = Some(http::uri::Scheme::HTTP);
        uri_parts.authority = Some(auth.clone());
        if uri_parts.path_and_query.is_none() {
            uri_parts.path_and_query = Some(http::uri::PathAndQuery::from_static("/"));
        }
        if let Ok(uri) = http::Uri::from_parts(uri_parts) {
            parts.uri = uri;
        }
    }
    Ok(authority)
}

/// Accepts connections on `listener` within `limits`, and sends each
/// request they carry to `request_tx`, until `shutdown_rx` fires or
/// `shutdown` is set.
async fn accept_connections(
    listener: tokio::net::TcpListener,
    limits: ServerLimits,
    request_tx: tokio::sync::mpsc::Sender<IncomingRequest>,
    mut shutdown_rx: tokio::sync::oneshot::Receiver<()>,
    shutdown: Arc<std::sync::atomic::AtomicBool>,
) {
    let permits = Arc::new(tokio::sync::Semaphore::new(limits.max_connections));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        while connections.try_join_next().is_some() {}
        if shutdown.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        // A connection past the cap waits, unaccepted, for one to close.
        let permit = loop {
            tokio::select! {
                permit = permits.clone().acquire_owned() => break Some(permit),
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
                _ = &mut shutdown_rx => break None,
            }
        };
        let Some(Ok(permit)) = permit else { break };
        let accept_res = loop {
            tokio::select! {
                res = listener.accept() => break Some(res),
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
                _ = &mut shutdown_rx => break None,
            }
        };
        let Some(accept_res) = accept_res else { break };
        if shutdown.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let (mut stream, _) = match accept_res {
            Ok(conn) => conn,
            Err(_) => continue,
        };
        let _ = stream.set_nodelay(true);
        let req_tx = request_tx.clone();

        connections.spawn(async move {
            let _permit = permit;
            use http_body_util::BodyExt as _;
            let abandoned = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let service_abandoned = abandoned.clone();
            let service = hyper::service::service_fn(
                move |req: http::Request<hyper::body::Incoming>| {
                    let req_tx = req_tx.clone();
                    service_abandoned.store(false, std::sync::atomic::Ordering::Relaxed);
                    let (mut parts, body) = req.into_parts();
                    let authority_res = populate_http1_uri(&mut parts);
                    let shared_body = SharedIncomingBody::new(body, service_abandoned.clone());
                    let req_opt = authority_res
                        .ok()
                        .map(|authority| (http::Request::from_parts(parts, shared_body.clone()), authority));
                    async move {
                        let Some((req, authority)) = req_opt else {
                            shared_body.release();
                            let bad_req = http::Response::builder()
                                .status(http::StatusCode::BAD_REQUEST)
                                .header(http::header::CONNECTION, "close")
                                .header(http::header::CONTENT_TYPE, "text/plain; charset=utf-8")
                                .body(ReleaseIncomingOnFinish {
                                    inner: http_body_util::Full::new(bytes::Bytes::from_static(
                                        b"Bad Request\n",
                                    ))
                                    .map_err(
                                        |e: std::convert::Infallible| -> wasmtime_wasi_http::Error {
                                            match e {}
                                        },
                                    )
                                    .boxed_unsync(),
                                    req_body: SharedIncomingBody::default(),
                                })
                                .unwrap();
                            return Ok::<_, std::convert::Infallible>(bad_req);
                        };
                        let (res_tx, res_rx) = tokio::sync::oneshot::channel();

                        if req_tx
                            .send(IncomingRequest {
                                req,
                                authority,
                                res_tx,
                            })
                            .await
                            .is_err()
                        {
                            shared_body.release();
                            let err_resp = http::Response::builder()
                                .status(http::StatusCode::INTERNAL_SERVER_ERROR)
                                .header(http::header::CONNECTION, "close")
                                .body(ReleaseIncomingOnFinish {
                                    inner: http_body_util::Full::new(bytes::Bytes::from_static(
                                        b"server closed",
                                    ))
                                    .map_err(
                                        |e: std::convert::Infallible| -> wasmtime_wasi_http::Error {
                                            match e {}
                                        },
                                    )
                                    .boxed_unsync(),
                                    req_body: SharedIncomingBody::default(),
                                })
                                .unwrap();
                            return Ok::<_, std::convert::Infallible>(err_resp);
                        }

                        match res_rx.await {
                            Ok(resp) => {
                                if !resp.status().is_informational() {
                                    shared_body.release_if_unpolled();
                                }
                                Ok(resp.map(|inner| ReleaseIncomingOnFinish {
                                    inner,
                                    req_body: shared_body,
                                }))
                            }
                            Err(_) => {
                                shared_body.release();
                                let err_resp = http::Response::builder()
                                    .status(http::StatusCode::INTERNAL_SERVER_ERROR)
                                    .header(http::header::CONNECTION, "close")
                                    .body(ReleaseIncomingOnFinish {
                                        inner: http_body_util::Full::new(
                                            bytes::Bytes::from_static(b"response cancelled"),
                                        )
                                        .map_err(
                                            |e: std::convert::Infallible| -> wasmtime_wasi_http::Error {
                                                match e {}
                                            },
                                        )
                                        .boxed_unsync(),
                                        req_body: SharedIncomingBody::default(),
                                    })
                                    .unwrap();
                                Ok(err_resp)
                            }
                        }
                    }
                },
            );

            let _ = hyper::server::conn::http1::Builder::new()
                .timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(limits.header_read_timeout)
                .serve_connection(wasmtime_wasi_http::io::TokioIo::new(&mut stream), service)
                .await;

            // RFC 9112 §9.6: when the server answered early and dropped an
            // unread request body, closing the socket immediately while client
            // body bytes are still arriving makes the kernel send a TCP RST
            // that can wipe out the response in flight. Half-close the write
            // side first so the client sees the response and EOF, then drain
            // remaining in-flight bytes briefly until the client closes.
            if abandoned.load(std::sync::atomic::Ordering::Relaxed) {
                let _ = tokio::io::AsyncWriteExt::shutdown(&mut stream).await;
                let _ = tokio::time::timeout(Duration::from_millis(250), async {
                    use tokio::io::AsyncReadExt as _;
                    let mut buf = [0u8; 8192];
                    let mut remaining = 512 * 1024usize;
                    while remaining > 0 {
                        let chunk = buf.len().min(remaining);
                        match stream.read(&mut buf[..chunk]).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => remaining -= n,
                        }
                    }
                })
                .await;
            }
        });
    }
    drop(listener);
    connections.abort_all();
    while connections.join_next().await.is_some() {}
}

impl http_server::HostServer for ComponentState {
    fn create(
        &mut self,
        port: u16,
    ) -> Result<std::result::Result<Resource<ServerState>, String>> {
        let host = std::env::var("HOST")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "127.0.0.1".to_string());
        let std_listener = match std::net::TcpListener::bind((host.as_str(), port)) {
            Ok(l) => l,
            Err(e) => return Ok(Err(format!("failed to bind {host}:{port}: {e}"))),
        };
        let bound_port = match std_listener.local_addr() {
            Ok(addr) => addr.port(),
            Err(e) => return Ok(Err(format!("failed to get local address: {e}"))),
        };
        if let Err(e) = std_listener.set_nonblocking(true) {
            return Ok(Err(format!("failed to set nonblocking: {e}")));
        }

        let rt = crate::http_client::background();
        let listener = {
            let _guard = rt.enter();
            match tokio::net::TcpListener::from_std(std_listener) {
                Ok(l) => l,
                Err(e) => return Ok(Err(format!("failed to wrap TcpListener in tokio: {e}"))),
            }
        };

        let limits = ServerLimits::from_env();
        let (request_tx, request_rx) = tokio::sync::mpsc::channel(limits.max_connections.max(1));
        let shutdown_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let s_shutdown = shutdown_flag.clone();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let (closed_tx, closed_rx) = std::sync::mpsc::sync_channel::<()>(1);

        rt.spawn(async move {
            accept_connections(
                listener,
                limits,
                request_tx,
                shutdown_rx,
                s_shutdown,
            )
            .await;
            let _ = closed_tx.send(());
        });

        let res = self.table.push(ServerState {
            port: bound_port,
            request_rx: Arc::new(Mutex::new(request_rx)),
            shutdown_flag,
            shutdown_tx: Some(shutdown_tx),
            closed_rx: Some(closed_rx),
        })?;
        Ok(Ok(res))
    }

    fn port(&mut self, self_: Resource<ServerState>) -> Result<u16> {
        let server = self.table.get(&self_)?;
        Ok(server.port)
    }

    fn close(&mut self, self_: Resource<ServerState>) -> Result<()> {
        let server = self.table.get_mut(&self_)?;
        server.shutdown();
        Ok(())
    }

    fn drop(&mut self, rep: Resource<ServerState>) -> Result<()> {
        let mut server = self.table.delete(rep)?;
        server.shutdown();
        Ok(())
    }
}

#[cfg(test)]
mod server_tests {
    use super::*;
    use http_body_util::BodyExt as _;
    use std::sync::atomic::AtomicBool;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};

    /// A server on a free port with `limits`, answering every request 200.
    async fn serve(limits: ServerLimits) -> std::net::SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (request_tx, mut request_rx) =
            tokio::sync::mpsc::channel::<IncomingRequest>(limits.max_connections.max(1));
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        // Kept alive as long as the server runs.
        std::mem::forget(shutdown_tx);
        tokio::spawn(accept_connections(
            listener,
            limits,
            request_tx,
            shutdown_rx,
            Arc::new(AtomicBool::new(false)),
        ));
        tokio::spawn(async move {
            while let Some(incoming) = request_rx.recv().await {
                let body = http_body_util::Empty::<bytes::Bytes>::new()
                    .map_err(|e: std::convert::Infallible| -> wasmtime_wasi_http::Error {
                        match e {}
                    })
                    .boxed_unsync();
                let _ = incoming.res_tx.send(http::Response::new(body));
            }
        });
        addr
    }

    /// Everything `stream` sends until it closes, or None if it stays open past `wait`.
    async fn until_closed(stream: &mut TcpStream, wait: Duration) -> Option<Vec<u8>> {
        let mut received = Vec::new();
        tokio::time::timeout(wait, async {
            let mut buf = [0u8; 1024];
            loop {
                match stream.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => received.extend_from_slice(&buf[..n]),
                }
            }
        })
        .await
        .ok()?;
        Some(received)
    }

    #[tokio::test]
    async fn a_connection_that_sends_nothing_is_closed() {
        let addr = serve(ServerLimits {
            header_read_timeout: Duration::from_millis(300),
            max_connections: 4,
        })
        .await;
        let mut silent = TcpStream::connect(addr).await.unwrap();
        assert!(
            until_closed(&mut silent, Duration::from_secs(5))
                .await
                .is_some(),
            "the server kept a connection that sent nothing open"
        );
        // One that sends its request in time is answered.
        let mut prompt = TcpStream::connect(addr).await.unwrap();
        prompt
            .write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        let answer = until_closed(&mut prompt, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(
            answer.starts_with(b"HTTP/1.1 200"),
            "{}",
            String::from_utf8_lossy(&answer)
        );
    }

    #[tokio::test]
    async fn a_connection_past_the_cap_waits_for_one_to_close() {
        let addr = serve(ServerLimits {
            header_read_timeout: Duration::from_secs(30),
            max_connections: 1,
        })
        .await;
        let holder = TcpStream::connect(addr).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let mut waiting = TcpStream::connect(addr).await.unwrap();
        waiting
            .write_all(b"GET / HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n")
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        assert!(
            tokio::time::timeout(Duration::from_millis(300), waiting.read(&mut buf))
                .await
                .is_err(),
            "a connection past the cap was served"
        );
        drop(holder);
        let answer = until_closed(&mut waiting, Duration::from_secs(5))
            .await
            .unwrap();
        assert!(
            answer.starts_with(b"HTTP/1.1 200"),
            "{}",
            String::from_utf8_lossy(&answer)
        );
    }

    #[test]
    fn the_limits_come_from_the_environment() {
        let defaults = ServerLimits::from_vars(None, None);
        assert_eq!(defaults.header_read_timeout, Duration::from_secs(30));
        assert_eq!(defaults.max_connections, 1024);
        let set = ServerLimits::from_vars(Some("5".into()), Some(" 64 ".into()));
        assert_eq!(set.header_read_timeout, Duration::from_secs(5));
        assert_eq!(set.max_connections, 64);
        let bad = ServerLimits::from_vars(Some("0".into()), Some("many".into()));
        assert_eq!(bad.header_read_timeout, Duration::from_secs(30));
        assert_eq!(bad.max_connections, 1024);
    }

    #[test]
    fn populate_http1_uri_reads_host_and_handles_ipv6_and_asterisk() {
        let (mut parts, ()) = http::Request::builder()
            .uri("/items?page=2")
            .header(http::header::HOST, "example.test:9090")
            .body(())
            .unwrap()
            .into_parts();
        let auth = populate_http1_uri(&mut parts).unwrap();
        assert_eq!(auth.unwrap().as_str(), "example.test:9090");
        assert_eq!(parts.uri.to_string(), "http://example.test:9090/items?page=2");

        let (mut ipv6_parts, ()) = http::Request::builder()
            .uri("/v6")
            .header(http::header::HOST, "[::1]:8080")
            .body(())
            .unwrap()
            .into_parts();
        let ipv6_auth = populate_http1_uri(&mut ipv6_parts).unwrap();
        assert_eq!(ipv6_auth.unwrap().as_str(), "[::1]:8080");
        assert_eq!(ipv6_parts.uri.to_string(), "http://[::1]:8080/v6");

        let (mut star_parts, ()) = http::Request::builder()
            .method(http::Method::OPTIONS)
            .uri("*")
            .header(http::header::HOST, "example.test:9090")
            .body(())
            .unwrap()
            .into_parts();
        let star_auth = populate_http1_uri(&mut star_parts).unwrap();
        assert_eq!(star_auth.unwrap().as_str(), "example.test:9090");
        assert_eq!(star_parts.uri.to_string(), "*");

        let (mut bad_port_parts, ()) = http::Request::builder()
            .uri("/bad")
            .header(http::header::HOST, "example.test:abc")
            .body(())
            .unwrap()
            .into_parts();
        assert!(populate_http1_uri(&mut bad_port_parts).is_err());

        let (mut missing_host_parts, ()) = http::Request::builder()
            .uri("/no-host")
            .body(())
            .unwrap()
            .into_parts();
        assert!(populate_http1_uri(&mut missing_host_parts).is_err());

        let (mut dup_host_parts, ()) = http::Request::builder()
            .uri("/dup")
            .header(http::header::HOST, "one.test")
            .header(http::header::HOST, "two.test")
            .body(())
            .unwrap()
            .into_parts();
        assert!(populate_http1_uri(&mut dup_host_parts).is_err());
    }

    #[test]
    fn build_text_response_validates_headers_and_bodyless_statuses() {
        let mut hooks = crate::http_client::HttpHooks::default();

        let ok = build_text_response(
            &mut hooks,
            200,
            "text/plain; charset=utf-8".into(),
            vec![("x-ok".into(), "yes".into())],
            "hello".into(),
        )
        .unwrap();
        assert_eq!(ok.headers().get(http::header::CONTENT_LENGTH).unwrap(), "5");

        let r204 = build_text_response(&mut hooks, 204, String::new(), vec![], String::new()).unwrap();
        assert!(r204.headers().get(http::header::CONTENT_LENGTH).is_none());

        let r304 = build_text_response(&mut hooks, 304, String::new(), vec![], String::new()).unwrap();
        assert!(r304.headers().get(http::header::CONTENT_LENGTH).is_none());

        // Forbidden headers, CRLF values, duplicate or mismatched Content-Length,
        // and Content-Length on 204 all fail validation.
        assert!(build_text_response(
            &mut hooks,
            200,
            "text/plain".into(),
            vec![("transfer-encoding".into(), "chunked".into())],
            "bad".into(),
        )
        .is_none());
        assert!(build_text_response(
            &mut hooks,
            200,
            "text/plain".into(),
            vec![("x-bad".into(), "a\r\nb".into())],
            "bad".into(),
        )
        .is_none());
        assert!(build_text_response(
            &mut hooks,
            200,
            "text/plain".into(),
            vec![("content-length".into(), "99".into())],
            "bad".into(),
        )
        .is_none());
        assert!(build_text_response(
            &mut hooks,
            204,
            String::new(),
            vec![("content-length".into(), "0".into())],
            String::new(),
        )
        .is_none());
        // Status codes outside Wasmtime's 100..=599 range and header maps
        // exceeding Wasmtime's 128 KiB FieldMap limit fail validation too.
        assert!(build_text_response(
            &mut hooks,
            700,
            "text/plain".into(),
            vec![],
            "bad".into(),
        )
        .is_none());
        let oversized_val = "x".repeat(30 * 1024);
        assert!(build_text_response(
            &mut hooks,
            200,
            "text/plain".into(),
            (0..5)
                .map(|i| (format!("x-huge-{i}"), oversized_val.clone()))
                .collect(),
            "bad".into(),
        )
        .is_none());
    }

    #[tokio::test]
    async fn http11_requests_with_missing_duplicate_or_invalid_host_answer_400() {
        let addr = serve(ServerLimits::default()).await;
        for raw_req in [
            &b"GET / HTTP/1.1\r\nconnection: close\r\n\r\n"[..],
            &b"GET / HTTP/1.1\r\nhost: one.test\r\nhost: two.test\r\nconnection: close\r\n\r\n"[..],
            &b"GET / HTTP/1.1\r\nhost: example.test:abc\r\nconnection: close\r\n\r\n"[..],
        ] {
            let mut conn = TcpStream::connect(addr).await.unwrap();
            conn.write_all(raw_req).await.unwrap();
            let answer = until_closed(&mut conn, Duration::from_secs(5))
                .await
                .unwrap();
            assert!(
                answer.starts_with(b"HTTP/1.1 400"),
                "expected 400 Bad Request, got: {}",
                String::from_utf8_lossy(&answer)
            );
        }
    }

    #[tokio::test]
    async fn pipelined_requests_complete_across_a_bounded_channel() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (request_tx, mut request_rx) = tokio::sync::mpsc::channel::<IncomingRequest>(1);
        let (_shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        tokio::spawn(accept_connections(
            listener,
            ServerLimits {
                header_read_timeout: Duration::from_secs(5),
                max_connections: 1,
            },
            request_tx,
            shutdown_rx,
            Arc::new(AtomicBool::new(false)),
        ));

        let mut client = TcpStream::connect(addr).await.unwrap();
        client
            .write_all(
                b"GET /1 HTTP/1.1\r\nhost: localhost\r\n\r\n\
                  GET /2 HTTP/1.1\r\nhost: localhost\r\n\r\n\
                  GET /3 HTTP/1.1\r\nhost: localhost\r\nconnection: close\r\n\r\n",
            )
            .await
            .unwrap();

        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(50)).await;
            while let Some(incoming) = request_rx.recv().await {
                let path = incoming.req.uri().path().to_string();
                let body = http_body_util::Full::new(bytes::Bytes::from(path))
                    .map_err(|e: std::convert::Infallible| -> wasmtime_wasi_http::Error {
                        match e {}
                    })
                    .boxed_unsync();
                let resp = http::Response::builder()
                    .status(http::StatusCode::OK)
                    .header(http::header::CONTENT_LENGTH, "2")
                    .body(body)
                    .unwrap();
                let _ = incoming.res_tx.send(resp);
            }
        });

        let raw = until_closed(&mut client, Duration::from_secs(5))
            .await
            .unwrap();
        let text = String::from_utf8_lossy(&raw);
        assert_eq!(text.matches("HTTP/1.1 200 OK").count(), 3, "{text}");
        assert!(text.contains("\r\n\r\n/1") && text.contains("\r\n\r\n/2") && text.contains("\r\n\r\n/3"), "{text}");
    }

    #[test]
    fn shutdown_releases_the_port_and_aborts_open_connections() {
        let engine = crate::engine::shared_component_engine(false).unwrap();
        let wasi = WasiCtxBuilder::new().build();
        let mut state = ComponentState::new(&engine, wasi, None);
        let server_res = http_server::HostServer::create(&mut state, 0)
            .unwrap()
            .unwrap();
        let rep = server_res.rep();
        let port = http_server::HostServer::port(&mut state, Resource::new_borrow(rep)).unwrap();

        let mut client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();

        http_server::HostServer::close(&mut state, Resource::new_borrow(rep)).unwrap();

        // The port is synchronously unbound before `close` returns.
        let rebound = std::net::TcpListener::bind(("127.0.0.1", port));
        assert!(rebound.is_ok(), "port {port} remained bound after close: {rebound:?}");
        drop(rebound);

        // The idle connection spawned for that server is aborted on close.
        use std::io::Read as _;
        let mut buf = [0u8; 16];
        assert!(matches!(client.read(&mut buf), Ok(0) | Err(_)));
    }

    #[cfg(unix)]
    #[test]
    fn file_permissions_toggle_executable_bit() {
        let dir = std::env::temp_dir().join(format!(
            "zena-perms-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("tool.sh");
        std::fs::write(&file, b"#!/bin/sh\necho ok\n").unwrap();

        assert!(!file_is_executable(&file).unwrap());
        set_file_executable(&file, true).unwrap();
        assert!(file_is_executable(&file).unwrap());
        set_file_executable(&file, false).unwrap();
        assert!(!file_is_executable(&file).unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
