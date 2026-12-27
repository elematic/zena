//! `zena:host/channels` and `zena:host/workers`: channels of messages,
//! and workers, which are other instances of the calling program on
//! threads of their own. The WIT is in
//! `packages/stdlib/zena/host-wit/host.wit`, the guest side is
//! `packages/stdlib/zena/worker/component.zena`, and the design is
//! `docs/design/concurrency.md`.
//!
//! A channel is a bounded queue that both ends can clone. Its ends are
//! plain Rust values in a store's resource table, so moving one to
//! another instance is taking it out of one table and putting it in
//! another. A message is bytes and the ends that move with them: `send`
//! takes those ends out of the sender's table, and `receive` puts them
//! in the receiver's.
//!
//! A worker has a store of its own on a thread of its own, with a
//! current-thread tokio runtime ([`crate::component::run_main`]), as a
//! `zena:wasm` run and an extension have. What makes it a worker is
//! that its component is the caller's: the store data of the caller
//! keeps the component it was instantiated from and a [`WorkerSeed`],
//! which builds the store data of another instance like it.
//!
//! A worker ends when its entry returns. `stop` on a worker's handle,
//! or dropping the handle, as happens when the parent's store goes
//! away, makes the worker's call of `stopped` return. The program's
//! library in the worker then cancels the entry, which unwinds at its
//! next `await` or `checkCancellation()`. A worker that does neither
//! runs on, unless it was started with `kill-after`.
//!
//! The host ends a worker started with `kill-after` by force when it is
//! still running that long after it was asked to stop. Such a worker
//! runs on [`crate::engine::interruptible_component_engine`], whose
//! code checks the engine's epoch, so the program is compiled a second
//! time for it ([`Killable`]). While the worker runs Wasm code, the
//! store's epoch callback ends it; while it waits for the host, its
//! call is dropped ([`crate::component::run_main_until`]).
//!
//! A worker's parent learns how it ended from `wait`. A worker that
//! failed, and whose parent dropped its handle without that answer, has
//! its failure written to the program's standard error ([`Seen`]).

use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use wasmtime::component::{Accessor, Component, HasSelf, Resource};
use wasmtime::error::Context as _;
use wasmtime::{Engine, Result, Store, Trap, UpdateDeadline};

use crate::component::ComponentState;
use crate::component::bindings::zena::host::{channels, workers};
use crate::engine::NO_DEADLINE;

/// One message in a channel: its bytes, and the channel ends that move
/// with them. While the message waits, its ends are in no store's
/// table, so dropping the message closes them.
struct Message {
    bytes: Vec<u8>,
    ends: Vec<End>,
}

/// A channel end inside a [`Message`].
enum End {
    Sender(SenderState),
    Receiver(ReceiverState),
}

/// The sending end of a channel, in a store's resource table.
pub struct SenderState {
    tx: async_channel::Sender<Message>,
}

/// The receiving end of a channel, in a store's resource table. Every
/// handle to the end shares one [`ReceivingEnd`].
pub struct ReceiverState {
    end: Arc<ReceivingEnd>,
}

/// The receiving end of a channel, which lasts until its last handle is
/// dropped. The messages still waiting then are dropped with it. Left
/// in the queue they would keep their ends open for as long as a sender
/// of the channel exists, and a waiting message that holds a sender of
/// its own channel would keep the channel for good.
///
/// The other loop is not broken: a channel whose only receiver waits in
/// the channel itself is never freed.
struct ReceivingEnd {
    rx: async_channel::Receiver<Message>,
}

impl Drop for ReceivingEnd {
    fn drop(&mut self) {
        self.rx.close();
        while self.rx.try_recv().is_ok() {}
    }
}

/// A worker, to the instance that started it: how it ended, once it
/// has.
pub struct WorkerState {
    done: tokio::sync::watch::Receiver<Option<workers::Finished>>,
    seen: Arc<Mutex<Seen>>,
    report: Report,
    /// Set to true to ask the worker to stop. The worker's store holds
    /// the receiving side, which its `stopped` waits on.
    stop: tokio::sync::watch::Sender<bool>,
}

/// Writes a line to the standard error of a program.
type Report = Arc<dyn Fn(&str) + Send + Sync>;

/// A `Report` for a program whose standard error is the process's.
fn report_to_process() -> Report {
    Arc::new(|line| eprintln!("{line}"))
}

/// What decides whether a worker's failure is written to standard
/// error. The program sees a failure when `wait` gives it. A failure
/// the program has not seen when the handle is gone is written by
/// whichever of the handle's drop and the worker's end comes second.
/// Both hold the lock while they look, and the worker's thread
/// publishes its answer under it.
#[derive(Default)]
struct Seen {
    /// The program was given the answer.
    answered: bool,
    /// The handle was dropped.
    dropped: bool,
}

impl Drop for WorkerState {
    fn drop(&mut self) {
        // A worker nobody holds is asked to stop.
        self.stop.send_replace(true);
        let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        seen.dropped = true;
        if !seen.answered {
            if let Some(finished) = self.done.borrow().as_ref() {
                report_unseen(finished, &self.report);
            }
        }
    }
}

/// A worker's failure as a line of text, or none for a worker that
/// ended well.
fn failure_text(finished: &workers::Finished) -> Option<String> {
    let how = match finished.outcome {
        workers::WorkerOutcome::Threw => "threw",
        workers::WorkerOutcome::Trapped => "trapped",
        workers::WorkerOutcome::Failed => "did not start",
        // The program asked for a worker that is killed, by starting
        // it with `kill-after`, as it asked for one that stopped.
        workers::WorkerOutcome::Returned
        | workers::WorkerOutcome::Exited
        | workers::WorkerOutcome::Stopped
        | workers::WorkerOutcome::Killed => return None,
    };
    Some(format!("a worker {how}: {}", finished.message))
}

/// Writes a failure that the program did not see to the program's
/// standard error.
fn report_unseen(finished: &workers::Finished, report: &Report) {
    if let Some(text) = failure_text(finished) {
        report(&text);
    }
}

/// Builds the store data of another instance of a program: the same
/// arguments, environment, directories, standard streams and grant as
/// the instance it was made for. An embedder gives one to
/// [`ComponentState::with_worker_seed`]; without one, the program's
/// workers fail to start.
#[derive(Clone)]
pub struct WorkerSeed {
    make_state: Arc<dyn Fn(&Engine) -> Result<ComponentState> + Send + Sync>,
    /// Whether the instance's file system is a mounted VFS, which
    /// changes what the linker binds `wasi:filesystem` to.
    pub(crate) use_vfs: bool,
    /// Writes a line to the program's standard error: the failure of a
    /// worker that the program did not wait for.
    report: Report,
    /// The program, for workers that the host can end by force. Without
    /// it the host can end none, unless the program itself already runs
    /// on the engine whose code can be interrupted.
    killable: Option<Arc<Killable>>,
}

/// Where a program's bytes are.
pub enum ProgramSource {
    /// A file, whose compiled code is cached beside it.
    Path(PathBuf),
    Bytes(Arc<[u8]>),
}

/// A program as [`crate::engine::interruptible_component_engine`]
/// compiles it, which is what a worker started with `kill-after` runs.
/// It is compiled when the first such worker starts, on that worker's
/// thread, and every later one shares the result.
struct Killable {
    source: ProgramSource,
    debug: bool,
    compiled: OnceLock<std::result::Result<(Engine, Component), String>>,
}

impl Killable {
    fn compiled(&self) -> std::result::Result<(Engine, Component), String> {
        self.compiled
            .get_or_init(|| {
                let engine = crate::engine::interruptible_component_engine(self.debug)
                    .map_err(|e| format!("{e:#}"))?;
                let component = match &self.source {
                    ProgramSource::Path(path) => {
                        crate::cache::load_component_variant(&engine, path, self.debug, true)
                            .map_err(|e| format!("{e:#}"))
                    }
                    ProgramSource::Bytes(bytes) => {
                        Component::new(&engine, bytes).map_err(|e| format!("{e:#}"))
                    }
                }?;
                Ok((engine, component))
            })
            .clone()
    }
}

impl WorkerSeed {
    pub fn new(
        make_state: impl Fn(&Engine) -> Result<ComponentState> + Send + Sync + 'static,
    ) -> WorkerSeed {
        WorkerSeed {
            make_state: Arc::new(make_state),
            use_vfs: false,
            report: report_to_process(),
            killable: None,
        }
    }

    /// Says where the program is, so that the host can compile it again
    /// for workers started with `kill-after`. `debug` is the setting the
    /// program runs with.
    pub fn with_program(mut self, source: ProgramSource, debug: bool) -> WorkerSeed {
        self.killable = Some(Arc::new(Killable {
            source,
            debug,
            compiled: OnceLock::new(),
        }));
        self
    }

    /// For a program whose standard error is not the process's: what
    /// writes a line to it.
    pub fn with_report(mut self, report: impl Fn(&str) + Send + Sync + 'static) -> WorkerSeed {
        self.report = Arc::new(report);
        self
    }

    pub(crate) fn with_vfs(mut self, use_vfs: bool) -> WorkerSeed {
        self.use_vfs = use_vfs;
        self
    }
}

fn finished(outcome: workers::WorkerOutcome, exit_code: i32, message: String) -> workers::Finished {
    workers::Finished {
        outcome,
        exit_code,
        message,
        error: Vec::new(),
    }
}

fn failed(message: impl Into<String>) -> workers::Finished {
    finished(workers::WorkerOutcome::Failed, 0, message.into())
}

/// The export a program that can start workers has, which the host
/// calls in each worker. The program's side of it is
/// `packages/stdlib/zena/worker/component.zena`.
const WORKER_EXPORT: &str = "zena-worker";

/// Whether `component` is a program that can start workers.
pub(crate) fn can_start_workers(component: &Component) -> bool {
    component.get_export_index(None, WORKER_EXPORT).is_some()
}

/// Completes when a worker started with `kill-after` is due to be
/// ended: `kill_after` after it was asked to stop. `asked_at` is when
/// the request was first seen, which this and the store's epoch
/// callback share, so that both count from the same moment.
async fn kill_is_due(
    mut stop: tokio::sync::watch::Receiver<bool>,
    asked_at: Arc<OnceLock<Instant>>,
    kill_after: Duration,
) {
    // An error means that the sender is gone, which is the worker's
    // handle, and dropping the handle asks too.
    let _ = stop.wait_for(|asked| *asked).await;
    let due = *asked_at.get_or_init(Instant::now) + kill_after;
    tokio::time::sleep_until(tokio::time::Instant::from_std(due)).await;
}

/// Instantiates `component` again in a store of its own and calls its
/// worker export, on the calling thread, and reports how that ended.
/// `entry` is the program's own number for what the worker runs, and
/// `message` is bytes the program sends along with it. With
/// `kill_after`, `engine` is one whose code can be interrupted, and the
/// worker is ended by force that long after `stop` becomes true.
fn run_worker(
    engine: &Engine,
    component: &Component,
    seed: &WorkerSeed,
    entry: u32,
    message: Vec<u8>,
    input: ReceiverState,
    output: SenderState,
    stop: tokio::sync::watch::Receiver<bool>,
    kill_after: Option<Duration>,
) -> workers::Finished {
    if !can_start_workers(component) {
        return failed(format!("the program has no export `{WORKER_EXPORT}`"));
    }
    let mut state = match (seed.make_state)(engine) {
        Ok(state) => state,
        Err(e) => return failed(format!("{e:#}")),
    };
    state.worker_connection = Some((entry, message, input, output));
    state.worker_seed = Some(seed.clone());
    state.is_worker = true;
    state.worker_stop = Some(stop.clone());
    let mut store = Store::new(engine, state);
    let asked_at = Arc::new(OnceLock::new());
    match kill_after {
        Some(kill_after) => {
            // Called at each tick of the engine's epoch while the worker
            // runs Wasm code.
            let stop = stop.clone();
            let asked_at = Arc::clone(&asked_at);
            store.set_epoch_deadline(1);
            store.epoch_deadline_callback(move |_| {
                if *stop.borrow() && asked_at.get_or_init(Instant::now).elapsed() >= kill_after {
                    Ok(UpdateDeadline::Interrupt)
                } else {
                    Ok(UpdateDeadline::Continue(1))
                }
            });
        }
        None if crate::engine::is_interruptible(engine) => {
            // A store on the interruptible engine traps at its first
            // call unless it has a deadline. The caller's time limit, if
            // it has one, does not reach its workers.
            store.set_epoch_deadline(NO_DEADLINE);
            store.epoch_deadline_trap();
        }
        None => {}
    }
    let linker = match crate::component::linker_for_worker(engine, component, seed.use_vfs) {
        Ok(linker) => linker,
        Err(e) => return failed(format!("{e:#}")),
    };
    let called = match kill_after {
        Some(kill_after) => crate::component::run_main_until(
            &mut store,
            &linker,
            component,
            WORKER_EXPORT,
            kill_is_due(stop, asked_at, kill_after),
        ),
        None => crate::component::run_main(&mut store, &linker, component, WORKER_EXPORT).map(Some),
    };
    let finished = match called {
        // The call was dropped where it waited.
        Ok(None) => finished(workers::WorkerOutcome::Killed, 0, String::new()),
        Ok(Some(_)) => match store.data_mut().worker_failure.take() {
            Some((error, message)) => workers::Finished {
                outcome: workers::WorkerOutcome::Threw,
                exit_code: 0,
                message,
                error,
            },
            None if store.data().worker_cancelled => {
                finished(workers::WorkerOutcome::Stopped, 0, String::new())
            }
            None => finished(workers::WorkerOutcome::Returned, 0, String::new()),
        },
        Err(e) => {
            if let Some(code) = crate::exit_code(&e) {
                finished(workers::WorkerOutcome::Exited, code, String::new())
            } else if kill_after.is_some() && e.downcast_ref::<Trap>() == Some(&Trap::Interrupt) {
                // The epoch callback ended it.
                finished(workers::WorkerOutcome::Killed, 0, String::new())
            } else {
                let mut message = format!("{e:?}");
                if let Some(bt) = e.downcast_ref::<wasmtime::WasmBacktrace>() {
                    message.push_str(&format!("\nWasm Backtrace:\n{bt}"));
                }
                finished(workers::WorkerOutcome::Trapped, 0, message)
            }
        }
    };
    // Before the answer is sent: dropping the store drops the worker's
    // ends of its channels, so whoever waits for the worker and then
    // reads its output finds the channel closed.
    drop(store);
    finished
}

impl channels::Host for ComponentState {
    fn channel(
        &mut self,
        capacity: u32,
    ) -> Result<(Resource<SenderState>, Resource<ReceiverState>)> {
        let (tx, rx) = async_channel::bounded(capacity.max(1) as usize);
        let sender = self.table.push(SenderState { tx }).context("sender")?;
        let end = Arc::new(ReceivingEnd { rx });
        let receiver = self.table.push(ReceiverState { end }).context("receiver")?;
        Ok((sender, receiver))
    }
}

impl channels::HostSender for ComponentState {
    fn clone(&mut self, this: Resource<SenderState>) -> Result<Resource<SenderState>> {
        let tx = self.table.get(&this).context("sender")?.tx.clone();
        self.table.push(SenderState { tx }).context("sender")
    }

    fn drop(&mut self, rep: Resource<SenderState>) -> Result<()> {
        self.table.delete(rep).context("sender")?;
        Ok(())
    }
}

impl channels::HostSenderWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn send(
        accessor: &Accessor<ComponentState, Self>,
        this: Resource<SenderState>,
        bytes: Vec<u8>,
        ends: Vec<channels::End>,
    ) -> Result<bool> {
        // The ends leave this store's table before the wait, so they
        // are the message's whether or not it arrives.
        let (tx, ends) = accessor.with(|mut access| -> Result<_> {
            let table = &mut access.get().table;
            let tx = table.get(&this).context("sender")?.tx.clone();
            let mut moved = Vec::with_capacity(ends.len());
            for end in ends {
                moved.push(match end {
                    channels::End::Sender(sender) => {
                        End::Sender(table.delete(sender).context("sender in a message")?)
                    }
                    channels::End::Receiver(receiver) => {
                        End::Receiver(table.delete(receiver).context("receiver in a message")?)
                    }
                });
            }
            Ok((tx, moved))
        })?;
        Ok(tx.send(Message { bytes, ends }).await.is_ok())
    }
}

impl channels::HostReceiver for ComponentState {
    fn clone(&mut self, this: Resource<ReceiverState>) -> Result<Resource<ReceiverState>> {
        let end = self.table.get(&this).context("receiver")?.end.clone();
        self.table.push(ReceiverState { end }).context("receiver")
    }

    fn drop(&mut self, rep: Resource<ReceiverState>) -> Result<()> {
        self.table.delete(rep).context("receiver")?;
        Ok(())
    }
}

impl channels::HostReceiverWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn receive(
        accessor: &Accessor<ComponentState, Self>,
        this: Resource<ReceiverState>,
    ) -> Result<Option<channels::Message>> {
        let end = accessor.with(|mut access| -> Result<_> {
            Ok(access
                .get()
                .table
                .get(&this)
                .context("receiver")?
                .end
                .clone())
        })?;
        let Ok(message) = end.rx.recv().await else {
            return Ok(None);
        };
        accessor.with(|mut access| -> Result<_> {
            let table = &mut access.get().table;
            let mut ends = Vec::with_capacity(message.ends.len());
            for end in message.ends {
                ends.push(match end {
                    End::Sender(sender) => {
                        channels::End::Sender(table.push(sender).context("sender")?)
                    }
                    End::Receiver(receiver) => {
                        channels::End::Receiver(table.push(receiver).context("receiver")?)
                    }
                });
            }
            Ok(Some(channels::Message {
                bytes: message.bytes,
                ends,
            }))
        })
    }
}

impl workers::Host for ComponentState {
    fn connection(
        &mut self,
    ) -> Result<Option<(u32, Vec<u8>, Resource<ReceiverState>, Resource<SenderState>)>> {
        let Some((entry, message, input, output)) = self.worker_connection.take() else {
            return Ok(None);
        };
        let input = self.table.push(input).context("receiver")?;
        let output = self.table.push(output).context("sender")?;
        Ok(Some((entry, message, input, output)))
    }

    fn fail(&mut self, error: Vec<u8>, message: String) -> Result<()> {
        if self.is_worker {
            self.worker_failure = Some((error, message));
        }
        Ok(())
    }

    fn cancelled(&mut self) -> Result<()> {
        if self.is_worker {
            self.worker_cancelled = true;
        }
        Ok(())
    }

    fn stop_requested(&mut self) -> Result<bool> {
        // Dropping the worker's handle sends `true` before the sender
        // goes, so the last value answers for a dropped handle too.
        Ok(self.worker_stop.as_ref().is_some_and(|stop| *stop.borrow()))
    }

    fn can_kill(&mut self) -> Result<bool> {
        Ok(match &self.worker_seed {
            Some(seed) => seed.killable.is_some() || crate::engine::is_interruptible(&self.engine),
            None => false,
        })
    }

    fn parallelism(&mut self) -> Result<u32> {
        Ok(std::thread::available_parallelism().map_or(1, |n| n.get() as u32))
    }
}

/// What a worker started with `kill-after` fails with when the host
/// cannot compile the program again.
const CANNOT_KILL: &str = "this host cannot end this program's workers by force";

impl workers::HostWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn stopped(accessor: &Accessor<ComponentState, Self>) -> Result<()> {
        let stop = accessor.with(|mut access| access.get().worker_stop.clone());
        match stop {
            Some(mut stop) => {
                // An error means that the sender is gone, which is the
                // worker's handle, and dropping the handle asks too.
                let _ = stop.wait_for(|asked| *asked).await;
            }
            None => std::future::pending::<()>().await,
        }
        Ok(())
    }
}

impl workers::HostWorker for ComponentState {
    fn start(
        &mut self,
        entry: u32,
        message: Vec<u8>,
        input: Resource<ReceiverState>,
        output: Resource<SenderState>,
        kill_after: Option<u64>,
    ) -> Result<Resource<WorkerState>> {
        let input = self.table.delete(input).context("receiver")?;
        let output = self.table.delete(output).context("sender")?;
        let kill_after = kill_after.map(Duration::from_nanos);
        let (tx, done) = tokio::sync::watch::channel(None);
        let (stop, stop_asked) = tokio::sync::watch::channel(false);
        let seen = Arc::new(Mutex::new(Seen::default()));
        let report = match &self.worker_seed {
            Some(seed) => seed.report.clone(),
            None => report_to_process(),
        };
        match (self.worker_seed.clone(), self.component.clone()) {
            (Some(seed), Some(component)) => {
                let engine = self.engine.clone();
                let seen = seen.clone();
                let report = report.clone();
                std::thread::Builder::new()
                    .name(format!("zena-worker {entry}"))
                    .stack_size(crate::engine::DEFAULT_ASYNC_STACK_SIZE)
                    .spawn(move || {
                        // A worker that can be killed needs code that
                        // can be interrupted: the caller's, when the
                        // caller runs such code itself, and otherwise
                        // the program compiled again, here, so that the
                        // caller does not wait for the compiler.
                        let code =
                            if kill_after.is_none() || crate::engine::is_interruptible(&engine) {
                                Ok((engine, component))
                            } else {
                                match &seed.killable {
                                    Some(killable) => killable.compiled(),
                                    None => Err(CANNOT_KILL.to_string()),
                                }
                            };
                        let finished = match code {
                            Ok((engine, component)) => run_worker(
                                &engine, &component, &seed, entry, message, input, output,
                                stop_asked, kill_after,
                            ),
                            Err(message) => failed(message),
                        };
                        let seen = seen.lock().unwrap_or_else(|e| e.into_inner());
                        if seen.dropped {
                            report_unseen(&finished, &report);
                        }
                        let _ = tx.send(Some(finished));
                    })
                    .context("failed to spawn a worker thread")?;
            }
            _ => {
                let _ = tx.send(Some(failed(
                    "this host does not start workers for this program",
                )));
            }
        }
        self.table
            .push(WorkerState {
                done,
                seen,
                report,
                stop,
            })
            .context("worker")
    }

    fn stop(&mut self, this: Resource<WorkerState>) -> Result<()> {
        let worker = self.table.get(&this).context("worker")?;
        worker.stop.send_replace(true);
        Ok(())
    }

    fn drop(&mut self, rep: Resource<WorkerState>) -> Result<()> {
        self.table.delete(rep).context("worker")?;
        Ok(())
    }
}

impl workers::HostWorkerWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn wait(
        accessor: &Accessor<ComponentState, Self>,
        this: Resource<WorkerState>,
    ) -> Result<workers::Finished> {
        let (mut done, seen) = accessor.with(|mut access| -> Result<_> {
            let worker = access.get().table.get(&this).context("worker")?;
            Ok((worker.done.clone(), worker.seen.clone()))
        })?;
        loop {
            if let Some(finished) = done.borrow_and_update().as_ref() {
                seen.lock().unwrap_or_else(|e| e.into_inner()).answered = true;
                return Ok(finished.clone());
            }
            if done.changed().await.is_err() {
                return Ok(failed("the worker's thread vanished"));
            }
        }
    }
}
