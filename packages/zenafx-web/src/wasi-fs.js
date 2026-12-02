/**
 * Pluggable async WASI 0.3 filesystem host (`wasi:filesystem/{preopens,types}@0.3.0`)
 * and pure-JS in-memory filesystem (`MemoryFileSystem`).
 *
 * Designed so the same WASI filesystem host works both with `MemoryFileSystem`
 * (standalone browser CLIs & tests) and with an async RPC backend (e.g. a Web
 * Worker proxying `wasi:filesystem` calls back to `shell.wasm`'s
 * `VirtualFilesystem` over `MessagePort`).
 *
 * Zero Node.js builtins.
 */

const textEncoder = new TextEncoder();

/** WASI 0.3 `wasi:filesystem/types.error-code` variant discriminants. */
export const FsError = Object.freeze({
  ACCESS: 0,
  ALREADY: 1,
  BAD_DESCRIPTOR: 2,
  BUSY: 3,
  DEADLOCK: 4,
  QUOTA: 5,
  EXIST: 6,
  FILE_TOO_LARGE: 7,
  ILLEGAL_BYTE_SEQUENCE: 8,
  IN_PROGRESS: 9,
  INTERRUPTED: 10,
  INVALID: 11,
  IO: 12,
  IS_DIRECTORY: 13,
  LOOP: 14,
  TOO_MANY_LINKS: 15,
  MESSAGE_SIZE: 16,
  NAME_TOO_LONG: 17,
  NO_DEVICE: 18,
  NO_ENTRY: 19,
  NO_LOCK: 20,
  INSUFFICIENT_MEMORY: 21,
  INSUFFICIENT_SPACE: 22,
  NOT_DIRECTORY: 23,
  NOT_EMPTY: 24,
  NOT_RECOVERABLE: 25,
  UNSUPPORTED: 26,
  NO_TTY: 27,
  NO_SUCH_DEVICE: 28,
  OVERFLOW: 29,
  NOT_PERMITTED: 30,
  PIPE: 31,
  READ_ONLY: 32,
  INVALID_SEEK: 33,
  TEXT_FILE_BUSY: 34,
  CROSS_DEVICE: 35,
  OTHER: 36,
});

/** WASI 0.3 `wasi:filesystem/types.descriptor-type` variant discriminants. */
export const DescriptorType = Object.freeze({
  BLOCK_DEVICE: 0,
  CHARACTER_DEVICE: 1,
  DIRECTORY: 2,
  FIFO: 3,
  SYMBOLIC_LINK: 4,
  REGULAR_FILE: 5,
  SOCKET: 6,
  OTHER: 7,
});

const OPEN_FLAG_CREATE = 1 << 0;
const OPEN_FLAG_DIRECTORY = 1 << 1;
const OPEN_FLAG_EXCLUSIVE = 1 << 2;
const OPEN_FLAG_TRUNCATE = 1 << 3;

const DESC_FLAG_READ = 1 << 0;
const DESC_FLAG_WRITE = 1 << 1;
const DESC_FLAG_MUTATE_DIRECTORY = 1 << 5;

/** Size of `wasi:filesystem/types.directory-entry` in canonical ABI bytes. */
const DIRECTORY_ENTRY_SIZE = 24;

/**
 * Error thrown by an `FsBackend` carrying a WASI `FsError` discriminant.
 */
export class WasiFsError extends Error {
  /** @type {number} */
  code;

  /**
   * @param {number} code
   * @param {string} [message]
   */
  constructor(code, message) {
    super(message ?? `WASI filesystem error ${code}`);
    this.code = code;
  }
}

/**
 * Normalize an absolute POSIX path (always starting with `/`, no trailing `/`
 * except root `/`).
 * @param {string} path
 */
export const normalizeAbsPath = (path) => {
  const parts = [];
  for (const seg of path.split('/')) {
    if (seg === '' || seg === '.') continue;
    if (seg === '..') {
      parts.pop();
    } else {
      parts.push(seg);
    }
  }
  return '/' + parts.join('/');
};

/**
 * Resolve a WASI relative `relPath` against a base directory `basePath`
 * confined to `rootPath`. Rejects leading `/` and any `..` step that would
 * escape `basePath`'s sandbox root with `FsError.NOT_PERMITTED`.
 *
 * @param {string} rootPath
 * @param {string} basePath
 * @param {string} relPath
 * @returns {string}
 */
export const resolveSandboxedPath = (rootPath, basePath, relPath) => {
  if (relPath.startsWith('/')) {
    throw new WasiFsError(
      FsError.NOT_PERMITTED,
      `Absolute path not permitted in WASI: ${relPath}`,
    );
  }
  if (relPath.includes('\0')) {
    throw new WasiFsError(FsError.INVALID, 'Path contains NUL byte');
  }
  const normRoot = normalizeAbsPath(rootPath);
  const normBase = normalizeAbsPath(basePath);
  const rootParts = normRoot === '/' ? [] : normRoot.slice(1).split('/');
  const baseParts = normBase === '/' ? [] : normBase.slice(1).split('/');
  const parts = baseParts.slice();

  for (const seg of relPath.split('/')) {
    if (seg === '' || seg === '.') continue;
    if (seg === '..') {
      if (parts.length <= rootParts.length) {
        throw new WasiFsError(
          FsError.NOT_PERMITTED,
          `Path escapes preopen root: ${relPath}`,
        );
      }
      parts.pop();
    } else {
      parts.push(seg);
    }
  }
  return '/' + parts.join('/');
};

const parentDir = (absPath) => {
  const idx = absPath.lastIndexOf('/');
  if (idx <= 0) return '/';
  return absPath.slice(0, idx);
};

const baseName = (absPath) => {
  const idx = absPath.lastIndexOf('/');
  return idx < 0 ? absPath : absPath.slice(idx + 1);
};

const descriptorTypeFromKind = (type) => {
  switch (type) {
    case 'directory':
      return DescriptorType.DIRECTORY;
    case 'file':
    case 'regular-file':
      return DescriptorType.REGULAR_FILE;
    case 'symlink':
    case 'symbolic-link':
      return DescriptorType.SYMBOLIC_LINK;
    default:
      return DescriptorType.REGULAR_FILE;
  }
};

const errorCodeFrom = (err) => {
  if (err instanceof WasiFsError) return err.code;
  if (err && typeof err.code === 'number') return err.code;
  return FsError.IO;
};

/**
 * Pure-JS in-memory POSIX filesystem implementing the async `FsBackend`
 * interface used by `WasiFilesystemHost`.
 */
export class MemoryFileSystem {
  /** @type {Set<string>} */
  #dirs = new Set(['/']);
  /** @type {Map<string, {bytes: Uint8Array, mtimeMs: number}>} */
  #files = new Map();
  /** @type {Map<string, number>} */
  #dirMtimes = new Map([['/', Date.now()]]);
  /** @type {Set<() => void>} */
  #listeners = new Set();

  /**
   * Create a `MemoryFileSystem` populated from an object or iterable of
   * `[path, string | Uint8Array]` entries. Parent directories are created
   * automatically.
   * @param {Record<string, string | Uint8Array> | Iterable<[string, string | Uint8Array]>} [entries]
   */
  constructor(entries) {
    if (entries) {
      const pairs =
        typeof entries[Symbol.iterator] === 'function'
          ? entries
          : Object.entries(entries);
      for (const [path, content] of pairs) {
        this.writeFileSync(path, content);
      }
    }
  }

  /**
   * Subscribe to filesystem mutations (writes, mkdir, unlink, rmdir, rename).
   * Returns an unsubscribe function.
   * @param {() => void} listener
   */
  onChange(listener) {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  }

  #notifyChange() {
    for (const listener of this.#listeners) {
      listener();
    }
  }

  /**
   * Return sorted file metadata entries for UI file browsers / downloads.
   * @returns {Array<{path: string, size: number, mtimeMs: number}>}
   */
  listFileEntries() {
    const out = [];
    for (const [path, rec] of this.#files) {
      out.push({path, size: rec.bytes.length, mtimeMs: rec.mtimeMs});
    }
    out.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
    return out;
  }

  /**
   * Ensure directory `path` and all of its ancestors exist.
   * @param {string} path
   */
  mkdirpSync(path) {
    const norm = normalizeAbsPath(path);
    if (norm === '/') return;
    const now = Date.now();
    const parts = norm.slice(1).split('/');
    let cur = '';
    for (const seg of parts) {
      cur += '/' + seg;
      if (this.#files.has(cur)) {
        throw new WasiFsError(FsError.NOT_DIRECTORY, `Not a directory: ${cur}`);
      }
      if (!this.#dirs.has(cur)) {
        this.#dirs.add(cur);
        this.#dirMtimes.set(cur, now);
      }
    }
  }

  /**
   * Synchronously write a file (creating parent directories as needed).
   * @param {string} path
   * @param {string | Uint8Array} content
   */
  writeFileSync(path, content) {
    const norm = normalizeAbsPath(path);
    if (norm === '/' || this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${norm}`);
    }
    this.mkdirpSync(parentDir(norm));
    const bytes =
      typeof content === 'string'
        ? textEncoder.encode(content)
        : new Uint8Array(content).slice();
    this.#files.set(norm, {bytes, mtimeMs: Date.now()});
    this.#notifyChange();
  }

  /**
   * Synchronously read a file's bytes (or return `null` if missing).
   * @param {string} path
   */
  readFileSync(path) {
    const rec = this.#files.get(normalizeAbsPath(path));
    return rec ? rec.bytes.slice() : null;
  }

  /**
   * Synchronously read a UTF-8 text file (or return `null` if missing).
   * @param {string} path
   */
  readTextSync(path) {
    const bytes = this.readFileSync(path);
    return bytes === null ? null : new TextDecoder().decode(bytes);
  }

  /** Return a sorted list of all file paths in the filesystem. */
  listFiles() {
    return [...this.#files.keys()].sort();
  }

  // ---- Async `FsBackend` methods ----

  async stat(path) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm)) {
      return {
        type: 'directory',
        size: 0,
        mtimeMs: this.#dirMtimes.get(norm) ?? 0,
      };
    }
    const file = this.#files.get(norm);
    if (file) {
      return {
        type: 'file',
        size: file.bytes.length,
        mtimeMs: file.mtimeMs,
      };
    }
    throw new WasiFsError(FsError.NO_ENTRY, `No such entry: ${norm}`);
  }

  async readDir(path) {
    const norm = normalizeAbsPath(path);
    if (this.#files.has(norm)) {
      throw new WasiFsError(FsError.NOT_DIRECTORY, `Not a directory: ${norm}`);
    }
    if (!this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.NO_ENTRY, `No such directory: ${norm}`);
    }
    const prefix = norm === '/' ? '/' : norm + '/';
    /** @type {Array<{name: string, type: 'file' | 'directory'}>} */
    const entries = [];
    for (const d of this.#dirs) {
      if (d === norm || !d.startsWith(prefix)) continue;
      const rest = d.slice(prefix.length);
      if (!rest.includes('/')) {
        entries.push({name: rest, type: 'directory'});
      }
    }
    for (const f of this.#files.keys()) {
      if (!f.startsWith(prefix)) continue;
      const rest = f.slice(prefix.length);
      if (!rest.includes('/')) {
        entries.push({name: rest, type: 'file'});
      }
    }
    entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    return entries;
  }

  async readFile(path) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${norm}`);
    }
    const rec = this.#files.get(norm);
    if (!rec) {
      throw new WasiFsError(FsError.NO_ENTRY, `No such file: ${norm}`);
    }
    return rec.bytes.slice();
  }

  async writeFile(path, bytes) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${norm}`);
    }
    const parent = parentDir(norm);
    if (!this.#dirs.has(parent)) {
      throw new WasiFsError(
        FsError.NO_ENTRY,
        `Parent directory missing: ${parent}`,
      );
    }
    this.#files.set(norm, {
      bytes: new Uint8Array(bytes).slice(),
      mtimeMs: Date.now(),
    });
    this.#notifyChange();
  }

  async writeAt(path, offset, bytes) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${norm}`);
    }
    const parent = parentDir(norm);
    if (!this.#dirs.has(parent)) {
      throw new WasiFsError(
        FsError.NO_ENTRY,
        `Parent directory missing: ${parent}`,
      );
    }
    const existing = this.#files.get(norm)?.bytes ?? new Uint8Array(0);
    const end = offset + bytes.length;
    const next = new Uint8Array(Math.max(existing.length, end));
    next.set(existing, 0);
    next.set(bytes, offset);
    this.#files.set(norm, {bytes: next, mtimeMs: Date.now()});
    this.#notifyChange();
  }

  async setSize(path, size) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${norm}`);
    }
    const rec = this.#files.get(norm);
    if (!rec) {
      throw new WasiFsError(FsError.NO_ENTRY, `No such file: ${norm}`);
    }
    const next = new Uint8Array(size);
    next.set(rec.bytes.subarray(0, Math.min(rec.bytes.length, size)), 0);
    this.#files.set(norm, {bytes: next, mtimeMs: Date.now()});
    this.#notifyChange();
  }

  async mkdir(path) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm) || this.#files.has(norm)) {
      throw new WasiFsError(FsError.EXIST, `Already exists: ${norm}`);
    }
    const parent = parentDir(norm);
    if (this.#files.has(parent)) {
      throw new WasiFsError(
        FsError.NOT_DIRECTORY,
        `Not a directory: ${parent}`,
      );
    }
    if (!this.#dirs.has(parent)) {
      throw new WasiFsError(
        FsError.NO_ENTRY,
        `Parent directory missing: ${parent}`,
      );
    }
    this.#dirs.add(norm);
    this.#dirMtimes.set(norm, Date.now());
    this.#notifyChange();
  }

  async unlink(path) {
    const norm = normalizeAbsPath(path);
    if (this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${norm}`);
    }
    if (!this.#files.delete(norm)) {
      throw new WasiFsError(FsError.NO_ENTRY, `No such file: ${norm}`);
    }
    this.#notifyChange();
  }

  async rmdir(path) {
    const norm = normalizeAbsPath(path);
    if (norm === '/') {
      throw new WasiFsError(FsError.BUSY, 'Cannot remove root directory');
    }
    if (this.#files.has(norm)) {
      throw new WasiFsError(FsError.NOT_DIRECTORY, `Not a directory: ${norm}`);
    }
    if (!this.#dirs.has(norm)) {
      throw new WasiFsError(FsError.NO_ENTRY, `No such directory: ${norm}`);
    }
    const prefix = norm + '/';
    for (const d of this.#dirs) {
      if (d.startsWith(prefix)) {
        throw new WasiFsError(
          FsError.NOT_EMPTY,
          `Directory not empty: ${norm}`,
        );
      }
    }
    for (const f of this.#files.keys()) {
      if (f.startsWith(prefix)) {
        throw new WasiFsError(
          FsError.NOT_EMPTY,
          `Directory not empty: ${norm}`,
        );
      }
    }
    this.#dirs.delete(norm);
    this.#dirMtimes.delete(norm);
    this.#notifyChange();
  }

  async rename(oldPath, newPath) {
    const from = normalizeAbsPath(oldPath);
    const to = normalizeAbsPath(newPath);
    if (from === to) return;
    if (from === '/' || to === '/') {
      throw new WasiFsError(FsError.BUSY, 'Cannot rename root directory');
    }
    const toParent = parentDir(to);
    if (!this.#dirs.has(toParent)) {
      throw new WasiFsError(
        FsError.NO_ENTRY,
        `Destination parent missing: ${toParent}`,
      );
    }
    if (this.#files.has(from)) {
      if (this.#dirs.has(to)) {
        throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${to}`);
      }
      const rec = this.#files.get(from);
      this.#files.delete(from);
      this.#files.set(to, rec);
      this.#notifyChange();
      return;
    }
    if (this.#dirs.has(from)) {
      if (this.#files.has(to)) {
        throw new WasiFsError(FsError.NOT_DIRECTORY, `Not a directory: ${to}`);
      }
      if (to.startsWith(from + '/')) {
        throw new WasiFsError(
          FsError.INVALID,
          `Cannot move directory into itself: ${from} -> ${to}`,
        );
      }
      const prefix = from + '/';
      const movedDirs = [];
      for (const d of this.#dirs) {
        if (d === from || d.startsWith(prefix)) {
          movedDirs.push(d);
        }
      }
      const movedFiles = [];
      for (const [f, rec] of this.#files) {
        if (f.startsWith(prefix)) {
          movedFiles.push([f, rec]);
        }
      }
      for (const d of movedDirs) {
        const mtime = this.#dirMtimes.get(d) ?? Date.now();
        this.#dirs.delete(d);
        this.#dirMtimes.delete(d);
        const dest = to + d.slice(from.length);
        this.#dirs.add(dest);
        this.#dirMtimes.set(dest, mtime);
      }
      for (const [f, rec] of movedFiles) {
        this.#files.delete(f);
        this.#files.set(to + f.slice(from.length), rec);
      }
      this.#notifyChange();
      return;
    }
    throw new WasiFsError(FsError.NO_ENTRY, `No such entry: ${from}`);
  }
}

// ----------------------------------------------------------------------------
// Canonical ABI writers for `wasi:filesystem/types@0.3.0`
// ----------------------------------------------------------------------------

/**
 * Write `wasi:filesystem/types.error-code` (size 16, align 4) at `ptr`.
 * @param {DataView} view
 * @param {number} ptr
 * @param {number} code
 */
export const writeFsErrorCode = (view, ptr, code) => {
  const p = ptr >>> 0;
  view.setUint8(p, code & 0xff);
  // Zero padding / `other(none)` payload slots.
  view.setUint32(p + 4, 0, true);
  view.setUint32(p + 8, 0, true);
  view.setUint32(p + 12, 0, true);
};

/**
 * Write `result<_, error-code>` (size 20, align 4) at `ptr`.
 * @param {WebAssembly.Memory} mem
 * @param {number} ptr
 * @param {number | null} errorCode `null` for `ok`, otherwise `FsError.*`
 */
const writeUnitFsResult = (mem, ptr, errorCode) => {
  const view = new DataView(mem.buffer);
  const p = ptr >>> 0;
  if (errorCode === null) {
    view.setUint8(p, 0);
  } else {
    view.setUint8(p, 1);
    writeFsErrorCode(view, p + 4, errorCode);
  }
};

/**
 * Write `result<descriptor, error-code>` (size 20, align 4) at `ptr`.
 * @param {WebAssembly.Memory} mem
 * @param {number} ptr
 * @param {number | null} handle
 * @param {number | null} errorCode
 */
const writeDescriptorFsResult = (mem, ptr, handle, errorCode) => {
  const view = new DataView(mem.buffer);
  const p = ptr >>> 0;
  if (errorCode === null) {
    view.setUint8(p, 0);
    view.setUint32(p + 4, handle >>> 0, true);
  } else {
    view.setUint8(p, 1);
    writeFsErrorCode(view, p + 4, errorCode);
  }
};

/**
 * Write `option<instant>` (size 24, align 8) at `ptr`.
 * @param {DataView} view
 * @param {number} ptr
 * @param {number | undefined} mtimeMs
 */
const writeOptInstant = (view, ptr, mtimeMs) => {
  const p = ptr >>> 0;
  if (mtimeMs === undefined || mtimeMs === null) {
    view.setUint8(p, 0);
    return;
  }
  view.setUint8(p, 1);
  const secs = BigInt(Math.floor(mtimeMs / 1000));
  const nanos = Math.floor((mtimeMs - Math.floor(mtimeMs / 1000) * 1000) * 1e6);
  view.setBigInt64(p + 8, secs, true);
  view.setUint32(p + 16, Math.max(0, Math.min(999_999_999, nanos)), true);
};

/**
 * Write `wasi:filesystem/types.descriptor-stat` (size 104, align 8) at `ptr`.
 * @param {DataView} view
 * @param {number} ptr
 * @param {{type: string, size?: number, mtimeMs?: number}} st
 */
const writeDescriptorStat = (view, ptr, st) => {
  const p = ptr >>> 0;
  // +0: descriptor-type (16 bytes)
  view.setUint8(p, descriptorTypeFromKind(st.type));
  view.setUint32(p + 4, 0, true);
  view.setUint32(p + 8, 0, true);
  view.setUint32(p + 12, 0, true);
  // +16: link-count (u64)
  view.setBigUint64(p + 16, 1n, true);
  // +24: size (u64)
  view.setBigUint64(p + 24, BigInt(st.size ?? 0), true);
  // +32, +56, +80: access, modification, status-change `option<instant>`
  writeOptInstant(view, p + 32, st.mtimeMs);
  writeOptInstant(view, p + 56, st.mtimeMs);
  writeOptInstant(view, p + 80, st.mtimeMs);
};

/**
 * Write `result<descriptor-stat, error-code>` (size 112, align 8) at `ptr`.
 * @param {WebAssembly.Memory} mem
 * @param {number} ptr
 * @param {{type: string, size?: number, mtimeMs?: number} | null} stat
 * @param {number | null} errorCode
 */
const writeStatFsResult = (mem, ptr, stat, errorCode) => {
  const view = new DataView(mem.buffer);
  const p = ptr >>> 0;
  if (errorCode === null && stat !== null) {
    view.setUint8(p, 0);
    writeDescriptorStat(view, p + 8, stat);
  } else {
    view.setUint8(p, 1);
    writeFsErrorCode(view, p + 8, errorCode ?? FsError.IO);
  }
};

/**
 * Write `wasi:filesystem/types.directory-entry` (size 24, align 4) at `ptr`.
 * @param {WebAssembly.Memory} mem
 * @param {any} realloc
 * @param {number} ptr
 * @param {{name: string, type: string}} entry
 */
const writeDirectoryEntry = (mem, realloc, ptr, entry) => {
  const encoded = textEncoder.encode(entry.name);
  let namePtr = 0;
  if (encoded.length > 0) {
    namePtr = realloc(0, 0, 1, encoded.length) >>> 0;
    new Uint8Array(mem.buffer, namePtr, encoded.length).set(encoded);
  }
  const view = new DataView(mem.buffer);
  const p = ptr >>> 0;
  view.setUint8(p, descriptorTypeFromKind(entry.type));
  view.setUint32(p + 4, 0, true);
  view.setUint32(p + 8, 0, true);
  view.setUint32(p + 12, 0, true);
  view.setUint32(p + 16, namePtr, true);
  view.setUint32(p + 20, encoded.length, true);
};

const concatChunks = (chunks) => {
  let total = 0;
  for (const c of chunks) total += c.length;
  const out = new Uint8Array(total);
  let offset = 0;
  for (const c of chunks) {
    out.set(c, offset);
    offset += c.length;
  }
  return out;
};

/**
 * WASI 0.3 filesystem host binding `wasi:filesystem/preopens@0.3.0` and
 * `wasi:filesystem/types@0.3.0` to a `CmAsyncRuntime` and an async `FsBackend`.
 */
export class WasiFilesystemHost {
  /** @type {import('./cm-async.js').CmAsyncRuntime} */
  #cm;
  /** @type {Array<{guestPath: string, rootPath: string, backend: any, readOnly: boolean, handle: number}>} */
  #preopens = [];

  /**
   * @param {import('./cm-async.js').CmAsyncRuntime} cm
   * @param {Array<{guestPath: string, rootPath?: string, backend: any, readOnly?: boolean}>} mounts
   */
  constructor(cm, mounts = []) {
    this.#cm = cm;
    for (const mount of mounts) {
      const rootPath = normalizeAbsPath(mount.rootPath ?? '/');
      const readOnly = Boolean(mount.readOnly);
      const flags = readOnly
        ? DESC_FLAG_READ
        : DESC_FLAG_READ | DESC_FLAG_WRITE | DESC_FLAG_MUTATE_DIRECTORY;
      const handle = this.#cm.registerResource('descriptor', {
        backend: mount.backend,
        rootPath,
        path: rootPath,
        isDir: true,
        readOnly,
        flags,
        truncatedOnOpen: false,
      });
      this.#preopens.push({
        guestPath: mount.guestPath,
        rootPath,
        backend: mount.backend,
        readOnly,
        handle,
      });
    }
  }

  #getDesc(handle) {
    return this.#cm.getResource(handle >>> 0, 'descriptor');
  }

  /**
   * Resolve a guest path (e.g. `/host-bin/prompts.wasm`, `/stdlib`, or
   * relative `./hello.wasm`) against this host's preopened mounts.
   * Picks the longest matching mount prefix.
   *
   * @param {string} guestPath
   * @returns {{backend: any, path: string, rootPath: string, readOnly: boolean} | null}
   */
  resolveGuestPath(guestPath) {
    if (this.#preopens.length === 0) return null;
    const isAbs = guestPath.startsWith('/');
    if (!isAbs) {
      const dot = this.#preopens.find(
        (p) => p.guestPath === '.' || p.guestPath === './',
      );
      if (!dot) return null;
      const resolved = resolveSandboxedPath(
        dot.rootPath,
        dot.rootPath,
        guestPath,
      );
      return {
        backend: dot.backend,
        path: resolved,
        rootPath: dot.rootPath,
        readOnly: dot.readOnly,
      };
    }

    const normGuest = normalizeAbsPath(guestPath);
    let best = null;
    let bestLen = -1;
    for (const p of this.#preopens) {
      if (!p.guestPath.startsWith('/')) continue;
      const mp = normalizeAbsPath(p.guestPath);
      if (mp === '/') {
        if (bestLen < 1) {
          best = p;
          bestLen = 1;
        }
      } else if (normGuest === mp || normGuest.startsWith(mp + '/')) {
        if (mp.length > bestLen) {
          best = p;
          bestLen = mp.length;
        }
      }
    }
    if (!best) return null;
    const mp = normalizeAbsPath(best.guestPath);
    const rel =
      mp === '/'
        ? normGuest.slice(1)
        : normGuest.length === mp.length
          ? ''
          : normGuest.slice(mp.length + 1);
    const resolved = rel
      ? resolveSandboxedPath(best.rootPath, best.rootPath, rel)
      : best.rootPath;
    return {
      backend: best.backend,
      path: resolved,
      rootPath: best.rootPath,
      readOnly: best.readOnly,
    };
  }

  /**
   * Read a file's raw bytes from a guest path across this host's preopens.
   * @param {string} guestPath
   * @returns {Promise<Uint8Array>}
   */
  async readFileByGuestPath(guestPath) {
    const resolved = this.resolveGuestPath(guestPath);
    if (!resolved) {
      throw new WasiFsError(
        FsError.NO_ENTRY,
        `No preopen matches ${guestPath}`,
      );
    }
    return resolved.backend.readFile(resolved.path);
  }

  /** Return shallow descriptors of all preopen mounts on this host. */
  get mounts() {
    return this.#preopens.map((p) => ({
      guestPath: p.guestPath,
      rootPath: p.rootPath,
      backend: p.backend,
      readOnly: p.readOnly,
    }));
  }

  /**
   * Build the `wasi:filesystem/preopens@0.3.0` import map.
   */
  preopensImports() {
    return {
      'get-directories': (retptr) => {
        const count = this.#preopens.length;
        let listPtr = 0;
        if (count > 0) {
          // tuple<descriptor, string>: size 12, align 4 (`+0: u32`, `+4: ptr`, `+8: len`)
          listPtr = this.#cm.allocBytes(count * 12, 4);
          for (let i = 0; i < count; i++) {
            const p = this.#preopens[i];
            const {ptr: namePtr, len: nameLen} = this.#cm.writeString(
              p.guestPath,
            );
            const view = new DataView(this.#cm.memory.buffer);
            const base = listPtr + i * 12;
            view.setUint32(base, p.handle >>> 0, true);
            view.setUint32(base + 4, namePtr, true);
            view.setUint32(base + 8, nameLen, true);
          }
        }
        const view = new DataView(this.#cm.memory.buffer);
        view.setUint32(retptr >>> 0, listPtr, true);
        view.setUint32((retptr >>> 0) + 4, count, true);
      },
    };
  }

  /**
   * Build the `wasi:filesystem/types@0.3.0` import map.
   */
  typesImports() {
    const cm = this.#cm;

    return {
      '[method]descriptor.open-at': (paramsPtr, resultsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const selfHandle = view.getUint32(p, true);
        const _pathFlags = view.getUint8(p + 4);
        const pathPtr = view.getUint32(p + 8, true);
        const pathLen = view.getUint32(p + 12, true);
        const openFlags = view.getUint8(p + 16);
        const descFlags = view.getUint8(p + 17);
        const relPath = cm.readString(pathPtr, pathLen);

        const promise = (async () => {
          const base = this.#getDesc(selfHandle);
          if (!base) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          if (!base.isDir) throw new WasiFsError(FsError.NOT_DIRECTORY);

          const wantsMutate =
            (openFlags & (OPEN_FLAG_CREATE | OPEN_FLAG_TRUNCATE)) !== 0 ||
            (descFlags & DESC_FLAG_WRITE) !== 0;
          if (wantsMutate && base.readOnly) {
            throw new WasiFsError(FsError.READ_ONLY);
          }

          const target = resolveSandboxedPath(
            base.rootPath,
            base.path,
            relPath,
          );
          let st = null;
          try {
            st = await base.backend.stat(target);
          } catch (err) {
            if (errorCodeFrom(err) !== FsError.NO_ENTRY) throw err;
          }

          const wantCreate = (openFlags & OPEN_FLAG_CREATE) !== 0;
          const wantDir = (openFlags & OPEN_FLAG_DIRECTORY) !== 0;
          const wantExcl = (openFlags & OPEN_FLAG_EXCLUSIVE) !== 0;
          const wantTrunc = (openFlags & OPEN_FLAG_TRUNCATE) !== 0;

          if (st !== null) {
            if (wantCreate && wantExcl) {
              throw new WasiFsError(FsError.EXIST);
            }
            if (wantDir && st.type !== 'directory') {
              throw new WasiFsError(FsError.NOT_DIRECTORY);
            }
            if (
              st.type === 'directory' &&
              (wantTrunc || (descFlags & DESC_FLAG_WRITE) !== 0)
            ) {
              throw new WasiFsError(FsError.IS_DIRECTORY);
            }
            if (wantTrunc && st.type !== 'directory') {
              await base.backend.writeFile(target, new Uint8Array(0));
            }
            return cm.registerResource('descriptor', {
              backend: base.backend,
              rootPath: base.rootPath,
              path: target,
              isDir: st.type === 'directory',
              readOnly:
                base.readOnly ||
                (st.type === 'directory'
                  ? (descFlags & DESC_FLAG_MUTATE_DIRECTORY) === 0
                  : (descFlags & DESC_FLAG_WRITE) === 0),
              flags: descFlags,
              truncatedOnOpen: wantTrunc,
            });
          }

          if (!wantCreate) {
            throw new WasiFsError(FsError.NO_ENTRY);
          }
          if (wantDir) {
            throw new WasiFsError(FsError.NO_ENTRY);
          }
          await base.backend.writeFile(target, new Uint8Array(0));
          return cm.registerResource('descriptor', {
            backend: base.backend,
            rootPath: base.rootPath,
            path: target,
            isDir: false,
            readOnly: base.readOnly || (descFlags & DESC_FLAG_WRITE) === 0,
            flags: descFlags,
            truncatedOnOpen: true,
          });
        })();

        return cm.startSubtask(promise, (ok, val) => {
          if (ok) {
            writeDescriptorFsResult(cm.memory, resultsPtr, val, null);
          } else {
            writeDescriptorFsResult(
              cm.memory,
              resultsPtr,
              null,
              errorCodeFrom(val),
            );
          }
        });
      },

      '[method]descriptor.stat': (selfHandle, resultsPtr) => {
        const promise = (async () => {
          const desc = this.#getDesc(selfHandle);
          if (!desc) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          return await desc.backend.stat(desc.path);
        })();
        return cm.startSubtask(promise, (ok, val) => {
          if (ok) {
            writeStatFsResult(cm.memory, resultsPtr, val, null);
          } else {
            writeStatFsResult(cm.memory, resultsPtr, null, errorCodeFrom(val));
          }
        });
      },

      '[method]descriptor.stat-at': (
        selfHandle,
        _pathFlags,
        pathPtr,
        pathLen,
        resultsPtr,
      ) => {
        const relPath = cm.readString(pathPtr, pathLen);
        const promise = (async () => {
          const base = this.#getDesc(selfHandle);
          if (!base) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          if (!base.isDir) throw new WasiFsError(FsError.NOT_DIRECTORY);
          const target = resolveSandboxedPath(
            base.rootPath,
            base.path,
            relPath,
          );
          return await base.backend.stat(target);
        })();
        return cm.startSubtask(promise, (ok, val) => {
          if (ok) {
            writeStatFsResult(cm.memory, resultsPtr, val, null);
          } else {
            writeStatFsResult(cm.memory, resultsPtr, null, errorCodeFrom(val));
          }
        });
      },

      '[method]descriptor.get-type': (selfHandle, resultsPtr) => {
        const promise = (async () => {
          const desc = this.#getDesc(selfHandle);
          if (!desc) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          const st = await desc.backend.stat(desc.path);
          return descriptorTypeFromKind(st.type);
        })();
        return cm.startSubtask(promise, (ok, val) => {
          const view = new DataView(cm.memory.buffer);
          const p = resultsPtr >>> 0;
          if (ok) {
            view.setUint8(p, 0);
            view.setUint8(p + 4, val & 0xff);
            view.setUint32(p + 8, 0, true);
            view.setUint32(p + 12, 0, true);
            view.setUint32(p + 16, 0, true);
          } else {
            view.setUint8(p, 1);
            writeFsErrorCode(view, p + 4, errorCodeFrom(val));
          }
        });
      },

      '[method]descriptor.get-flags': (selfHandle, resultsPtr) => {
        const promise = (async () => {
          const desc = this.#getDesc(selfHandle);
          if (!desc) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          return desc.flags;
        })();
        return cm.startSubtask(promise, (ok, val) => {
          const view = new DataView(cm.memory.buffer);
          const p = resultsPtr >>> 0;
          if (ok) {
            view.setUint8(p, 0);
            view.setUint8(p + 4, val & 0xff);
          } else {
            view.setUint8(p, 1);
            writeFsErrorCode(view, p + 4, errorCodeFrom(val));
          }
        });
      },

      '[method]descriptor.read-via-stream': (selfHandle, offsetBig, retptr) => {
        const offset = Number(offsetBig);
        const streamHandle = cm.createHostByteReadableStream();
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr, err) => {
          writeUnitFsResult(mem, ptr, err);
        });

        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, streamHandle >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, futureHandle >>> 0, true);

        const desc = this.#getDesc(selfHandle);
        if (!desc) {
          cm.closeHostByteStream(streamHandle);
          cm.resolveHostFuture(futureHandle, FsError.BAD_DESCRIPTOR);
          return;
        }

        Promise.resolve()
          .then(() => desc.backend.readFile(desc.path))
          .then(
            (bytes) => {
              if (cm.isDisposed || cm.isFinished) return;
              const slice =
                offset >= bytes.length
                  ? new Uint8Array(0)
                  : bytes.subarray(Math.max(0, offset));
              if (slice.length > 0) {
                cm.pushHostByteStream(streamHandle, slice);
              }
              cm.closeHostByteStream(streamHandle);
              cm.resolveHostFuture(futureHandle, null);
            },
            (err) => {
              if (cm.isDisposed || cm.isFinished) return;
              cm.closeHostByteStream(streamHandle);
              cm.resolveHostFuture(futureHandle, errorCodeFrom(err));
            },
          );
      },

      '[method]descriptor.write-via-stream': (
        selfHandle,
        dataStreamHandle,
        offsetBig,
      ) => {
        const offset = Number(offsetBig);
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr, err) => {
          writeUnitFsResult(mem, ptr, err);
        });

        const desc = this.#getDesc(selfHandle);
        /** @type {Uint8Array[]} */
        const chunks = [];
        cm.attachGuestByteStreamConsumer(
          dataStreamHandle,
          (bytes) => {
            chunks.push(bytes);
          },
          () => {
            if (cm.isDisposed || cm.isFinished) return;
            if (!desc) {
              cm.resolveHostFuture(futureHandle, FsError.BAD_DESCRIPTOR);
              return;
            }
            if (desc.readOnly) {
              cm.resolveHostFuture(futureHandle, FsError.READ_ONLY);
              return;
            }
            const data = concatChunks(chunks);
            const writePromise = (async () => {
              if (offset === 0 && desc.truncatedOnOpen) {
                await desc.backend.writeFile(desc.path, data);
                desc.truncatedOnOpen = false;
              } else if (typeof desc.backend.writeAt === 'function') {
                await desc.backend.writeAt(desc.path, offset, data);
              } else {
                let existing = new Uint8Array(0);
                try {
                  existing = await desc.backend.readFile(desc.path);
                } catch (err) {
                  if (errorCodeFrom(err) !== FsError.NO_ENTRY) throw err;
                }
                const end = offset + data.length;
                const next = new Uint8Array(Math.max(existing.length, end));
                next.set(existing, 0);
                next.set(data, offset);
                await desc.backend.writeFile(desc.path, next);
              }
            })();

            writePromise.then(
              () => {
                if (!cm.isDisposed && !cm.isFinished) {
                  cm.resolveHostFuture(futureHandle, null);
                }
              },
              (err) => {
                if (!cm.isDisposed && !cm.isFinished) {
                  cm.resolveHostFuture(futureHandle, errorCodeFrom(err));
                }
              },
            );
          },
        );

        return futureHandle;
      },

      '[method]descriptor.append-via-stream': (
        selfHandle,
        dataStreamHandle,
      ) => {
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr, err) => {
          writeUnitFsResult(mem, ptr, err);
        });
        const desc = this.#getDesc(selfHandle);
        /** @type {Uint8Array[]} */
        const chunks = [];
        cm.attachGuestByteStreamConsumer(
          dataStreamHandle,
          (bytes) => {
            chunks.push(bytes);
          },
          () => {
            if (cm.isDisposed || cm.isFinished) return;
            if (!desc) {
              cm.resolveHostFuture(futureHandle, FsError.BAD_DESCRIPTOR);
              return;
            }
            if (desc.readOnly) {
              cm.resolveHostFuture(futureHandle, FsError.READ_ONLY);
              return;
            }
            const data = concatChunks(chunks);
            (async () => {
              let existing = new Uint8Array(0);
              try {
                existing = await desc.backend.readFile(desc.path);
              } catch (err) {
                if (errorCodeFrom(err) !== FsError.NO_ENTRY) throw err;
              }
              const next = new Uint8Array(existing.length + data.length);
              next.set(existing, 0);
              next.set(data, existing.length);
              await desc.backend.writeFile(desc.path, next);
            })().then(
              () => {
                if (!cm.isDisposed && !cm.isFinished) {
                  cm.resolveHostFuture(futureHandle, null);
                }
              },
              (err) => {
                if (!cm.isDisposed && !cm.isFinished) {
                  cm.resolveHostFuture(futureHandle, errorCodeFrom(err));
                }
              },
            );
          },
        );
        return futureHandle;
      },

      '[method]descriptor.read-directory': (selfHandle, retptr) => {
        const streamHandle = cm.createHostTypedReadableStream(
          DIRECTORY_ENTRY_SIZE,
          writeDirectoryEntry,
        );
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr, err) => {
          writeUnitFsResult(mem, ptr, err);
        });

        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, streamHandle >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, futureHandle >>> 0, true);

        const desc = this.#getDesc(selfHandle);
        if (!desc) {
          cm.closeHostTypedStream(streamHandle);
          cm.resolveHostFuture(futureHandle, FsError.BAD_DESCRIPTOR);
          return;
        }

        Promise.resolve()
          .then(() => desc.backend.readDir(desc.path))
          .then(
            (entries) => {
              if (cm.isDisposed || cm.isFinished) return;
              for (const entry of entries) {
                cm.pushHostTypedStream(streamHandle, entry);
              }
              cm.closeHostTypedStream(streamHandle);
              cm.resolveHostFuture(futureHandle, null);
            },
            (err) => {
              if (cm.isDisposed || cm.isFinished) return;
              cm.closeHostTypedStream(streamHandle);
              cm.resolveHostFuture(futureHandle, errorCodeFrom(err));
            },
          );
      },

      '[method]descriptor.create-directory-at': (
        selfHandle,
        pathPtr,
        pathLen,
        resultsPtr,
      ) => {
        const relPath = cm.readString(pathPtr, pathLen);
        const promise = (async () => {
          const base = this.#getDesc(selfHandle);
          if (!base) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          if (!base.isDir) throw new WasiFsError(FsError.NOT_DIRECTORY);
          if (base.readOnly) throw new WasiFsError(FsError.READ_ONLY);
          const target = resolveSandboxedPath(
            base.rootPath,
            base.path,
            relPath,
          );
          await base.backend.mkdir(target);
        })();
        return cm.startSubtask(promise, (ok, err) => {
          writeUnitFsResult(
            cm.memory,
            resultsPtr,
            ok ? null : errorCodeFrom(err),
          );
        });
      },

      '[method]descriptor.unlink-file-at': (
        selfHandle,
        pathPtr,
        pathLen,
        resultsPtr,
      ) => {
        const relPath = cm.readString(pathPtr, pathLen);
        const promise = (async () => {
          const base = this.#getDesc(selfHandle);
          if (!base) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          if (!base.isDir) throw new WasiFsError(FsError.NOT_DIRECTORY);
          if (base.readOnly) throw new WasiFsError(FsError.READ_ONLY);
          const target = resolveSandboxedPath(
            base.rootPath,
            base.path,
            relPath,
          );
          await base.backend.unlink(target);
        })();
        return cm.startSubtask(promise, (ok, err) => {
          writeUnitFsResult(
            cm.memory,
            resultsPtr,
            ok ? null : errorCodeFrom(err),
          );
        });
      },

      '[method]descriptor.remove-directory-at': (
        selfHandle,
        pathPtr,
        pathLen,
        resultsPtr,
      ) => {
        const relPath = cm.readString(pathPtr, pathLen);
        const promise = (async () => {
          const base = this.#getDesc(selfHandle);
          if (!base) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          if (!base.isDir) throw new WasiFsError(FsError.NOT_DIRECTORY);
          if (base.readOnly) throw new WasiFsError(FsError.READ_ONLY);
          const target = resolveSandboxedPath(
            base.rootPath,
            base.path,
            relPath,
          );
          await base.backend.rmdir(target);
        })();
        return cm.startSubtask(promise, (ok, err) => {
          writeUnitFsResult(
            cm.memory,
            resultsPtr,
            ok ? null : errorCodeFrom(err),
          );
        });
      },

      '[method]descriptor.rename-at': (paramsPtr, resultsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const selfHandle = view.getUint32(p, true);
        const oldPathPtr = view.getUint32(p + 4, true);
        const oldPathLen = view.getUint32(p + 8, true);
        const newDescHandle = view.getUint32(p + 12, true);
        const newPathPtr = view.getUint32(p + 16, true);
        const newPathLen = view.getUint32(p + 20, true);
        const oldRel = cm.readString(oldPathPtr, oldPathLen);
        const newRel = cm.readString(newPathPtr, newPathLen);

        const promise = (async () => {
          const oldBase = this.#getDesc(selfHandle);
          const newBase = this.#getDesc(newDescHandle);
          if (!oldBase || !newBase) {
            throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          }
          if (!oldBase.isDir || !newBase.isDir) {
            throw new WasiFsError(FsError.NOT_DIRECTORY);
          }
          if (oldBase.readOnly || newBase.readOnly) {
            throw new WasiFsError(FsError.READ_ONLY);
          }
          if (oldBase.backend !== newBase.backend) {
            throw new WasiFsError(FsError.CROSS_DEVICE);
          }
          const from = resolveSandboxedPath(
            oldBase.rootPath,
            oldBase.path,
            oldRel,
          );
          const to = resolveSandboxedPath(
            newBase.rootPath,
            newBase.path,
            newRel,
          );
          await oldBase.backend.rename(from, to);
        })();
        return cm.startSubtask(promise, (ok, err) => {
          writeUnitFsResult(
            cm.memory,
            resultsPtr,
            ok ? null : errorCodeFrom(err),
          );
        });
      },

      '[method]descriptor.set-size': (selfHandle, sizeBig, resultsPtr) => {
        const size = Number(sizeBig);
        const promise = (async () => {
          const desc = this.#getDesc(selfHandle);
          if (!desc) throw new WasiFsError(FsError.BAD_DESCRIPTOR);
          if (desc.readOnly) throw new WasiFsError(FsError.READ_ONLY);
          if (typeof desc.backend.setSize === 'function') {
            await desc.backend.setSize(desc.path, size);
          } else {
            const existing = await desc.backend.readFile(desc.path);
            const next = new Uint8Array(size);
            next.set(existing.subarray(0, Math.min(existing.length, size)), 0);
            await desc.backend.writeFile(desc.path, next);
          }
        })();
        return cm.startSubtask(promise, (ok, err) => {
          writeUnitFsResult(
            cm.memory,
            resultsPtr,
            ok ? null : errorCodeFrom(err),
          );
        });
      },

      '[method]descriptor.sync': (_selfHandle, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          writeUnitFsResult(cm.memory, resultsPtr, null);
        }),

      '[method]descriptor.sync-data': (_selfHandle, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          writeUnitFsResult(cm.memory, resultsPtr, null);
        }),
    };
  }
}

export {baseName, parentDir};
