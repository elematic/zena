//! Native OS pseudoterminal (PTY) host capability (`zenafx:host/pty@0.1.0`).
//!
//! Spawns a real shell or program attached to a POSIX PTY (`openpty`, `setsid`,
//! `TIOCSCTTY`, `TIOCSWINSZ`) on Unix platforms (macOS and Linux). Granted only
//! when explicitly enabled (`--allow-pty`).

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use anyhow::Result;
use tokio::sync::{mpsc, watch};
use wasmtime::StoreContextMut;
use wasmtime::component::{
    ComponentType, Destination, Lift, Linker, Lower, Resource, ResourceType, StreamProducer,
    StreamReader, StreamResult, VecBuffer,
};

use super::link::UiHostState;

/// Marker type for `zenafx:host/pty@0.1.0`'s `session` resource.
///
/// The resource representation is a `u32` key into [`PtySessions`].
pub struct HostPtySession;

/// WIT `zenafx:host/pty@0.1.0.spawn-options`.
#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
pub struct PtySpawnOptions {
    pub program: Option<String>,
    pub args: Vec<String>,
    pub cwd: Option<String>,
    pub env: Vec<(String, String)>,
    pub columns: u16,
    pub rows: u16,
}

/// Live PTY session registry owned by one component store.
#[derive(Default)]
pub struct PtySessions {
    sessions: HashMap<u32, Arc<PtySession>>,
    next_id: AtomicU32,
}

impl PtySessions {
    pub fn insert(&mut self, session: Arc<PtySession>) -> u32 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.sessions.insert(id, session);
        id
    }

    pub fn get(&self, id: u32) -> Option<Arc<PtySession>> {
        self.sessions.get(&id).cloned()
    }

    pub fn remove(&mut self, id: u32) -> Option<Arc<PtySession>> {
        self.sessions.remove(&id)
    }

    /// Signal all live child process groups to exit when the component stops.
    pub fn close_all(&mut self) {
        for (_, session) in self.sessions.drain() {
            session.close();
        }
    }
}

impl Drop for PtySessions {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// One live OS pseudoterminal session.
pub struct PtySession {
    #[cfg(unix)]
    master_fd: Arc<std::os::fd::OwnedFd>,
    child_pid: AtomicI32,
    closed: AtomicBool,
    output_rx: Mutex<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
    write_tx: Mutex<Option<mpsc::Sender<Vec<u8>>>>,
    exit_rx: watch::Receiver<Option<i32>>,
}

impl PtySession {
    /// Take the single output stream receiver for `session.output()`.
    pub fn take_output_rx(&self) -> Option<mpsc::UnboundedReceiver<Vec<u8>>> {
        self.output_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    /// Clone the bounded writer sender for `session.write()`.
    pub fn write_sender(&self) -> Option<mpsc::Sender<Vec<u8>>> {
        self.write_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Clone the exit-status watcher for `session.wait()`.
    pub fn exit_watcher(&self) -> watch::Receiver<Option<i32>> {
        self.exit_rx.clone()
    }

    /// Resize the PTY (`TIOCSWINSZ`), delivering `SIGWINCH` to the foreground
    /// process group.
    pub fn resize(&self, columns: u16, rows: u16) {
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let ws = libc::winsize {
                ws_row: rows.max(1),
                ws_col: columns.max(1),
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            unsafe {
                let _ = libc::ioctl(self.master_fd.as_raw_fd(), libc::TIOCSWINSZ as _, &ws);
            }
        }
        #[cfg(not(unix))]
        {
            let _ = (columns, rows);
        }
    }

    /// Deliver POSIX signal `sig` to the PTY child's process group.
    pub fn signal(&self, sig: u32) {
        #[cfg(unix)]
        {
            let pid = self.child_pid.load(Ordering::Acquire);
            if pid > 0 {
                unsafe {
                    let _ = libc::kill(-pid, sig as libc::c_int);
                }
            }
        }
        #[cfg(not(unix))]
        {
            let _ = sig;
        }
    }

    /// Close the writer channel and send `SIGHUP` to the child process group.
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        let _ = self
            .write_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        #[cfg(unix)]
        {
            let pid = self.child_pid.load(Ordering::Acquire);
            if pid > 0 {
                unsafe {
                    let _ = libc::kill(-pid, libc::SIGHUP);
                }
            }
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        self.close();
    }
}

/// Spawn a new OS pseudoterminal session according to `options`.
#[cfg(unix)]
pub fn spawn_pty(options: PtySpawnOptions) -> std::result::Result<Arc<PtySession>, String> {
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Command, Stdio};

    let cols = options.columns.max(1);
    let rows = options.rows.max(1);
    let mut ws = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };

    let mut master_raw: libc::c_int = -1;
    let mut slave_raw: libc::c_int = -1;
    let open_rc = unsafe {
        libc::openpty(
            &mut master_raw,
            &mut slave_raw,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &mut ws,
        )
    };
    if open_rc != 0 {
        return Err(format!(
            "openpty failed: {}",
            std::io::Error::last_os_error()
        ));
    }

    // Wrap both descriptors immediately so any early error closes them cleanly.
    let master_fd = Arc::new(unsafe { OwnedFd::from_raw_fd(master_raw) });
    let slave_fd = unsafe { OwnedFd::from_raw_fd(slave_raw) };

    // Prevent child processes from inheriting the master side of the PTY.
    unsafe {
        let _ = libc::fcntl(master_fd.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
    }

    let program = options
        .program
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/bin/zsh".to_owned()
            } else {
                "/bin/sh".to_owned()
            }
        });

    let mut cmd = Command::new(&program);
    cmd.args(&options.args);
    if let Some(ref cwd) = options.cwd
        && !cwd.trim().is_empty()
    {
        cmd.current_dir(cwd);
    }

    // Standard terminal identification defaults; caller `options.env` overrides.
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("TERM_PROGRAM", "zenafx");
    cmd.env("TERM_PROGRAM_VERSION", "0.1.0");
    for (k, v) in &options.env {
        cmd.env(k, v);
    }

    // Wire stdio to null before `pre_exec` replaces fds 0/1/2 with `slave_fd`.
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::null());
    cmd.stderr(Stdio::null());

    let slave_raw_for_child = slave_fd.as_raw_fd();
    unsafe {
        cmd.pre_exec(move || {
            // Reset SIGPIPE to default (Rust ignores SIGPIPE in the parent).
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            if libc::setsid() == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(slave_raw_for_child, libc::TIOCSCTTY as _, 0) == -1 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::dup2(slave_raw_for_child, 0) == -1
                || libc::dup2(slave_raw_for_child, 1) == -1
                || libc::dup2(slave_raw_for_child, 2) == -1
            {
                return Err(std::io::Error::last_os_error());
            }
            if slave_raw_for_child > 2 {
                libc::close(slave_raw_for_child);
            }
            Ok(())
        });
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("could not spawn PTY program `{program}`: {e}"))?;

    // Drop the parent's copy of the slave fd immediately so EOF arrives on the
    // master fd as soon as the child (and its descendants) close the slave.
    drop(slave_fd);

    let pid = child.id() as i32;
    let (output_tx, output_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (write_tx, mut write_rx) = mpsc::channel::<Vec<u8>>(128);
    let (exit_tx, exit_rx) = watch::channel::<Option<i32>>(None);

    // Reader thread: stream raw bytes from the PTY master fd until EOF/EIO.
    let read_fd = Arc::clone(&master_fd);
    std::thread::Builder::new()
        .name(format!("zenafx-pty-read-{pid}"))
        .spawn(move || {
            let mut buf = [0u8; 4096];
            loop {
                let n = unsafe {
                    libc::read(
                        read_fd.as_raw_fd(),
                        buf.as_mut_ptr() as *mut libc::c_void,
                        buf.len(),
                    )
                };
                if n > 0 {
                    if output_tx.send(buf[..n as usize].to_vec()).is_err() {
                        break;
                    }
                } else if n == 0 {
                    break;
                } else {
                    let err = std::io::Error::last_os_error();
                    if err.kind() == std::io::ErrorKind::Interrupted {
                        continue;
                    }
                    // On Linux, master read returns EIO when the slave closes.
                    break;
                }
            }
        })
        .map_err(|e| format!("could not start PTY reader thread: {e}"))?;

    // Writer thread: drain queued guest writes to the PTY master fd without
    // blocking the component's Tokio runtime.
    let write_fd = Arc::clone(&master_fd);
    std::thread::Builder::new()
        .name(format!("zenafx-pty-write-{pid}"))
        .spawn(move || {
            while let Some(chunk) = write_rx.blocking_recv() {
                let mut offset = 0usize;
                while offset < chunk.len() {
                    let n = unsafe {
                        libc::write(
                            write_fd.as_raw_fd(),
                            chunk[offset..].as_ptr() as *const libc::c_void,
                            chunk.len() - offset,
                        )
                    };
                    if n > 0 {
                        offset += n as usize;
                    } else if n == 0 {
                        return;
                    } else {
                        let err = std::io::Error::last_os_error();
                        if err.kind() == std::io::ErrorKind::Interrupted {
                            continue;
                        }
                        return;
                    }
                }
            }
        })
        .map_err(|e| format!("could not start PTY writer thread: {e}"))?;

    let session = Arc::new(PtySession {
        master_fd,
        child_pid: AtomicI32::new(pid),
        closed: AtomicBool::new(false),
        output_rx: Mutex::new(Some(output_rx)),
        write_tx: Mutex::new(Some(write_tx)),
        exit_rx,
    });

    // Waiter thread: reap the child and publish its exit code.
    let waiter_session = Arc::downgrade(&session);
    std::thread::Builder::new()
        .name(format!("zenafx-pty-wait-{pid}"))
        .spawn(move || {
            let code = match child.wait() {
                Ok(status) => {
                    if let Some(c) = status.code() {
                        c
                    } else if let Some(sig) = status.signal() {
                        -sig
                    } else {
                        -1
                    }
                }
                Err(_) => -1,
            };
            if let Some(s) = waiter_session.upgrade() {
                s.child_pid.store(0, Ordering::Release);
            }
            let _ = exit_tx.send(Some(code));
        })
        .map_err(|e| format!("could not start PTY waiter thread: {e}"))?;

    Ok(session)
}

#[cfg(not(unix))]
pub fn spawn_pty(_options: PtySpawnOptions) -> std::result::Result<Arc<PtySession>, String> {
    Err("zenafx:host/pty is currently supported on Unix platforms (macOS and Linux)".to_owned())
}

/// Chunked `stream<u8>` producer backed by an unbounded byte-chunk channel.
///
/// Preserves leftover bytes if the guest supplies a read buffer smaller than
/// the next queued chunk so no bytes are ever dropped.
pub struct ByteChunkStream {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
    pending: Vec<u8>,
    offset: usize,
}

impl ByteChunkStream {
    pub fn new(rx: mpsc::UnboundedReceiver<Vec<u8>>) -> Self {
        Self {
            rx,
            pending: Vec::new(),
            offset: 0,
        }
    }
}

impl StreamProducer<UiHostState> for ByteChunkStream {
    type Item = u8;
    type Buffer = VecBuffer<u8>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<'a, UiHostState>,
        mut dst: Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        let Some(remaining) = dst.remaining(&mut store)? else {
            return Poll::Ready(Ok(StreamResult::Completed));
        };
        if remaining == 0 {
            return Poll::Ready(Ok(StreamResult::Completed));
        }

        if self.offset < self.pending.len() {
            let avail = self.pending.len() - self.offset;
            let take = avail.min(remaining);
            let slice = self.pending[self.offset..self.offset + take].to_vec();
            self.offset += take;
            if self.offset >= self.pending.len() {
                self.pending.clear();
                self.offset = 0;
            }
            dst.set_buffer(VecBuffer::from(slice));
            return Poll::Ready(Ok(StreamResult::Completed));
        }

        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(chunk)) => {
                if chunk.len() <= remaining {
                    dst.set_buffer(VecBuffer::from(chunk));
                } else {
                    let head = chunk[..remaining].to_vec();
                    self.pending = chunk;
                    self.offset = remaining;
                    dst.set_buffer(VecBuffer::from(head));
                }
                Poll::Ready(Ok(StreamResult::Completed))
            }
            Poll::Ready(None) => Poll::Ready(Ok(StreamResult::Dropped)),
            Poll::Pending if finish => Poll::Ready(Ok(StreamResult::Cancelled)),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Bind `zenafx:host/pty@0.1.0` on `linker`.
pub fn add_pty_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    let mut pty = linker.instance("zenafx:host/pty@0.1.0")?;

    pty.resource(
        "session",
        ResourceType::host::<HostPtySession>(),
        |mut store, rep| {
            if let Some(session) = store.data_mut().pty_sessions.remove(rep) {
                session.close();
            }
            Ok(())
        },
    )?;

    pty.func_wrap(
        "spawn",
        |mut caller: StoreContextMut<'_, UiHostState>, (options,): (PtySpawnOptions,)| {
            let res = match spawn_pty(options) {
                Ok(session) => {
                    let id = caller.data_mut().pty_sessions.insert(session);
                    Ok(Resource::<HostPtySession>::new_own(id))
                }
                Err(e) => Err(e),
            };
            Ok((res,))
        },
    )?;

    pty.func_wrap(
        "[method]session.output",
        |mut caller: StoreContextMut<'_, UiHostState>, (this,): (Resource<HostPtySession>,)| {
            let rx = caller
                .data()
                .pty_sessions
                .get(this.rep())
                .and_then(|s| s.take_output_rx());
            let stream = match rx {
                Some(rx) => StreamReader::new(&mut caller, ByteChunkStream::new(rx))?,
                None => StreamReader::new(&mut caller, std::iter::empty::<u8>())?,
            };
            Ok((stream,))
        },
    )?;

    pty.func_wrap_concurrent(
        "[method]session.write",
        |accessor, (this, data): (Resource<HostPtySession>, Vec<u8>)| {
            let tx = accessor.with(|mut store| {
                store
                    .get()
                    .pty_sessions
                    .get(this.rep())
                    .and_then(|s| s.write_sender())
            });
            Box::pin(async move {
                let Some(tx) = tx else {
                    return Ok((false,));
                };
                if data.is_empty() {
                    return Ok((!tx.is_closed(),));
                }
                Ok((tx.send(data).await.is_ok(),))
            })
        },
    )?;

    pty.func_wrap(
        "[method]session.resize",
        |caller: StoreContextMut<'_, UiHostState>,
         (this, columns, rows): (Resource<HostPtySession>, u16, u16)| {
            if let Some(session) = caller.data().pty_sessions.get(this.rep()) {
                session.resize(columns, rows);
            }
            Ok(())
        },
    )?;

    pty.func_wrap(
        "[method]session.signal",
        |caller: StoreContextMut<'_, UiHostState>, (this, sig): (Resource<HostPtySession>, u32)| {
            if let Some(session) = caller.data().pty_sessions.get(this.rep()) {
                session.signal(sig);
            }
            Ok(())
        },
    )?;

    pty.func_wrap_concurrent(
        "[method]session.wait",
        |accessor, (this,): (Resource<HostPtySession>,)| {
            let rx = accessor.with(|mut store| {
                store
                    .get()
                    .pty_sessions
                    .get(this.rep())
                    .map(|s| s.exit_watcher())
            });
            Box::pin(async move {
                let Some(mut rx) = rx else {
                    return Ok((-1i32,));
                };
                loop {
                    if let Some(code) = *rx.borrow_and_update() {
                        return Ok((code,));
                    }
                    if rx.changed().await.is_err() {
                        return Ok((-1i32,));
                    }
                }
            })
        },
    )?;

    Ok(())
}
