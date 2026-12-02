/**
 * Browser File System Access API (`FileSystemDirectoryHandle`) adapter and
 * live hot-swappable `DynamicFsBackend` for `WasiFilesystemHost`.
 *
 * Allows mounting a real folder from the user's computer (via
 * `window.showDirectoryPicker()`) directly into `shell.wasm` at `/local` with
 * live async read/write access from both shell builtins and Web Worker Wasm
 * CLIs — with zero Node.js builtins.
 */

import {FsError, WasiFsError, normalizeAbsPath} from './wasi-fs.js';

const mapDomError = (err, path) => {
  if (err instanceof WasiFsError) return err;
  const name = err && typeof err === 'object' ? err.name : '';
  const msg = err instanceof Error ? err.message : String(err);
  switch (name) {
    case 'NotFoundError':
      return new WasiFsError(FsError.NO_ENTRY, `${path}: ${msg}`);
    case 'TypeMismatchError':
      return new WasiFsError(FsError.NOT_DIRECTORY, `${path}: ${msg}`);
    case 'NotAllowedError':
    case 'SecurityError':
      return new WasiFsError(FsError.ACCESS, `${path}: ${msg}`);
    case 'InvalidModificationError':
      return new WasiFsError(FsError.NOT_EMPTY, `${path}: ${msg}`);
    case 'NoModificationAllowedError':
      return new WasiFsError(FsError.READ_ONLY, `${path}: ${msg}`);
    case 'QuotaExceededError':
      return new WasiFsError(FsError.INSUFFICIENT_SPACE, `${path}: ${msg}`);
    default:
      return new WasiFsError(FsError.IO, `${path}: ${msg}`);
  }
};

/**
 * Async `FsBackend` backed by a browser `FileSystemDirectoryHandle`
 * (obtained from `window.showDirectoryPicker()`).
 */
export class FileSystemAccessBackend {
  #rootHandle;
  #mountRoot;
  #readOnly;
  /** @type {Set<() => void>} */
  #listeners = new Set();

  /**
   * @param {any} rootHandle A `FileSystemDirectoryHandle`
   * @param {{mountRoot?: string, readOnly?: boolean}} [options]
   */
  constructor(rootHandle, options = {}) {
    this.#rootHandle = rootHandle;
    this.#mountRoot = normalizeAbsPath(options.mountRoot ?? '/local');
    this.#readOnly = Boolean(options.readOnly);
  }

  get name() {
    return this.#rootHandle?.name ?? '';
  }

  get mountRoot() {
    return this.#mountRoot;
  }

  onChange(listener) {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  }

  #notifyChange() {
    for (const l of this.#listeners) l();
  }

  /**
   * Strip `mountRoot` from an absolute path and split into relative segments.
   * @param {string} absPath
   * @returns {string[]}
   */
  #segmentsFor(absPath) {
    const norm = normalizeAbsPath(absPath);
    if (this.#mountRoot === '/') {
      return norm === '/' ? [] : norm.slice(1).split('/');
    }
    if (norm === this.#mountRoot) return [];
    if (norm.startsWith(this.#mountRoot + '/')) {
      return norm.slice(this.#mountRoot.length + 1).split('/');
    }
    throw new WasiFsError(
      FsError.NO_ENTRY,
      `Path outside mount root ${this.#mountRoot}: ${norm}`,
    );
  }

  /**
   * Walk directory segments starting at `#rootHandle`.
   * @param {string[]} dirSegments
   */
  async #getDir(dirSegments, pathForErr) {
    let dir = this.#rootHandle;
    for (const seg of dirSegments) {
      try {
        dir = await dir.getDirectoryHandle(seg, {create: false});
      } catch (err) {
        throw mapDomError(err, pathForErr);
      }
    }
    return dir;
  }

  /**
   * Look up either a directory or file handle at `segments`.
   * @param {string[]} segments
   * @param {string} pathForErr
   * @returns {Promise<{kind: 'directory' | 'file', handle: any}>}
   */
  async #resolveHandle(segments, pathForErr) {
    if (segments.length === 0) {
      return {kind: 'directory', handle: this.#rootHandle};
    }
    const parent = await this.#getDir(segments.slice(0, -1), pathForErr);
    const leaf = segments[segments.length - 1];
    try {
      const fh = await parent.getFileHandle(leaf, {create: false});
      return {kind: 'file', handle: fh};
    } catch (err) {
      if (err && err.name === 'TypeMismatchError') {
        try {
          const dh = await parent.getDirectoryHandle(leaf, {create: false});
          return {kind: 'directory', handle: dh};
        } catch (dirErr) {
          throw mapDomError(dirErr, pathForErr);
        }
      }
      if (err && err.name === 'NotFoundError') {
        try {
          const dh = await parent.getDirectoryHandle(leaf, {create: false});
          return {kind: 'directory', handle: dh};
        } catch (dirErr) {
          throw mapDomError(dirErr, pathForErr);
        }
      }
      throw mapDomError(err, pathForErr);
    }
  }

  #assertWritable(path) {
    if (this.#readOnly) {
      throw new WasiFsError(FsError.READ_ONLY, `Read-only mount: ${path}`);
    }
  }

  async stat(path) {
    const segs = this.#segmentsFor(path);
    const {kind, handle} = await this.#resolveHandle(segs, path);
    if (kind === 'directory') {
      return {type: 'directory', size: 0, mtimeMs: 0};
    }
    try {
      const file = await handle.getFile();
      return {
        type: 'file',
        size: file.size,
        mtimeMs: file.lastModified ?? 0,
      };
    } catch (err) {
      throw mapDomError(err, path);
    }
  }

  async readDir(path) {
    const segs = this.#segmentsFor(path);
    const dir = await this.#getDir(segs, path);
    const entries = [];
    try {
      for await (const [name, handle] of dir.entries()) {
        entries.push({
          name,
          type: handle.kind === 'directory' ? 'directory' : 'file',
        });
      }
    } catch (err) {
      throw mapDomError(err, path);
    }
    entries.sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : 0));
    return entries;
  }

  async readFile(path) {
    const segs = this.#segmentsFor(path);
    if (segs.length === 0) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${path}`);
    }
    const {kind, handle} = await this.#resolveHandle(segs, path);
    if (kind === 'directory') {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${path}`);
    }
    try {
      const file = await handle.getFile();
      return new Uint8Array(await file.arrayBuffer());
    } catch (err) {
      throw mapDomError(err, path);
    }
  }

  async writeFile(path, bytes) {
    this.#assertWritable(path);
    const segs = this.#segmentsFor(path);
    if (segs.length === 0) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${path}`);
    }
    const parent = await this.#getDir(segs.slice(0, -1), path);
    const leaf = segs[segs.length - 1];
    try {
      const fh = await parent.getFileHandle(leaf, {create: true});
      const writable = await fh.createWritable();
      try {
        await writable.write(new Uint8Array(bytes));
        await writable.close();
      } catch (err) {
        await writable.abort?.().catch(() => {});
        throw err;
      }
      this.#notifyChange();
    } catch (err) {
      if (err && err.name === 'TypeMismatchError') {
        throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${path}`);
      }
      throw mapDomError(err, path);
    }
  }

  async writeAt(path, offset, bytes) {
    this.#assertWritable(path);
    let existing = new Uint8Array(0);
    try {
      existing = await this.readFile(path);
    } catch (err) {
      if (!(err instanceof WasiFsError) || err.code !== FsError.NO_ENTRY) {
        throw err;
      }
    }
    const data = new Uint8Array(bytes);
    const end = offset + data.length;
    const next = new Uint8Array(Math.max(existing.length, end));
    next.set(existing, 0);
    next.set(data, offset);
    await this.writeFile(path, next);
  }

  async setSize(path, size) {
    this.#assertWritable(path);
    const existing = await this.readFile(path);
    const next = new Uint8Array(size);
    next.set(existing.subarray(0, Math.min(existing.length, size)), 0);
    await this.writeFile(path, next);
  }

  async mkdir(path) {
    this.#assertWritable(path);
    const segs = this.#segmentsFor(path);
    if (segs.length === 0) {
      throw new WasiFsError(FsError.EXIST, `Already exists: ${path}`);
    }
    const parent = await this.#getDir(segs.slice(0, -1), path);
    const leaf = segs[segs.length - 1];
    // Reject if already exists (WASI `create-directory-at` returns `EXIST`).
    let exists = false;
    try {
      await this.#resolveHandle(segs, path);
      exists = true;
    } catch (err) {
      if (!(err instanceof WasiFsError) || err.code !== FsError.NO_ENTRY) {
        throw err;
      }
    }
    if (exists) {
      throw new WasiFsError(FsError.EXIST, `Already exists: ${path}`);
    }
    try {
      await parent.getDirectoryHandle(leaf, {create: true});
      this.#notifyChange();
    } catch (err) {
      throw mapDomError(err, path);
    }
  }

  async unlink(path) {
    this.#assertWritable(path);
    const segs = this.#segmentsFor(path);
    if (segs.length === 0) {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${path}`);
    }
    const {kind} = await this.#resolveHandle(segs, path);
    if (kind === 'directory') {
      throw new WasiFsError(FsError.IS_DIRECTORY, `Is a directory: ${path}`);
    }
    const parent = await this.#getDir(segs.slice(0, -1), path);
    const leaf = segs[segs.length - 1];
    try {
      await parent.removeEntry(leaf, {recursive: false});
      this.#notifyChange();
    } catch (err) {
      throw mapDomError(err, path);
    }
  }

  async rmdir(path) {
    this.#assertWritable(path);
    const segs = this.#segmentsFor(path);
    if (segs.length === 0) {
      throw new WasiFsError(FsError.BUSY, `Cannot remove mount root: ${path}`);
    }
    const {kind} = await this.#resolveHandle(segs, path);
    if (kind !== 'directory') {
      throw new WasiFsError(FsError.NOT_DIRECTORY, `Not a directory: ${path}`);
    }
    const parent = await this.#getDir(segs.slice(0, -1), path);
    const leaf = segs[segs.length - 1];
    try {
      await parent.removeEntry(leaf, {recursive: false});
      this.#notifyChange();
    } catch (err) {
      throw mapDomError(err, path);
    }
  }

  async rename(oldPath, newPath) {
    this.#assertWritable(oldPath);
    const fromSegs = this.#segmentsFor(oldPath);
    const toSegs = this.#segmentsFor(newPath);
    if (fromSegs.length === 0 || toSegs.length === 0) {
      throw new WasiFsError(FsError.BUSY, 'Cannot rename mount root');
    }
    const {kind, handle} = await this.#resolveHandle(fromSegs, oldPath);
    const dstParent = await this.#getDir(toSegs.slice(0, -1), newPath);
    const dstName = toSegs[toSegs.length - 1];

    // Use Chromium's native `FileSystemHandle.move()` when available.
    if (typeof handle.move === 'function') {
      try {
        await handle.move(dstParent, dstName);
        this.#notifyChange();
        return;
      } catch (err) {
        throw mapDomError(err, newPath);
      }
    }

    if (kind === 'file') {
      const bytes = await this.readFile(oldPath);
      await this.writeFile(newPath, bytes);
      await this.unlink(oldPath);
      return;
    }

    throw new WasiFsError(
      FsError.UNSUPPORTED,
      'Directory rename is not supported by this browser File System Access implementation',
    );
  }
}

/**
 * Hot-swappable `FsBackend` wrapper for a mount prefix (e.g. `/local`).
 *
 * Allows mounting and unmounting a `FileSystemAccessBackend` (or an imported
 * `MemoryFileSystem`) live while `shell.wasm` is already running, without
 * restarting the shell or losing `/work` state.
 */
export class DynamicFsBackend {
  #mountRoot;
  #target = null;
  #label = null;
  /** @type {(() => void) | null} */
  #targetUnsub = null;
  /** @type {Set<() => void>} */
  #listeners = new Set();

  /**
   * @param {string} [mountRoot]
   * @param {any} [initialBackend]
   * @param {string | null} [initialLabel]
   */
  constructor(
    mountRoot = '/local',
    initialBackend = null,
    initialLabel = null,
  ) {
    this.#mountRoot = normalizeAbsPath(mountRoot);
    if (initialBackend !== null) {
      this.mount(initialBackend, initialLabel);
    }
  }

  get mountRoot() {
    return this.#mountRoot;
  }

  get isMounted() {
    return this.#target !== null;
  }

  get label() {
    return this.#label;
  }

  get target() {
    return this.#target;
  }

  onChange(listener) {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  }

  #notify() {
    for (const l of this.#listeners) l();
  }

  /**
   * Attach a live `FsBackend` to this mount point.
   * @param {any} backend
   * @param {string | null} [label]
   */
  mount(backend, label = null) {
    this.#targetUnsub?.();
    this.#targetUnsub = null;
    this.#target = backend;
    this.#label = label ?? backend?.name ?? null;
    if (backend && typeof backend.onChange === 'function') {
      this.#targetUnsub = backend.onChange(() => this.#notify());
    }
    this.#notify();
  }

  /** Detach the current backend without disturbing the running shell. */
  unmount() {
    if (this.#target === null) return;
    this.#targetUnsub?.();
    this.#targetUnsub = null;
    this.#target = null;
    this.#label = null;
    this.#notify();
  }

  async stat(path) {
    if (this.#target !== null) return this.#target.stat(path);
    if (normalizeAbsPath(path) === this.#mountRoot) {
      return {type: 'directory', size: 0, mtimeMs: 0};
    }
    throw new WasiFsError(
      FsError.NO_ENTRY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async readDir(path) {
    if (this.#target !== null) return this.#target.readDir(path);
    if (normalizeAbsPath(path) === this.#mountRoot) {
      return [];
    }
    throw new WasiFsError(
      FsError.NO_ENTRY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async readFile(path) {
    if (this.#target !== null) return this.#target.readFile(path);
    throw new WasiFsError(
      FsError.NO_ENTRY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async writeFile(path, bytes) {
    if (this.#target !== null) return this.#target.writeFile(path, bytes);
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async writeAt(path, offset, bytes) {
    if (this.#target !== null) {
      if (typeof this.#target.writeAt === 'function') {
        return this.#target.writeAt(path, offset, bytes);
      }
      let existing = new Uint8Array(0);
      try {
        existing = await this.#target.readFile(path);
      } catch (err) {
        if (!(err instanceof WasiFsError) || err.code !== FsError.NO_ENTRY) {
          throw err;
        }
      }
      const next = new Uint8Array(
        Math.max(existing.length, offset + bytes.length),
      );
      next.set(existing, 0);
      next.set(bytes, offset);
      return this.#target.writeFile(path, next);
    }
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async setSize(path, size) {
    if (this.#target !== null) {
      if (typeof this.#target.setSize === 'function') {
        return this.#target.setSize(path, size);
      }
      const existing = await this.#target.readFile(path);
      const next = new Uint8Array(size);
      next.set(existing.subarray(0, Math.min(existing.length, size)), 0);
      return this.#target.writeFile(path, next);
    }
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async mkdir(path) {
    if (this.#target !== null) return this.#target.mkdir(path);
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async unlink(path) {
    if (this.#target !== null) return this.#target.unlink(path);
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async rmdir(path) {
    if (this.#target !== null) return this.#target.rmdir(path);
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }

  async rename(oldPath, newPath) {
    if (this.#target !== null) return this.#target.rename(oldPath, newPath);
    throw new WasiFsError(
      FsError.READ_ONLY,
      `No folder mounted at ${this.#mountRoot}`,
    );
  }
}
