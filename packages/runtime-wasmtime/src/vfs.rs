//! Virtual filesystem interposition (`zena:wasm/vfs@0.1.0` -> `wasi:filesystem@0.3.0`).
//!
//! A parent Zena component creates a [`VfsBridge`] resource via `zena:wasm/vfs`,
//! spawns an async loop pulling [`VfsRequest`]s and answering them against any
//! Zena `Filesystem` (such as `VirtualFilesystem`), and passes the bridge id in
//! `run-options.vfs` or `spawn-options.vfs`.
//!
//! When a child component runs with a mounted VFS, [`add_to_linker`] links a
//! custom `wasi:filesystem/{preopens,types}@0.3.0` implementation whose
//! [`FsDescriptor`] forwards virtual mounts over the [`VfsBridge`] and also
//! supports real host directories mounted alongside them.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, ready};
use std::time::UNIX_EPOCH;

use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;
use wasmtime::StoreContextMut;
use wasmtime::component::{
    Access, Accessor, Destination, FutureReader, HasSelf, Linker, Resource, Source,
    StreamConsumer, StreamProducer, StreamReader, StreamResult, VecBuffer,
};
use wasmtime_wasi::p3::bindings::clocks::system_clock::Instant as WasiInstant;

use crate::PathMap;
use crate::component::ComponentState;
use crate::component::bindings::zena::wasm::vfs as wit_vfs;

pub(crate) mod wasi_fs {
    wasmtime::component::bindgen!({
        path: "wit",
        world: "wasi:filesystem/imports@0.3.0",
        imports: {
            default: trappable,
            "wasi:filesystem/types.[method]descriptor.read-via-stream": trappable | store,
            "wasi:filesystem/types.[method]descriptor.write-via-stream": trappable | store,
            "wasi:filesystem/types.[method]descriptor.append-via-stream": trappable | store,
            "wasi:filesystem/types.[method]descriptor.read-directory": trappable | store,
            "wasi:filesystem/types.[method]descriptor.advise": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.sync-data": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.get-flags": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.get-type": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.set-size": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.set-times": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.sync": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.create-directory-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.stat": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.stat-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.set-times-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.link-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.open-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.readlink-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.remove-directory-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.rename-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.symlink-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.unlink-file-at": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.is-same-object": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.metadata-hash": async | trappable | store,
            "wasi:filesystem/types.[method]descriptor.metadata-hash-at": async | trappable | store,
        },
        with: {
            "wasi:clocks/system-clock": wasmtime_wasi::p3::bindings::clocks::system_clock,
            "wasi:filesystem/types.descriptor": crate::vfs::FsDescriptor,
        },
    });
}

use wasi_fs::wasi::filesystem::{preopens, types};

/// Maximum bytes delivered per poll in `read-via-stream`.
const READ_CHUNK_SIZE: usize = 64 * 1024;

static NEXT_BRIDGE_UID: AtomicU64 = AtomicU64::new(1);

// ============================================================================
// Shared VfsBridge (parent <-> child transport)
// ============================================================================

/// A preopen mapping from a child's guest directory name (`.` or `/...`) to a
/// canonical path in the parent's `Filesystem`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VfsMount {
    pub guest: String,
    pub root: String,
    pub read_only: bool,
}

/// The VFS configuration attached to a child store.
#[derive(Clone)]
pub struct MountedVfs {
    pub bridge: Arc<VfsBridge>,
    pub mounts: Vec<VfsMount>,
    /// Additional real host directories mounted alongside virtual preopens.
    pub host_dirs: PathMap,
}

#[derive(Clone, Debug)]
pub enum VfsRequestOp {
    Stat(String),
    ReadFile(String),
    WriteFile(String, Vec<u8>),
    ListDir(String),
    Mkdir(String),
    Unlink(String),
    Rmdir(String),
    Rename(String, String),
}

#[derive(Clone, Debug)]
pub struct VfsRequest {
    pub id: u64,
    pub op: VfsRequestOp,
}

#[derive(Debug)]
pub enum VfsResponse {
    Ok,
    Error(types::ErrorCode),
    Bytes(Vec<u8>),
    Stat(types::DescriptorStat),
    Entries(Vec<types::DirectoryEntry>),
}

/// Transport shared between a parent Zena component (serving `Filesystem`) and
/// any child or nested descendant components whose `wasi:filesystem` talks to
/// it.
pub struct VfsBridge {
    uid: u64,
    mounts: Vec<VfsMount>,
    req_tx: Mutex<Option<mpsc::UnboundedSender<VfsRequest>>>,
    req_rx: Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<VfsRequest>>>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<VfsResponse>>>,
}

/// Resource state stored in the parent's `ResourceTable` for `zena:wasm/vfs.bridge`.
pub struct VfsBridgeHandle {
    pub store_id: u32,
    pub bridge: Arc<VfsBridge>,
}

impl VfsBridge {
    pub fn new(mounts: Vec<VfsMount>) -> Arc<Self> {
        let (tx, rx) = mpsc::unbounded_channel();
        Arc::new(Self {
            uid: NEXT_BRIDGE_UID.fetch_add(1, Ordering::Relaxed),
            mounts,
            req_tx: Mutex::new(Some(tx)),
            req_rx: Arc::new(tokio::sync::Mutex::new(rx)),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
        })
    }

    pub fn uid(&self) -> u64 {
        self.uid
    }

    pub fn mounts(&self) -> &[VfsMount] {
        &self.mounts
    }

    pub fn req_rx(&self) -> Arc<tokio::sync::Mutex<mpsc::UnboundedReceiver<VfsRequest>>> {
        Arc::clone(&self.req_rx)
    }

    /// Closes the bridge so the parent's `next-request` returns `None` and any
    /// in-flight child requests fail cleanly with `ErrorCode::Io`.
    pub fn close(&self) {
        let _ = self.req_tx.lock().unwrap_or_else(|e| e.into_inner()).take();
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        pending.clear();
    }

    pub fn respond(&self, id: u64, response: VfsResponse) {
        let tx = self
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        if let Some(tx) = tx {
            let _ = tx.send(response);
        }
    }

    async fn call(&self, op: VfsRequestOp) -> Result<VfsResponse, types::ErrorCode> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
            let guard = self.req_tx.lock().unwrap_or_else(|e| e.into_inner());
            let Some(req_tx) = guard.as_ref() else {
                return Err(types::ErrorCode::Io);
            };
            pending.insert(id, tx);
            if req_tx.send(VfsRequest { id, op }).is_err() {
                pending.remove(&id);
                return Err(types::ErrorCode::Io);
            }
        }
        rx.await.map_err(|_| types::ErrorCode::Io)
    }

    pub async fn stat(&self, path: String) -> Result<types::DescriptorStat, types::ErrorCode> {
        match self.call(VfsRequestOp::Stat(path)).await? {
            VfsResponse::Stat(info) => Ok(info),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn read_file(&self, path: String) -> Result<Vec<u8>, types::ErrorCode> {
        match self.call(VfsRequestOp::ReadFile(path)).await? {
            VfsResponse::Bytes(bytes) => Ok(bytes),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn write_file(&self, path: String, data: Vec<u8>) -> Result<(), types::ErrorCode> {
        match self.call(VfsRequestOp::WriteFile(path, data)).await? {
            VfsResponse::Ok => Ok(()),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn list_dir(&self, path: String) -> Result<Vec<types::DirectoryEntry>, types::ErrorCode> {
        match self.call(VfsRequestOp::ListDir(path)).await? {
            VfsResponse::Entries(entries) => Ok(entries),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn mkdir(&self, path: String) -> Result<(), types::ErrorCode> {
        match self.call(VfsRequestOp::Mkdir(path)).await? {
            VfsResponse::Ok => Ok(()),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn unlink(&self, path: String) -> Result<(), types::ErrorCode> {
        match self.call(VfsRequestOp::Unlink(path)).await? {
            VfsResponse::Ok => Ok(()),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn rmdir(&self, path: String) -> Result<(), types::ErrorCode> {
        match self.call(VfsRequestOp::Rmdir(path)).await? {
            VfsResponse::Ok => Ok(()),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }

    pub async fn rename(&self, from: String, to: String) -> Result<(), types::ErrorCode> {
        match self.call(VfsRequestOp::Rename(from, to)).await? {
            VfsResponse::Ok => Ok(()),
            VfsResponse::Error(code) => Err(code),
            _ => Err(types::ErrorCode::Io),
        }
    }
}

// ============================================================================
// Path sandboxing and mount lookup helpers
// ============================================================================

/// Normalizes a root path in the parent's namespace (`""` or `"/"` -> `"/"`).
pub fn normalize_root(root: &str) -> String {
    let abs = root.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for seg in root.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if !parts.is_empty() && *parts.last().unwrap() != ".." {
                    parts.pop();
                } else if !abs {
                    parts.push("..");
                }
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() {
        return if abs { "/".to_string() } else { ".".to_string() };
    }
    if abs {
        format!("/{}", parts.join("/"))
    } else {
        parts.join("/")
    }
}

/// Resolves a WASI relative path `sub` against a descriptor's `(mount_root,
/// base_rel)`, rejecting leading `/` and any `..` climbing above `mount_root`.
/// Returns `(new_rel, full_path, has_trailing_slash)`.
pub(crate) fn resolve_sandboxed(
    mount_root: &str,
    base_rel: &str,
    sub: &str,
) -> Result<(String, String, bool), types::ErrorCode> {
    if sub.is_empty() {
        return Err(types::ErrorCode::NoEntry);
    }
    if sub.starts_with('/') {
        return Err(types::ErrorCode::NotPermitted);
    }
    let trailing_slash = sub.ends_with('/') && sub != "." && sub != "./";
    let mut parts: Vec<&str> = Vec::new();
    for seg in base_rel.split('/') {
        if !seg.is_empty() && seg != "." {
            parts.push(seg);
        }
    }
    for seg in sub.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(types::ErrorCode::NotPermitted);
                }
            }
            other => parts.push(other),
        }
    }
    let new_rel = parts.join("/");
    let full = join_mount_path(mount_root, &new_rel);
    Ok((new_rel, full, trailing_slash))
}

fn join_mount_path(mount_root: &str, rel: &str) -> String {
    if rel.is_empty() {
        return mount_root.to_string();
    }
    if mount_root == "/" {
        return format!("/{rel}");
    }
    if mount_root == "." || mount_root.is_empty() {
        return rel.to_string();
    }
    format!("{}/{rel}", mount_root.trim_end_matches('/'))
}

/// Resolves a path from a child's guest namespace (relative or absolute)
/// against its `mounts`. Returns `(parent_vfs_path, read_only)` when a mount
/// matches, or `None` if no virtual mount holds `path`.
pub fn resolve_guest_path(mounts: &[VfsMount], path: &str) -> Option<(String, bool)> {
    if mounts.is_empty() {
        return None;
    }
    let abs = path.starts_with('/');
    let mut best: Option<&VfsMount> = None;
    let mut best_len: isize = -1;
    let mut sub = path;
    for mount in mounts {
        if !abs {
            if mount.guest == "." && best_len < 0 {
                best = Some(mount);
                best_len = 0;
            }
        } else if mount.guest.starts_with('/') {
            let g = mount.guest.as_str();
            let matches = g == "/"
                || path == g
                || (path.starts_with(g) && path.as_bytes().get(g.len()) == Some(&b'/'));
            if matches && (g.len() as isize) > best_len {
                best = Some(mount);
                best_len = g.len() as isize;
                sub = &path[g.len()..];
            }
        }
    }
    let mount = if let Some(m) = best {
        m
    } else if !abs {
        &mounts[0]
    } else {
        return None;
    };
    let trimmed = sub.trim_start_matches('/');
    if trimmed.is_empty() || trimmed == "." {
        return Some((mount.root.clone(), mount.read_only));
    }
    let (_, full, _) = resolve_sandboxed(&mount.root, "", trimmed).ok()?;
    Some((full, mount.read_only))
}

// ============================================================================
// Host filesystem metadata/error helpers
// ============================================================================

fn io_error_to_wasi(err: std::io::Error) -> types::ErrorCode {
    use std::io::ErrorKind;
    match err.kind() {
        ErrorKind::NotFound => types::ErrorCode::NoEntry,
        ErrorKind::PermissionDenied => types::ErrorCode::Access,
        ErrorKind::AlreadyExists => types::ErrorCode::Exist,
        ErrorKind::InvalidInput => types::ErrorCode::Invalid,
        ErrorKind::NotADirectory => types::ErrorCode::NotDirectory,
        ErrorKind::IsADirectory => types::ErrorCode::IsDirectory,
        ErrorKind::DirectoryNotEmpty => types::ErrorCode::NotEmpty,
        ErrorKind::ReadOnlyFilesystem => types::ErrorCode::ReadOnly,
        ErrorKind::Unsupported => types::ErrorCode::Unsupported,
        _ => types::ErrorCode::Io,
    }
}

fn host_stat_from_metadata(meta: &std::fs::Metadata) -> types::DescriptorStat {
    let type_ = if meta.is_dir() {
        types::DescriptorType::Directory
    } else if meta.is_file() {
        types::DescriptorType::RegularFile
    } else if meta.file_type().is_symlink() {
        types::DescriptorType::SymbolicLink
    } else {
        types::DescriptorType::Other(None)
    };
    let stamp = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| WasiInstant {
            seconds: d.as_secs().min(i64::MAX as u64) as i64,
            nanoseconds: d.subsec_nanos(),
        });
    types::DescriptorStat {
        type_,
        link_count: 1,
        size: meta.len(),
        data_access_timestamp: stamp,
        data_modification_timestamp: stamp,
        status_change_timestamp: stamp,
    }
}

// ============================================================================
// Parent host implementation: zena:wasm/vfs@0.1.0
// ============================================================================

impl wit_vfs::Host for ComponentState {}

impl wit_vfs::HostBridge for ComponentState {
    fn create(&mut self, mounts: Vec<wit_vfs::Mount>) -> wasmtime::Result<Resource<VfsBridgeHandle>> {
        let converted: Vec<VfsMount> = mounts
            .into_iter()
            .map(|m| VfsMount {
                guest: m.guest,
                root: normalize_root(&m.root),
                read_only: m.read_only,
            })
            .collect();
        let bridge = VfsBridge::new(converted);
        let store_id = self.register_vfs_bridge(Arc::clone(&bridge));
        Ok(self.table.push(VfsBridgeHandle { store_id, bridge })?)
    }

    fn id(&mut self, handle: Resource<VfsBridgeHandle>) -> wasmtime::Result<u32> {
        Ok(self.table.get(&handle)?.store_id)
    }

    fn respond_ok(&mut self, handle: Resource<VfsBridgeHandle>, id: u64) -> wasmtime::Result<()> {
        self.table.get(&handle)?.bridge.respond(id, VfsResponse::Ok);
        Ok(())
    }

    fn respond_error(
        &mut self,
        handle: Resource<VfsBridgeHandle>,
        id: u64,
        code: types::ErrorCode,
    ) -> wasmtime::Result<()> {
        self.table
            .get(&handle)?
            .bridge
            .respond(id, VfsResponse::Error(code));
        Ok(())
    }

    fn respond_bytes(
        &mut self,
        handle: Resource<VfsBridgeHandle>,
        id: u64,
        data: Vec<u8>,
    ) -> wasmtime::Result<()> {
        self.table
            .get(&handle)?
            .bridge
            .respond(id, VfsResponse::Bytes(data));
        Ok(())
    }

    fn respond_stat(
        &mut self,
        handle: Resource<VfsBridgeHandle>,
        id: u64,
        info: types::DescriptorStat,
    ) -> wasmtime::Result<()> {
        self.table
            .get(&handle)?
            .bridge
            .respond(id, VfsResponse::Stat(info));
        Ok(())
    }

    fn respond_entries(
        &mut self,
        handle: Resource<VfsBridgeHandle>,
        id: u64,
        entries: Vec<types::DirectoryEntry>,
    ) -> wasmtime::Result<()> {
        self.table
            .get(&handle)?
            .bridge
            .respond(id, VfsResponse::Entries(entries));
        Ok(())
    }

    fn close(&mut self, handle: Resource<VfsBridgeHandle>) -> wasmtime::Result<()> {
        let entry = self.table.get(&handle)?;
        let store_id = entry.store_id;
        entry.bridge.close();
        self.unregister_vfs_bridge(store_id);
        Ok(())
    }

    fn drop(&mut self, handle: Resource<VfsBridgeHandle>) -> wasmtime::Result<()> {
        let entry = self.table.delete(handle)?;
        entry.bridge.close();
        self.unregister_vfs_bridge(entry.store_id);
        Ok(())
    }
}

impl wit_vfs::HostBridgeWithStore<ComponentState> for HasSelf<ComponentState> {
    async fn next_request(
        accessor: &Accessor<ComponentState, Self>,
        handle: Resource<VfsBridgeHandle>,
    ) -> wasmtime::Result<Option<wit_vfs::Request>> {
        let rx = accessor.with(|mut store: Access<'_, ComponentState, Self>| -> wasmtime::Result<_> {
            Ok(store.get().table.get(&handle)?.bridge.req_rx())
        })?;
        let next = rx.lock().await.recv().await;
        Ok(next.map(|req| wit_vfs::Request {
            id: req.id,
            op: match req.op {
                VfsRequestOp::Stat(p) => wit_vfs::RequestOp::Stat(p),
                VfsRequestOp::ReadFile(p) => wit_vfs::RequestOp::ReadFile(p),
                VfsRequestOp::WriteFile(p, data) => wit_vfs::RequestOp::WriteFile((p, data)),
                VfsRequestOp::ListDir(p) => wit_vfs::RequestOp::ListDir(p),
                VfsRequestOp::Mkdir(p) => wit_vfs::RequestOp::Mkdir(p),
                VfsRequestOp::Unlink(p) => wit_vfs::RequestOp::Unlink(p),
                VfsRequestOp::Rmdir(p) => wit_vfs::RequestOp::Rmdir(p),
                VfsRequestOp::Rename(from, to) => wit_vfs::RequestOp::Rename((from, to)),
            },
        }))
    }
}

// ============================================================================
// Child descriptor backend (Virtual VfsBridge or Host PathBuf)
// ============================================================================

#[derive(Clone)]
enum FsBackend {
    Virtual(Arc<VfsBridge>),
    Host(PathBuf),
}

impl FsBackend {
    fn identity(&self) -> u64 {
        match self {
            FsBackend::Virtual(b) => b.uid(),
            FsBackend::Host(_) => 0,
        }
    }

    fn host_path(&self, rel: &str) -> PathBuf {
        match self {
            FsBackend::Host(root) => {
                if rel.is_empty() {
                    root.clone()
                } else {
                    root.join(rel)
                }
            }
            FsBackend::Virtual(_) => unreachable!(),
        }
    }

    async fn stat(
        &self,
        full_vfs: String,
        rel: String,
    ) -> Result<types::DescriptorStat, types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.stat(full_vfs).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || {
                    let meta = std::fs::metadata(&path).map_err(io_error_to_wasi)?;
                    Ok(host_stat_from_metadata(&meta))
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn read_file(&self, full_vfs: String, rel: String) -> Result<Vec<u8>, types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.read_file(full_vfs).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || std::fs::read(&path).map_err(io_error_to_wasi))
                    .await
                    .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn write_file(
        &self,
        full_vfs: String,
        rel: String,
        data: Vec<u8>,
    ) -> Result<(), types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.write_file(full_vfs, data).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || {
                    std::fs::write(&path, data).map_err(io_error_to_wasi)
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn list_dir(
        &self,
        full_vfs: String,
        rel: String,
    ) -> Result<Vec<types::DirectoryEntry>, types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.list_dir(full_vfs).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || {
                    let rd = std::fs::read_dir(&path).map_err(io_error_to_wasi)?;
                    let mut out = Vec::new();
                    for item in rd {
                        let entry = item.map_err(io_error_to_wasi)?;
                        let name = entry
                            .file_name()
                            .into_string()
                            .map_err(|_| types::ErrorCode::IllegalByteSequence)?;
                        let ft = entry.file_type().map_err(io_error_to_wasi)?;
                        let type_ = if ft.is_dir() {
                            types::DescriptorType::Directory
                        } else if ft.is_file() {
                            types::DescriptorType::RegularFile
                        } else if ft.is_symlink() {
                            types::DescriptorType::SymbolicLink
                        } else {
                            types::DescriptorType::Other(None)
                        };
                        out.push(types::DirectoryEntry { name, type_ });
                    }
                    Ok(out)
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn mkdir(&self, full_vfs: String, rel: String) -> Result<(), types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.mkdir(full_vfs).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || {
                    std::fs::create_dir(&path).map_err(io_error_to_wasi)
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn unlink(&self, full_vfs: String, rel: String) -> Result<(), types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.unlink(full_vfs).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || {
                    std::fs::remove_file(&path).map_err(io_error_to_wasi)
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn rmdir(&self, full_vfs: String, rel: String) -> Result<(), types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.rmdir(full_vfs).await,
            FsBackend::Host(_) => {
                let path = self.host_path(&rel);
                tokio::task::spawn_blocking(move || {
                    std::fs::remove_dir(&path).map_err(io_error_to_wasi)
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }

    async fn rename(
        &self,
        from_vfs: String,
        from_rel: String,
        to_vfs: String,
        to_rel: String,
    ) -> Result<(), types::ErrorCode> {
        match self {
            FsBackend::Virtual(bridge) => bridge.rename(from_vfs, to_vfs).await,
            FsBackend::Host(_) => {
                let from_path = self.host_path(&from_rel);
                let to_path = self.host_path(&to_rel);
                tokio::task::spawn_blocking(move || {
                    std::fs::rename(&from_path, &to_path).map_err(io_error_to_wasi)
                })
                .await
                .map_err(|_| types::ErrorCode::Io)?
            }
        }
    }
}

/// WASI 0.3 `descriptor` resource for a child component running with a mounted VFS.
#[derive(Clone)]
pub struct FsDescriptor {
    backend: FsBackend,
    mount_root: String,
    rel_path: String,
    is_dir: bool,
    flags: types::DescriptorFlags,
    /// True immediately after opening with `create` (new file) or `truncate`,
    /// allowing a full write at offset 0 to skip a redundant read-modify-write.
    fresh_empty: Arc<AtomicBool>,
}

impl FsDescriptor {
    fn virtual_dir(bridge: Arc<VfsBridge>, root: String, read_only: bool) -> Self {
        let flags = if read_only {
            types::DescriptorFlags::READ
        } else {
            types::DescriptorFlags::READ | types::DescriptorFlags::MUTATE_DIRECTORY
        };
        Self {
            backend: FsBackend::Virtual(bridge),
            mount_root: root,
            rel_path: String::new(),
            is_dir: true,
            flags,
            fresh_empty: Arc::new(AtomicBool::new(false)),
        }
    }

    fn host_dir(root: PathBuf) -> Self {
        let mount_root = root.to_string_lossy().to_string();
        Self {
            backend: FsBackend::Host(root),
            mount_root,
            rel_path: String::new(),
            is_dir: true,
            flags: types::DescriptorFlags::READ | types::DescriptorFlags::MUTATE_DIRECTORY,
            fresh_empty: Arc::new(AtomicBool::new(false)),
        }
    }

    fn full_path(&self) -> String {
        join_mount_path(&self.mount_root, &self.rel_path)
    }

    fn require_dir(&self) -> Result<(), types::ErrorCode> {
        if self.is_dir {
            Ok(())
        } else {
            Err(types::ErrorCode::NotDirectory)
        }
    }

    fn require_mutate_dir(&self) -> Result<(), types::ErrorCode> {
        self.require_dir()?;
        if self.flags.contains(types::DescriptorFlags::MUTATE_DIRECTORY) {
            Ok(())
        } else {
            Err(types::ErrorCode::ReadOnly)
        }
    }
}

// ============================================================================
// Stream producers and consumers for read-via-stream, write-via-stream, read-directory
// ============================================================================

struct VfsReadProducer {
    fetch: Option<JoinHandle<Result<Vec<u8>, types::ErrorCode>>>,
    data: Option<Vec<u8>>,
    pos: usize,
    offset: u64,
    result: Option<oneshot::Sender<Result<(), types::ErrorCode>>>,
}

impl VfsReadProducer {
    fn new(
        fetch: JoinHandle<Result<Vec<u8>, types::ErrorCode>>,
        offset: u64,
        result: oneshot::Sender<Result<(), types::ErrorCode>>,
    ) -> Self {
        Self {
            fetch: Some(fetch),
            data: None,
            pos: 0,
            offset,
            result: Some(result),
        }
    }

    fn finish(&mut self, res: Result<(), types::ErrorCode>) {
        if let Some(tx) = self.result.take() {
            let _ = tx.send(res);
        }
    }
}

impl Drop for VfsReadProducer {
    fn drop(&mut self) {
        if let Some(handle) = self.fetch.take() {
            handle.abort();
        }
        self.finish(Ok(()));
    }
}

impl<D> StreamProducer<D> for VfsReadProducer {
    type Item = u8;
    type Buffer = VecBuffer<u8>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        _store: StoreContextMut<'a, D>,
        mut dst: Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        if let Some(handle) = self.fetch.as_mut() {
            let fetched = match Pin::new(&mut *handle).poll(cx) {
                Poll::Pending if finish => {
                    handle.abort();
                    return Poll::Ready(Ok(StreamResult::Cancelled));
                }
                other => ready!(other),
            };
            self.fetch = None;
            match fetched {
                Ok(Ok(bytes)) => {
                    let start = (self.offset as usize).min(bytes.len());
                    self.pos = start;
                    self.data = Some(bytes);
                }
                Ok(Err(code)) => {
                    self.finish(Err(code));
                    return Poll::Ready(Ok(StreamResult::Dropped));
                }
                Err(_) => {
                    self.finish(Err(types::ErrorCode::Io));
                    return Poll::Ready(Ok(StreamResult::Dropped));
                }
            }
        }

        let Some(bytes) = self.data.as_ref() else {
            self.finish(Ok(()));
            return Poll::Ready(Ok(StreamResult::Dropped));
        };
        if self.pos >= bytes.len() {
            self.data = None;
            self.finish(Ok(()));
            return Poll::Ready(Ok(StreamResult::Dropped));
        }
        let end = (self.pos + READ_CHUNK_SIZE).min(bytes.len());
        let chunk = bytes[self.pos..end].to_vec();
        self.pos = end;
        dst.set_buffer(chunk.into());
        Poll::Ready(Ok(StreamResult::Completed))
    }
}

struct VfsReadDirProducer {
    fetch: Option<JoinHandle<Result<Vec<types::DirectoryEntry>, types::ErrorCode>>>,
    entries: Option<Vec<types::DirectoryEntry>>,
    pos: usize,
    result: Option<oneshot::Sender<Result<(), types::ErrorCode>>>,
}

impl VfsReadDirProducer {
    fn new(
        fetch: JoinHandle<Result<Vec<types::DirectoryEntry>, types::ErrorCode>>,
        result: oneshot::Sender<Result<(), types::ErrorCode>>,
    ) -> Self {
        Self {
            fetch: Some(fetch),
            entries: None,
            pos: 0,
            result: Some(result),
        }
    }

    fn finish(&mut self, res: Result<(), types::ErrorCode>) {
        if let Some(tx) = self.result.take() {
            let _ = tx.send(res);
        }
    }
}

impl Drop for VfsReadDirProducer {
    fn drop(&mut self) {
        if let Some(handle) = self.fetch.take() {
            handle.abort();
        }
        self.finish(Ok(()));
    }
}

impl<D> StreamProducer<D> for VfsReadDirProducer {
    type Item = types::DirectoryEntry;
    type Buffer = VecBuffer<types::DirectoryEntry>;

    fn poll_produce<'a>(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut store: StoreContextMut<'a, D>,
        mut dst: Destination<'a, Self::Item, Self::Buffer>,
        finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        if let Some(handle) = self.fetch.as_mut() {
            let fetched = match Pin::new(&mut *handle).poll(cx) {
                Poll::Pending if finish => {
                    handle.abort();
                    return Poll::Ready(Ok(StreamResult::Cancelled));
                }
                other => ready!(other),
            };
            self.fetch = None;
            match fetched {
                Ok(Ok(entries)) => {
                    let filtered: Vec<types::DirectoryEntry> = entries
                        .into_iter()
                        .filter(|e| e.name != "." && e.name != "..")
                        .collect();
                    self.entries = Some(filtered);
                    self.pos = 0;
                }
                Ok(Err(code)) => {
                    self.finish(Err(code));
                    return Poll::Ready(Ok(StreamResult::Dropped));
                }
                Err(_) => {
                    self.finish(Err(types::ErrorCode::Io));
                    return Poll::Ready(Ok(StreamResult::Dropped));
                }
            }
        }

        let Some(entries) = self.entries.as_ref() else {
            self.finish(Ok(()));
            return Poll::Ready(Ok(StreamResult::Dropped));
        };
        if self.pos >= entries.len() {
            self.entries = None;
            self.finish(Ok(()));
            return Poll::Ready(Ok(StreamResult::Dropped));
        }
        let count = dst.remaining(&mut store).unwrap_or(32).max(1);
        let end = (self.pos + count).min(entries.len());
        let batch = entries[self.pos..end].to_vec();
        self.pos = end;
        dst.set_buffer(batch.into());
        Poll::Ready(Ok(StreamResult::Completed))
    }
}

#[derive(Copy, Clone)]
enum WriteMode {
    Offset(u64),
    Append,
}

struct VfsWriteConsumer {
    desc: FsDescriptor,
    mode: WriteMode,
    buf: Vec<u8>,
    result: Option<oneshot::Sender<Result<(), types::ErrorCode>>>,
    runtime: tokio::runtime::Handle,
}

impl<D> StreamConsumer<D> for VfsWriteConsumer {
    type Item = u8;

    fn poll_consume(
        mut self: Pin<&mut Self>,
        _cx: &mut Context<'_>,
        store: StoreContextMut<D>,
        src: Source<Self::Item>,
        _finish: bool,
    ) -> Poll<wasmtime::Result<StreamResult>> {
        let mut src = src.as_direct(store);
        let remaining = src.remaining();
        if !remaining.is_empty() {
            self.buf.extend_from_slice(remaining);
            let n = remaining.len();
            src.mark_read(n);
        }
        Poll::Ready(Ok(StreamResult::Completed))
    }
}

impl Drop for VfsWriteConsumer {
    fn drop(&mut self) {
        let Some(tx) = self.result.take() else {
            return;
        };
        let desc = self.desc.clone();
        let mode = self.mode;
        let data = std::mem::take(&mut self.buf);
        self.runtime.spawn(async move {
            let full = desc.full_path();
            let rel = desc.rel_path.clone();
            let res = match mode {
                WriteMode::Offset(0) if desc.fresh_empty.swap(false, Ordering::AcqRel) => {
                    desc.backend.write_file(full, rel, data).await
                }
                WriteMode::Offset(offset) => {
                    desc.fresh_empty.store(false, Ordering::Release);
                    match desc.backend.read_file(full.clone(), rel.clone()).await {
                        Ok(mut existing) => {
                            let start = offset as usize;
                            let end = start.saturating_add(data.len());
                            if end > existing.len() {
                                existing.resize(end, 0);
                            }
                            existing[start..start + data.len()].copy_from_slice(&data);
                            desc.backend.write_file(full, rel, existing).await
                        }
                        Err(e) => Err(e),
                    }
                }
                WriteMode::Append => {
                    desc.fresh_empty.store(false, Ordering::Release);
                    match desc.backend.read_file(full.clone(), rel.clone()).await {
                        Ok(mut existing) => {
                            existing.extend_from_slice(&data);
                            desc.backend.write_file(full, rel, existing).await
                        }
                        Err(e) => Err(e),
                    }
                }
            };
            let _ = tx.send(res);
        });
    }
}

// ============================================================================
// Child host implementation: wasi:filesystem/{preopens,types}@0.3.0
// ============================================================================

/// Links the VFS-backed `wasi:filesystem/{preopens,types}@0.3.0` implementation
/// onto `linker` (used for child stores that have a `MountedVfs`).
pub fn add_to_linker(linker: &mut Linker<ComponentState>) -> wasmtime::Result<()> {
    types::add_to_linker::<_, HasSelf<_>>(linker, |state| state)?;
    preopens::add_to_linker::<_, HasSelf<_>>(linker, |state| state)?;
    Ok(())
}

impl preopens::Host for ComponentState {
    fn get_directories(&mut self) -> wasmtime::Result<Vec<(Resource<FsDescriptor>, String)>> {
        let Some(mounted) = self.mounted_vfs.clone() else {
            return Ok(Vec::new());
        };
        let mut out = Vec::with_capacity(mounted.mounts.len() + mounted.host_dirs.len());
        for mount in &mounted.mounts {
            let desc = FsDescriptor::virtual_dir(
                Arc::clone(&mounted.bridge),
                mount.root.clone(),
                mount.read_only,
            );
            let res = self.table.push(desc)?;
            out.push((res, mount.guest.clone()));
        }
        for (guest, host_path) in &mounted.host_dirs {
            let desc = FsDescriptor::host_dir(host_path.clone());
            let res = self.table.push(desc)?;
            out.push((res, guest.clone()));
        }
        Ok(out)
    }
}

impl types::Host for ComponentState {}

impl types::HostDescriptor for ComponentState {
    fn drop(&mut self, fd: Resource<FsDescriptor>) -> wasmtime::Result<()> {
        let _ = self.table.delete(fd)?;
        Ok(())
    }
}

fn get_desc(
    state: &ComponentState,
    fd: &Resource<FsDescriptor>,
) -> wasmtime::Result<FsDescriptor> {
    Ok(state.table.get(fd)?.clone())
}

fn descriptor_type_tag(ty: &types::DescriptorType) -> u8 {
    match ty {
        types::DescriptorType::BlockDevice => 1,
        types::DescriptorType::CharacterDevice => 2,
        types::DescriptorType::Directory => 3,
        types::DescriptorType::Fifo => 4,
        types::DescriptorType::SymbolicLink => 5,
        types::DescriptorType::RegularFile => 6,
        types::DescriptorType::Socket => 7,
        types::DescriptorType::Other(_) => 0,
    }
}

fn compute_metadata_hash(
    backend_id: u64,
    full_path: &str,
    info: &types::DescriptorStat,
) -> types::MetadataHashValue {
    let mut h1 = std::collections::hash_map::DefaultHasher::new();
    backend_id.hash(&mut h1);
    full_path.hash(&mut h1);
    let lower = h1.finish();

    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    info.size.hash(&mut h2);
    if let Some(ts) = info.data_modification_timestamp {
        ts.seconds.hash(&mut h2);
        ts.nanoseconds.hash(&mut h2);
    }
    descriptor_type_tag(&info.type_).hash(&mut h2);
    let upper = h2.finish();

    types::MetadataHashValue { lower, upper }
}

impl types::HostDescriptorWithStore<ComponentState> for HasSelf<ComponentState> {
    fn read_via_stream(
        mut store: Access<'_, ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        offset: types::Filesize,
    ) -> wasmtime::Result<(
        StreamReader<u8>,
        FutureReader<Result<(), types::ErrorCode>>,
    )> {
        let desc = get_desc(store.get(), &fd)?;
        if desc.is_dir {
            return Ok((
                StreamReader::new(&mut store, std::iter::empty())?,
                FutureReader::new(&mut store, async {
                    wasmtime::error::Ok(Err(types::ErrorCode::IsDirectory))
                })?,
            ));
        }
        if !desc.flags.contains(types::DescriptorFlags::READ) {
            return Ok((
                StreamReader::new(&mut store, std::iter::empty())?,
                FutureReader::new(&mut store, async {
                    wasmtime::error::Ok(Err(types::ErrorCode::NotPermitted))
                })?,
            ));
        }
        let full = desc.full_path();
        let rel = desc.rel_path.clone();
        let backend = desc.backend.clone();
        let fetch = tokio::spawn(async move { backend.read_file(full, rel).await });
        let (tx, rx) = oneshot::channel();
        Ok((
            StreamReader::new(&mut store, VfsReadProducer::new(fetch, offset, tx))?,
            FutureReader::new(&mut store, rx)?,
        ))
    }

    fn write_via_stream(
        mut store: Access<'_, ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        mut data: StreamReader<u8>,
        offset: types::Filesize,
    ) -> wasmtime::Result<FutureReader<Result<(), types::ErrorCode>>> {
        let desc = get_desc(store.get(), &fd)?;
        if desc.is_dir {
            data.close(&mut store)?;
            return FutureReader::new(&mut store, async {
                wasmtime::error::Ok(Err(types::ErrorCode::IsDirectory))
            });
        }
        if !desc.flags.contains(types::DescriptorFlags::WRITE) {
            data.close(&mut store)?;
            return FutureReader::new(&mut store, async {
                wasmtime::error::Ok(Err(types::ErrorCode::NotPermitted))
            });
        }
        let (tx, rx) = oneshot::channel();
        let consumer = VfsWriteConsumer {
            desc,
            mode: WriteMode::Offset(offset),
            buf: Vec::new(),
            result: Some(tx),
            runtime: tokio::runtime::Handle::current(),
        };
        data.pipe(&mut store, consumer)?;
        FutureReader::new(&mut store, rx)
    }

    fn append_via_stream(
        mut store: Access<'_, ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        mut data: StreamReader<u8>,
    ) -> wasmtime::Result<FutureReader<Result<(), types::ErrorCode>>> {
        let desc = get_desc(store.get(), &fd)?;
        if desc.is_dir {
            data.close(&mut store)?;
            return FutureReader::new(&mut store, async {
                wasmtime::error::Ok(Err(types::ErrorCode::IsDirectory))
            });
        }
        if !desc.flags.contains(types::DescriptorFlags::WRITE) {
            data.close(&mut store)?;
            return FutureReader::new(&mut store, async {
                wasmtime::error::Ok(Err(types::ErrorCode::NotPermitted))
            });
        }
        let (tx, rx) = oneshot::channel();
        let consumer = VfsWriteConsumer {
            desc,
            mode: WriteMode::Append,
            buf: Vec::new(),
            result: Some(tx),
            runtime: tokio::runtime::Handle::current(),
        };
        data.pipe(&mut store, consumer)?;
        FutureReader::new(&mut store, rx)
    }

    fn read_directory(
        mut store: Access<'_, ComponentState, Self>,
        fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<(
        StreamReader<types::DirectoryEntry>,
        FutureReader<Result<(), types::ErrorCode>>,
    )> {
        let desc = get_desc(store.get(), &fd)?;
        if !desc.is_dir {
            return Ok((
                StreamReader::new(&mut store, std::iter::empty())?,
                FutureReader::new(&mut store, async {
                    wasmtime::error::Ok(Err(types::ErrorCode::NotDirectory))
                })?,
            ));
        }
        let full = desc.full_path();
        let rel = desc.rel_path.clone();
        let backend = desc.backend.clone();
        let fetch = tokio::spawn(async move { backend.list_dir(full, rel).await });
        let (tx, rx) = oneshot::channel();
        Ok((
            StreamReader::new(&mut store, VfsReadDirProducer::new(fetch, tx))?,
            FutureReader::new(&mut store, rx)?,
        ))
    }

    async fn advise(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
        _offset: types::Filesize,
        _length: types::Filesize,
        _advice: types::Advice,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        Ok(Ok(()))
    }

    async fn sync_data(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        Ok(Ok(()))
    }

    async fn sync(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        Ok(Ok(()))
    }

    async fn get_flags(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<Result<types::DescriptorFlags, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        Ok(Ok(desc.flags))
    }

    async fn get_type(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<Result<types::DescriptorType, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        Ok(Ok(if desc.is_dir {
            types::DescriptorType::Directory
        } else {
            types::DescriptorType::RegularFile
        }))
    }

    async fn set_size(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        size: types::Filesize,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if desc.is_dir {
            return Ok(Err(types::ErrorCode::IsDirectory));
        }
        if !desc.flags.contains(types::DescriptorFlags::WRITE) {
            return Ok(Err(types::ErrorCode::NotPermitted));
        }
        let full = desc.full_path();
        let rel = desc.rel_path.clone();
        desc.fresh_empty.store(false, Ordering::Release);
        let mut bytes = match desc.backend.read_file(full.clone(), rel.clone()).await {
            Ok(b) => b,
            Err(e) => return Ok(Err(e)),
        };
        bytes.resize(size as usize, 0);
        Ok(desc.backend.write_file(full, rel, bytes).await)
    }

    async fn set_times(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
        _data_access_timestamp: types::NewTimestamp,
        _data_modification_timestamp: types::NewTimestamp,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        Ok(Ok(()))
    }

    async fn set_times_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        _path_flags: types::PathFlags,
        path: String,
        _data_access_timestamp: types::NewTimestamp,
        _data_modification_timestamp: types::NewTimestamp,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_mutate_dir() {
            return Ok(Err(e));
        }
        let (rel, full, _) = match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        match desc.backend.stat(full, rel).await {
            Ok(_) => Ok(Ok(())),
            Err(e) => Ok(Err(e)),
        }
    }

    async fn create_directory_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        path: String,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_mutate_dir() {
            return Ok(Err(e));
        }
        let (rel, full, _) = match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        Ok(desc.backend.mkdir(full, rel).await)
    }

    async fn stat(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<Result<types::DescriptorStat, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        let full = desc.full_path();
        let rel = desc.rel_path.clone();
        Ok(desc.backend.stat(full, rel).await)
    }

    async fn stat_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        _path_flags: types::PathFlags,
        path: String,
    ) -> wasmtime::Result<Result<types::DescriptorStat, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_dir() {
            return Ok(Err(e));
        }
        let (rel, full, trailing_slash) =
            match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            };
        let info = match desc.backend.stat(full, rel).await {
            Ok(info) => info,
            Err(e) => return Ok(Err(e)),
        };
        if trailing_slash && !matches!(info.type_, types::DescriptorType::Directory) {
            return Ok(Err(types::ErrorCode::NotDirectory));
        }
        Ok(Ok(info))
    }

    async fn open_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        _path_flags: types::PathFlags,
        path: String,
        open_flags: types::OpenFlags,
        flags: types::DescriptorFlags,
    ) -> wasmtime::Result<Result<Resource<FsDescriptor>, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_dir() {
            return Ok(Err(e));
        }
        let wants_mutate = flags.contains(types::DescriptorFlags::WRITE)
            || flags.contains(types::DescriptorFlags::MUTATE_DIRECTORY)
            || open_flags.contains(types::OpenFlags::CREATE)
            || open_flags.contains(types::OpenFlags::TRUNCATE);
        if wants_mutate && !desc.flags.contains(types::DescriptorFlags::MUTATE_DIRECTORY) {
            return Ok(Err(types::ErrorCode::ReadOnly));
        }
        let (rel, full, trailing_slash) =
            match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            };
        let existing = desc.backend.stat(full.clone(), rel.clone()).await;
        let (is_dir, fresh_empty) = match existing {
            Ok(info) => {
                if open_flags.contains(types::OpenFlags::EXCLUSIVE) {
                    return Ok(Err(types::ErrorCode::Exist));
                }
                let is_dir = matches!(info.type_, types::DescriptorType::Directory);
                if open_flags.contains(types::OpenFlags::DIRECTORY) && !is_dir {
                    return Ok(Err(types::ErrorCode::NotDirectory));
                }
                if trailing_slash && !is_dir {
                    return Ok(Err(types::ErrorCode::NotDirectory));
                }
                if is_dir
                    && (flags.contains(types::DescriptorFlags::WRITE)
                        || open_flags.contains(types::OpenFlags::TRUNCATE))
                {
                    return Ok(Err(types::ErrorCode::IsDirectory));
                }
                let mut fresh = false;
                if !is_dir && open_flags.contains(types::OpenFlags::TRUNCATE) {
                    if let Err(e) = desc.backend.write_file(full, rel.clone(), Vec::new()).await {
                        return Ok(Err(e));
                    }
                    fresh = true;
                }
                (is_dir, fresh)
            }
            Err(types::ErrorCode::NoEntry) => {
                if open_flags.contains(types::OpenFlags::DIRECTORY)
                    || !open_flags.contains(types::OpenFlags::CREATE)
                {
                    return Ok(Err(types::ErrorCode::NoEntry));
                }
                if trailing_slash {
                    return Ok(Err(types::ErrorCode::IsDirectory));
                }
                if let Err(e) = desc.backend.write_file(full, rel.clone(), Vec::new()).await {
                    return Ok(Err(e));
                }
                (false, true)
            }
            Err(e) => return Ok(Err(e)),
        };

        let child = FsDescriptor {
            backend: desc.backend,
            mount_root: desc.mount_root,
            rel_path: rel,
            is_dir,
            flags,
            fresh_empty: Arc::new(AtomicBool::new(fresh_empty)),
        };
        let res = accessor.with(|mut store| store.get().table.push(child))?;
        Ok(Ok(res))
    }

    async fn remove_directory_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        path: String,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_mutate_dir() {
            return Ok(Err(e));
        }
        let (rel, full, _) = match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        Ok(desc.backend.rmdir(full, rel).await)
    }

    async fn unlink_file_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        path: String,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_mutate_dir() {
            return Ok(Err(e));
        }
        let (rel, full, trailing_slash) =
            match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            };
        if trailing_slash {
            return Ok(Err(types::ErrorCode::NotDirectory));
        }
        Ok(desc.backend.unlink(full, rel).await)
    }

    async fn rename_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        old_path: String,
        new_fd: Resource<FsDescriptor>,
        new_path: String,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        let (src_desc, dst_desc) = accessor.with(|mut store| -> wasmtime::Result<_> {
            Ok((get_desc(store.get(), &fd)?, get_desc(store.get(), &new_fd)?))
        })?;
        if let Err(e) = src_desc.require_mutate_dir() {
            return Ok(Err(e));
        }
        if let Err(e) = dst_desc.require_mutate_dir() {
            return Ok(Err(e));
        }
        if src_desc.backend.identity() != dst_desc.backend.identity() {
            return Ok(Err(types::ErrorCode::CrossDevice));
        }
        let (old_rel, old_full, _) =
            match resolve_sandboxed(&src_desc.mount_root, &src_desc.rel_path, &old_path) {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            };
        let (new_rel, new_full, _) =
            match resolve_sandboxed(&dst_desc.mount_root, &dst_desc.rel_path, &new_path) {
                Ok(v) => v,
                Err(e) => return Ok(Err(e)),
            };
        Ok(src_desc
            .backend
            .rename(old_full, old_rel, new_full, new_rel)
            .await)
    }

    async fn link_at(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
        _old_path_flags: types::PathFlags,
        _old_path: String,
        _new_descriptor: Resource<FsDescriptor>,
        _new_path: String,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        Ok(Err(types::ErrorCode::Unsupported))
    }

    async fn readlink_at(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
        _path: String,
    ) -> wasmtime::Result<Result<String, types::ErrorCode>> {
        Ok(Err(types::ErrorCode::Unsupported))
    }

    async fn symlink_at(
        _accessor: &Accessor<ComponentState, Self>,
        _fd: Resource<FsDescriptor>,
        old_path: String,
        _new_path: String,
    ) -> wasmtime::Result<Result<(), types::ErrorCode>> {
        if old_path.starts_with('/') {
            return Ok(Err(types::ErrorCode::NotPermitted));
        }
        Ok(Err(types::ErrorCode::Unsupported))
    }

    async fn is_same_object(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        other: Resource<FsDescriptor>,
    ) -> wasmtime::Result<bool> {
        let (a, b) = accessor.with(|mut store| -> wasmtime::Result<_> {
            Ok((get_desc(store.get(), &fd)?, get_desc(store.get(), &other)?))
        })?;
        Ok(a.backend.identity() == b.backend.identity() && a.full_path() == b.full_path())
    }

    async fn metadata_hash(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
    ) -> wasmtime::Result<Result<types::MetadataHashValue, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        let full = desc.full_path();
        let rel = desc.rel_path.clone();
        match desc.backend.stat(full.clone(), rel).await {
            Ok(info) => Ok(Ok(compute_metadata_hash(desc.backend.identity(), &full, &info))),
            Err(e) => Ok(Err(e)),
        }
    }

    async fn metadata_hash_at(
        accessor: &Accessor<ComponentState, Self>,
        fd: Resource<FsDescriptor>,
        _path_flags: types::PathFlags,
        path: String,
    ) -> wasmtime::Result<Result<types::MetadataHashValue, types::ErrorCode>> {
        let desc = accessor.with(|mut store| get_desc(store.get(), &fd))?;
        if let Err(e) = desc.require_dir() {
            return Ok(Err(e));
        }
        let (rel, full, _) = match resolve_sandboxed(&desc.mount_root, &desc.rel_path, &path) {
            Ok(v) => v,
            Err(e) => return Ok(Err(e)),
        };
        match desc.backend.stat(full.clone(), rel).await {
            Ok(info) => Ok(Ok(compute_metadata_hash(desc.backend.identity(), &full, &info))),
            Err(e) => Ok(Err(e)),
        }
    }
}

/// Checks if a host path exists and is readable (helper for combining host
/// preopens with virtual mounts).
pub fn is_valid_host_dir(path: &Path) -> bool {
    path.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_sandboxed_enforces_mount_root() {
        let (rel, full, trailing) = resolve_sandboxed("/work", "", "a/b/../c.txt").unwrap();
        assert_eq!(rel, "a/c.txt");
        assert_eq!(full, "/work/a/c.txt");
        assert!(!trailing);

        let (rel, full, trailing) = resolve_sandboxed("/", "sub", "dir/").unwrap();
        assert_eq!(rel, "sub/dir");
        assert_eq!(full, "/sub/dir");
        assert!(trailing);

        assert!(matches!(
            resolve_sandboxed("/work", "", "/etc/passwd"),
            Err(types::ErrorCode::NotPermitted)
        ));
        assert!(matches!(
            resolve_sandboxed("/work", "sub", "../../escape"),
            Err(types::ErrorCode::NotPermitted)
        ));
        assert!(matches!(
            resolve_sandboxed("/work", "", ""),
            Err(types::ErrorCode::NoEntry)
        ));
    }

    #[test]
    fn resolve_guest_path_matches_longest_prefix_and_dot() {
        let mounts = vec![
            VfsMount {
                guest: ".".to_string(),
                root: "/workspace".to_string(),
                read_only: false,
            },
            VfsMount {
                guest: "/tmp".to_string(),
                root: "/tmp".to_string(),
                read_only: false,
            },
            VfsMount {
                guest: "/bin".to_string(),
                root: "/readonly/bin".to_string(),
                read_only: true,
            },
        ];

        assert_eq!(
            resolve_guest_path(&mounts, "src/main.zena"),
            Some(("/workspace/src/main.zena".to_string(), false))
        );
        assert_eq!(
            resolve_guest_path(&mounts, "/tmp/out.wasm"),
            Some(("/tmp/out.wasm".to_string(), false))
        );
        assert_eq!(
            resolve_guest_path(&mounts, "/bin/tool.wasm"),
            Some(("/readonly/bin/tool.wasm".to_string(), true))
        );
        // `/tmpfiles` does not match `/tmp` at a segment boundary.
        assert_eq!(resolve_guest_path(&mounts, "/tmpfiles/a"), None);
        // `..` escaping mount fails.
        assert_eq!(resolve_guest_path(&mounts, "../secret"), None);
    }

    #[tokio::test]
    async fn bridge_dispatches_and_closes_cleanly() {
        let bridge = VfsBridge::new(vec![VfsMount {
            guest: ".".to_string(),
            root: "/".to_string(),
            read_only: false,
        }]);
        let server_bridge = Arc::clone(&bridge);
        let server = tokio::spawn(async move {
            let rx = server_bridge.req_rx();
            let mut guard = rx.lock().await;
            while let Some(req) = guard.recv().await {
                match req.op {
                    VfsRequestOp::ReadFile(path) if path == "/hello.txt" => {
                        server_bridge.respond(req.id, VfsResponse::Bytes(b"hi".to_vec()));
                    }
                    _ => server_bridge
                        .respond(req.id, VfsResponse::Error(types::ErrorCode::NoEntry)),
                }
            }
        });

        assert_eq!(
            bridge.read_file("/hello.txt".to_string()).await.unwrap(),
            b"hi".to_vec()
        );
        assert!(matches!(
            bridge.read_file("/missing.txt".to_string()).await,
            Err(types::ErrorCode::NoEntry)
        ));

        bridge.close();
        server.await.unwrap();
        assert!(matches!(
            bridge.read_file("/hello.txt".to_string()).await,
            Err(types::ErrorCode::Io)
        ));
    }
}
