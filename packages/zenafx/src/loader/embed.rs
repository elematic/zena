//! Multi-slot micro-app embedding (`zenafx:host/embed@0.1.0`) and bidirectional
//! embedder-child messaging (`zenafx:host/channel@0.1.0`).
//!
//! Embedded components share the window's [`super::SharedHost`] (`PlatformRuntime`,
//! `RenderCore`, `TextEngine`, and input dispatcher), mount into a caller-owned
//! viewport `node`, and run in isolated `wasmtime::Store`s with
//! [`super::Capabilities::default()`] (UI + optional `channel` only).

use std::collections::HashMap;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use anyhow::Result;
use sha2::{Digest, Sha256};
use tokio::sync::{mpsc, watch};
use wasmtime::StoreContextMut;
use wasmtime::component::{
    ComponentType, Destination, Lift, Linker, Lower, Resource, ResourceType, StreamProducer,
    StreamReader, StreamResult,
};

use super::link::{HostNode, UiHostState};

/// Maximum recursive embedding depth (`root -> child -> ...`) allowed through
/// `zenafx:host/embed@0.1.0`.
pub const MAX_EMBED_DEPTH: u8 = 8;

/// Default memory cap (linear memory + GC heap) per embedded child store.
///
/// Wasmtime's copying GC uses two equal semi-spaces (leaving half the cap as
/// usable semi-space) and lazily commits virtual pages, keeping resident memory
/// low for small UI micro-apps while giving compute-heavy zero-capability
/// workers (such as embedded compilers) sufficient GC headroom.
pub const DEFAULT_EMBED_MEMORY_LIMIT: usize = 512 * 1024 * 1024;

/// Parse a `ZENAFX_EMBED_MEMORY_LIMIT_MB` value in MiB into bytes.
fn parse_embed_memory_limit_mb(raw: &str) -> Option<usize> {
    let mb = raw.trim().parse::<usize>().ok()?;
    (mb > 0).then(|| mb.saturating_mul(1024 * 1024))
}

/// Effective memory cap in bytes for embedded child stores, honoring
/// `ZENAFX_EMBED_MEMORY_LIMIT_MB` when set to a positive integer.
pub fn embed_memory_limit() -> usize {
    std::env::var("ZENAFX_EMBED_MEMORY_LIMIT_MB")
        .ok()
        .as_deref()
        .and_then(parse_embed_memory_limit_mb)
        .unwrap_or(DEFAULT_EMBED_MEMORY_LIMIT)
}

/// Marker type for `zenafx:host/embed@0.1.0`'s `embedded-app` resource.
pub struct HostEmbeddedApp;

/// WIT `zenafx:host/embed@0.1.0.mount-options`.
#[derive(Clone, Debug, ComponentType, Lift, Lower)]
#[component(record)]
pub struct MountOptions {
    #[component(name = "init-data")]
    pub init_data: Vec<u8>,
    pub title: Option<String>,
}

/// WIT `zenafx:host/embed@0.1.0.exit-kind`.
#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(enum)]
pub enum EmbedExitKind {
    #[component(name = "finished")]
    Finished,
    #[component(name = "closed")]
    Closed,
    #[component(name = "trapped")]
    Trapped,
}

/// WIT `zenafx:host/embed@0.1.0.embed-exit`.
#[derive(Clone, Debug, PartialEq, Eq, ComponentType, Lift, Lower)]
#[component(record)]
pub struct EmbedExit {
    pub kind: EmbedExitKind,
    #[component(name = "exit-code")]
    pub exit_code: i32,
    pub summary: Option<String>,
    pub message: String,
}

/// Shared bidirectional channel state held by an embedded micro-app
/// (`zenafx:host/channel@0.1.0`).
pub struct ChannelState {
    init_data: Vec<u8>,
    incoming_rx: Mutex<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
    outgoing_tx: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    exited: Arc<AtomicBool>,
    exit_tx: watch::Sender<Option<EmbedExit>>,
}

impl ChannelState {
    pub fn new(
        init_data: Vec<u8>,
        incoming_rx: mpsc::UnboundedReceiver<Vec<u8>>,
        outgoing_tx: mpsc::UnboundedSender<Vec<u8>>,
        exited: Arc<AtomicBool>,
        exit_tx: watch::Sender<Option<EmbedExit>>,
    ) -> Self {
        Self {
            init_data,
            incoming_rx: Mutex::new(Some(incoming_rx)),
            outgoing_tx: Mutex::new(Some(outgoing_tx)),
            exited,
            exit_tx,
        }
    }

    pub fn init_data(&self) -> Vec<u8> {
        self.init_data.clone()
    }

    pub fn take_incoming_rx(&self) -> Option<mpsc::UnboundedReceiver<Vec<u8>>> {
        self.incoming_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn send_outgoing(&self, payload: Vec<u8>) -> bool {
        let guard = self.outgoing_tx.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().is_some_and(|tx| tx.send(payload).is_ok())
    }

    pub fn done(&self, exit_code: i32, summary: Option<String>) {
        // Close the outgoing message stream so the embedder drains every
        // queued `channel.send` payload in order before observing `Finished`.
        let _ = self
            .outgoing_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if !self.exited.swap(true, Ordering::AcqRel) {
            let _ = self.exit_tx.send(Some(EmbedExit {
                kind: EmbedExitKind::Finished,
                exit_code,
                summary,
                message: String::new(),
            }));
        }
    }

    pub fn report_trapped(&self, message: String) {
        let _ = self
            .outgoing_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if !self.exited.swap(true, Ordering::AcqRel) {
            let _ = self.exit_tx.send(Some(EmbedExit {
                kind: EmbedExitKind::Trapped,
                exit_code: 1,
                summary: None,
                message,
            }));
        }
    }

    pub fn report_closed(&self) {
        let _ = self
            .outgoing_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if !self.exited.swap(true, Ordering::AcqRel) {
            let _ = self.exit_tx.send(Some(EmbedExit {
                kind: EmbedExitKind::Closed,
                exit_code: 1,
                summary: None,
                message: String::new(),
            }));
        }
    }
}

/// Embedder-side handle to one mounted micro-app (`resource embedded-app`).
pub struct EmbeddedAppHandle {
    embed_id: u32,
    incoming_tx: Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>,
    outgoing_rx: Mutex<Option<mpsc::UnboundedReceiver<Vec<u8>>>>,
    exit_rx: watch::Receiver<Option<EmbedExit>>,
    channel: Arc<ChannelState>,
    stop_cb: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl EmbeddedAppHandle {
    pub fn new(
        embed_id: u32,
        incoming_tx: mpsc::UnboundedSender<Vec<u8>>,
        outgoing_rx: mpsc::UnboundedReceiver<Vec<u8>>,
        exit_rx: watch::Receiver<Option<EmbedExit>>,
        channel: Arc<ChannelState>,
        stop_cb: Box<dyn FnOnce() + Send>,
    ) -> Self {
        Self {
            embed_id,
            incoming_tx: Mutex::new(Some(incoming_tx)),
            outgoing_rx: Mutex::new(Some(outgoing_rx)),
            exit_rx,
            channel,
            stop_cb: Mutex::new(Some(stop_cb)),
        }
    }

    pub fn id(&self) -> u32 {
        self.embed_id
    }

    pub fn take_messages_rx(&self) -> Option<mpsc::UnboundedReceiver<Vec<u8>>> {
        self.outgoing_rx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
    }

    pub fn send(&self, payload: Vec<u8>) -> bool {
        let guard = self.incoming_tx.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().is_some_and(|tx| tx.send(payload).is_ok())
    }

    pub fn exit_watcher(&self) -> watch::Receiver<Option<EmbedExit>> {
        self.exit_rx.clone()
    }

    pub fn close(&self) {
        let _ = self
            .incoming_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        self.channel.report_closed();
        let cb = self
            .stop_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(cb) = cb {
            cb();
        }
    }
}

impl Drop for EmbeddedAppHandle {
    fn drop(&mut self) {
        self.close();
    }
}

/// Live embedded-app table held in an embedder component's [`UiHostState`].
#[derive(Default)]
pub struct EmbeddedApps {
    apps: HashMap<u32, Arc<EmbeddedAppHandle>>,
    next_id: AtomicU32,
}

impl EmbeddedApps {
    pub fn insert(&mut self, handle: Arc<EmbeddedAppHandle>) -> u32 {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed) + 1;
        self.apps.insert(id, handle);
        id
    }

    pub fn get(&self, id: u32) -> Option<Arc<EmbeddedAppHandle>> {
        self.apps.get(&id).cloned()
    }

    pub fn remove(&mut self, id: u32) -> Option<Arc<EmbeddedAppHandle>> {
        self.apps.remove(&id)
    }

    pub fn close_all(&mut self) {
        for (_, app) in self.apps.drain() {
            app.close();
        }
    }
}

impl Drop for EmbeddedApps {
    fn drop(&mut self) {
        self.close_all();
    }
}

/// Host API backing `zenafx:host/embed@0.1.0`.
pub trait EmbedHost: Send + Sync {
    fn mount_bytes(
        &self,
        viewport: u32,
        wasm: Vec<u8>,
        options: MountOptions,
    ) -> std::result::Result<Arc<EmbeddedAppHandle>, String>;

    fn has_cached(&self, sha256: &str) -> bool;

    fn mount_cached(
        &self,
        viewport: u32,
        sha256: &str,
        options: MountOptions,
    ) -> std::result::Result<Arc<EmbeddedAppHandle>, String>;
}

/// Compute lowercase hex SHA-256 digest of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

/// Validate a 64-character lowercase hexadecimal SHA-256 digest so it cannot
/// traverse directories when joined onto the cache root.
pub fn is_valid_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Directory holding content-addressed `.wasm` and `.zenafx.cwasm` files for
/// micro-apps received over APC (`mount-bytes` / `mount-cached`).
pub fn microapp_cache_dir() -> PathBuf {
    if let Ok(override_dir) = std::env::var("ZENAFX_MICROAPP_CACHE")
        && !override_dir.trim().is_empty()
    {
        return PathBuf::from(override_dir);
    }
    if let Ok(xdg) = std::env::var("XDG_CACHE_HOME")
        && !xdg.trim().is_empty()
    {
        return PathBuf::from(xdg).join("zenafx/microapps");
    }
    if let Ok(home) = std::env::var("HOME")
        && !home.trim().is_empty()
    {
        if cfg!(target_os = "macos") {
            return PathBuf::from(home).join("Library/Caches/zenafx/microapps");
        }
        return PathBuf::from(home).join(".cache/zenafx/microapps");
    }
    std::env::temp_dir().join("zenafx-microapps")
}

/// Path to the cached `.wasm` file for `sha256`, or `None` if invalid.
pub fn cached_microapp_wasm_path(sha256: &str) -> Option<PathBuf> {
    if !is_valid_sha256_hex(sha256) {
        return None;
    }
    Some(microapp_cache_dir().join(format!("{sha256}.wasm")))
}

/// Atomically persist `wasm` under its SHA-256 cache path if not already stored.
pub fn persist_cached_microapp(sha256: &str, wasm: &[u8]) -> Option<PathBuf> {
    let path = cached_microapp_wasm_path(sha256)?;
    if let Ok(meta) = std::fs::metadata(&path)
        && meta.is_file()
        && meta.len() == wasm.len() as u64
    {
        return Some(path);
    }
    let parent = path.parent()?;
    std::fs::create_dir_all(parent).ok()?;
    let tmp = parent.join(format!(
        "{sha256}.tmp-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    if std::fs::write(&tmp, wasm).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return None;
    }
    if std::fs::rename(&tmp, &path).is_err() {
        let _ = std::fs::remove_file(&tmp);
        if path.is_file() {
            return Some(path);
        }
        return None;
    }
    Some(path)
}

/// Stream producer for `stream<list<u8>>` channels (`channel.incoming` and
/// `embedded-app.messages`).
pub struct MessageStream {
    rx: mpsc::UnboundedReceiver<Vec<u8>>,
}

impl MessageStream {
    pub fn new(rx: mpsc::UnboundedReceiver<Vec<u8>>) -> Self {
        Self { rx }
    }
}

impl StreamProducer<UiHostState> for MessageStream {
    type Item = Vec<u8>;
    type Buffer = Option<Vec<u8>>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<'a, UiHostState>,
        mut dst: Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        if dst.remaining(&mut store)? == Some(0) {
            return Poll::Ready(Ok(StreamResult::Completed));
        }
        match self.rx.poll_recv(cx) {
            Poll::Ready(Some(msg)) => {
                dst.set_buffer(Some(msg));
                Poll::Ready(Ok(StreamResult::Completed))
            }
            Poll::Ready(None) => Poll::Ready(Ok(StreamResult::Dropped)),
            Poll::Pending if finish => Poll::Ready(Ok(StreamResult::Cancelled)),
            Poll::Pending => Poll::Pending,
        }
    }
}

/// Bind `zenafx:host/channel@0.1.0` on `linker` for embedded micro-apps.
pub fn add_channel_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    let mut ch = linker.instance("zenafx:host/channel@0.1.0")?;

    ch.func_wrap(
        "init-data",
        |caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let data = caller
                .data()
                .channel
                .as_ref()
                .map(|c| c.init_data())
                .unwrap_or_default();
            Ok((data,))
        },
    )?;

    ch.func_wrap(
        "incoming",
        |mut caller: StoreContextMut<'_, UiHostState>, (): ()| {
            let rx = caller
                .data()
                .channel
                .as_ref()
                .and_then(|c| c.take_incoming_rx());
            let stream = match rx {
                Some(rx) => StreamReader::new(&mut caller, MessageStream::new(rx))?,
                None => StreamReader::new(&mut caller, std::iter::empty::<Vec<u8>>())?,
            };
            Ok((stream,))
        },
    )?;

    ch.func_wrap_concurrent("send", |accessor, (payload,): (Vec<u8>,)| {
        let channel = accessor.with(|mut store| store.get().channel.clone());
        Box::pin(async move {
            let ok = channel.is_some_and(|c| c.send_outgoing(payload));
            Ok((ok,))
        })
    })?;

    ch.func_wrap(
        "done",
        |caller: StoreContextMut<'_, UiHostState>, (exit_code, summary): (i32, Option<String>)| {
            if let Some(ref channel) = caller.data().channel {
                channel.done(exit_code, summary);
            }
            Ok(())
        },
    )?;

    Ok(())
}

/// Bind `zenafx:host/embed@0.1.0` on `linker` (default-on for all ZenaFX
/// components).
pub fn add_embed_to_linker(linker: &mut Linker<UiHostState>) -> Result<()> {
    let mut embed = linker.instance("zenafx:host/embed@0.1.0")?;

    embed.resource(
        "embedded-app",
        ResourceType::host::<HostEmbeddedApp>(),
        |mut store, rep| {
            if let Some(app) = store.data_mut().embedded_apps.remove(rep) {
                app.close();
            }
            Ok(())
        },
    )?;

    let host_from = |data: &UiHostState| -> wasmtime::Result<Arc<dyn EmbedHost>> {
        data.embed
            .clone()
            .ok_or_else(|| wasmtime::Error::msg("embed host unavailable in this context"))
    };

    embed.func_wrap(
        "mount-bytes",
        move |mut caller: StoreContextMut<'_, UiHostState>,
              (viewport, wasm, options): (Resource<HostNode>, Vec<u8>, MountOptions)| {
            let host = host_from(caller.data())?;
            let res = match host.mount_bytes(viewport.rep(), wasm, options) {
                Ok(app) => {
                    let id = caller.data_mut().embedded_apps.insert(app);
                    Ok(Resource::<HostEmbeddedApp>::new_own(id))
                }
                Err(e) => Err(e),
            };
            Ok((res,))
        },
    )?;

    embed.func_wrap(
        "has-cached",
        move |caller: StoreContextMut<'_, UiHostState>, (sha256,): (String,)| {
            let host = host_from(caller.data())?;
            Ok((host.has_cached(&sha256),))
        },
    )?;

    embed.func_wrap(
        "mount-cached",
        move |mut caller: StoreContextMut<'_, UiHostState>,
              (viewport, sha256, options): (Resource<HostNode>, String, MountOptions)| {
            let host = host_from(caller.data())?;
            let res = match host.mount_cached(viewport.rep(), &sha256, options) {
                Ok(app) => {
                    let id = caller.data_mut().embedded_apps.insert(app);
                    Ok(Resource::<HostEmbeddedApp>::new_own(id))
                }
                Err(e) => Err(e),
            };
            Ok((res,))
        },
    )?;

    embed.func_wrap(
        "[method]embedded-app.messages",
        |mut caller: StoreContextMut<'_, UiHostState>, (this,): (Resource<HostEmbeddedApp>,)| {
            let rx = caller
                .data()
                .embedded_apps
                .get(this.rep())
                .and_then(|a| a.take_messages_rx());
            let stream = match rx {
                Some(rx) => StreamReader::new(&mut caller, MessageStream::new(rx))?,
                None => StreamReader::new(&mut caller, std::iter::empty::<Vec<u8>>())?,
            };
            Ok((stream,))
        },
    )?;

    embed.func_wrap_concurrent(
        "[method]embedded-app.send",
        |accessor, (this, payload): (Resource<HostEmbeddedApp>, Vec<u8>)| {
            let app = accessor.with(|mut store| store.get().embedded_apps.get(this.rep()));
            Box::pin(async move {
                let ok = app.is_some_and(|a| a.send(payload));
                Ok((ok,))
            })
        },
    )?;

    embed.func_wrap_concurrent(
        "[method]embedded-app.wait",
        |accessor, (this,): (Resource<HostEmbeddedApp>,)| {
            let rx = accessor.with(|mut store| {
                store
                    .get()
                    .embedded_apps
                    .get(this.rep())
                    .map(|a| a.exit_watcher())
            });
            Box::pin(async move {
                let Some(mut rx) = rx else {
                    return Ok((EmbedExit {
                        kind: EmbedExitKind::Closed,
                        exit_code: 1,
                        summary: None,
                        message: String::new(),
                    },));
                };
                loop {
                    if let Some(exit) = rx.borrow_and_update().clone() {
                        return Ok((exit,));
                    }
                    if rx.changed().await.is_err() {
                        return Ok((EmbedExit {
                            kind: EmbedExitKind::Closed,
                            exit_code: 1,
                            summary: None,
                            message: String::new(),
                        },));
                    }
                }
            })
        },
    )?;

    embed.func_wrap(
        "[method]embedded-app.close",
        |caller: StoreContextMut<'_, UiHostState>, (this,): (Resource<HostEmbeddedApp>,)| {
            if let Some(app) = caller.data().embedded_apps.get(this.rep()) {
                app.close();
            }
            Ok(())
        },
    )?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embed_memory_limit_defaults_to_512_mib_and_parses_mb_override() {
        assert_eq!(DEFAULT_EMBED_MEMORY_LIMIT, 512 * 1024 * 1024);
        assert_eq!(parse_embed_memory_limit_mb("256"), Some(256 * 1024 * 1024));
        assert_eq!(parse_embed_memory_limit_mb(" 1024 "), Some(1024 * 1024 * 1024));
        assert_eq!(parse_embed_memory_limit_mb("0"), None);
        assert_eq!(parse_embed_memory_limit_mb("-8"), None);
        assert_eq!(parse_embed_memory_limit_mb("abc"), None);
    }
}
