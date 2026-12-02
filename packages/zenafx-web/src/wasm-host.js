/**
 * Browser-compatible host implementation of `zena:wasm/{vfs,run,run-interactive}@0.1.0`.
 *
 * Bridges parent components (`shell.wasm`, `zena.wasm`, etc.) to child Wasm
 * components:
 * - `zena:wasm/vfs@0.1.0`: exposes a parent component's `VirtualFilesystem` as
 *   an async `FsBackend` consumed by child `WasiFilesystemHost` instances (both
 *   in-process and across Web Worker `postMessage` RPC without `SharedArrayBuffer`).
 * - `zena:wasm/run-interactive@0.1.0`: spawns child CLI sessions in a Web
 *   Worker (or in-process fallback when `Worker` is unavailable), streaming
 *   stdout/stderr, raw-mode transitions, stdin writes, terminal resizes, and
 *   instant cancellation via `worker.terminate()`.
 * - `zena:wasm/run@0.1.0`: batch component execution (supporting `inherit-stdio`
 *   for nested `zena run` inside the shell).
 *
 * Zero Node.js builtins.
 */

import {isWasmComponent, parseZenaFxComponent} from './component-parser.js';
import {WasiCliRunner} from './wasi-cli-runner.js';
import {DescriptorType, FsError, WasiFsError} from './wasi-fs.js';
import {createWorkerHttpBridge} from './wasi-http.js';

const LAZY_WASM_PREFIX = 'ZFX_LAZY_WASM:';
const lazyTextEncoder = new TextEncoder();
const lazyTextDecoder = new TextDecoder();

/**
 * Encodes a lightweight stub payload representing a lazy-loaded `/bin/<name>.wasm`
 * binary. Shell commands like `ls /bin` and tab-completion see the file immediately,
 * while `WasmHost` fetches the real `.wasm` bytes only on first invocation.
 *
 * @param {string} name
 * @returns {Uint8Array}
 */
export const encodeLazyWasmStub = (name) =>
  lazyTextEncoder.encode(`${LAZY_WASM_PREFIX}${name}\n`);

/**
 * Returns the lazy binary name if `bytes` is a stub created by
 * `encodeLazyWasmStub`, or `null` for ordinary Wasm binaries.
 *
 * @param {Uint8Array} bytes
 * @returns {string | null}
 */
export const decodeLazyWasmStub = (bytes) => {
  if (
    !(bytes instanceof Uint8Array) ||
    bytes.byteLength <= LAZY_WASM_PREFIX.length ||
    bytes.byteLength > 256
  ) {
    return null;
  }
  const text = lazyTextDecoder.decode(bytes);
  if (!text.startsWith(LAZY_WASM_PREFIX)) return null;
  const name = text.slice(LAZY_WASM_PREFIX.length).trim();
  return name.length > 0 ? name : null;
};

const SESSION_OUTCOME = Object.freeze({
  returned: 0,
  exited: 1,
  trapped: 2,
  'timed-out': 3,
  stopped: 4,
  failed: 5,
});

const RUN_OUTCOME = Object.freeze({
  returned: 0,
  trapped: 1,
  'timed-out': 2,
  failed: 3,
  exited: 4,
});

const VFS_OP = Object.freeze({
  stat: 0,
  'read-file': 1,
  'write-file': 2,
  'list-dir': 3,
  mkdir: 4,
  unlink: 5,
  rmdir: 6,
  rename: 7,
});

const kindFromDescriptorType = (disc) => {
  switch (disc) {
    case DescriptorType.DIRECTORY:
      return 'directory';
    case DescriptorType.SYMBOLIC_LINK:
      return 'symlink';
    default:
      return 'file';
  }
};

const readStringList = (cm, listPtr, listLen) => {
  const out = [];
  if (listLen === 0) return out;
  const view = new DataView(cm.memory.buffer);
  for (let i = 0; i < listLen; i++) {
    const base = (listPtr >>> 0) + i * 8;
    const ptr = view.getUint32(base, true);
    const len = view.getUint32(base + 4, true);
    out.push(cm.readString(ptr, len));
  }
  return out;
};

const readStringPairList = (cm, listPtr, listLen) => {
  /** @type {Array<[string, string]>} */
  const out = [];
  if (listLen === 0) return out;
  const view = new DataView(cm.memory.buffer);
  for (let i = 0; i < listLen; i++) {
    const base = (listPtr >>> 0) + i * 16;
    const k = cm.readString(
      view.getUint32(base, true),
      view.getUint32(base + 4, true),
    );
    const v = cm.readString(
      view.getUint32(base + 8, true),
      view.getUint32(base + 12, true),
    );
    out.push([k, v]);
  }
  return out;
};

const readSpawnOptions = (cm, basePtr) => {
  const view = new DataView(cm.memory.buffer);
  const p = basePtr >>> 0;
  const args = readStringList(
    cm,
    view.getUint32(p, true),
    view.getUint32(p + 4, true),
  );
  const env = readStringPairList(
    cm,
    view.getUint32(p + 8, true),
    view.getUint32(p + 12, true),
  );
  const inheritEnv = view.getUint8(p + 16) !== 0;
  const dirs = readStringPairList(
    cm,
    view.getUint32(p + 20, true),
    view.getUint32(p + 24, true),
  ).map(([source, target]) => ({source, target}));
  const invoke = cm.readString(
    view.getUint32(p + 28, true),
    view.getUint32(p + 32, true),
  );
  const grant = view.getUint8(p + 36) !== 0;
  const grantExtensions = view.getUint8(p + 37) !== 0;
  const debug = view.getUint8(p + 38) !== 0;
  const timeoutNanos = view.getBigInt64(p + 40, true);
  const hasTerminal = view.getUint8(p + 48) !== 0;
  const terminal = hasTerminal
    ? {
        columns: view.getUint16(p + 50, true),
        rows: view.getUint16(p + 52, true),
      }
    : null;
  const hasVfs = view.getUint8(p + 56) !== 0;
  const vfs = hasVfs ? view.getUint32(p + 60, true) : null;

  return {
    args,
    env,
    inheritEnv,
    dirs,
    invoke,
    grant,
    grantExtensions,
    debug,
    timeoutNanos,
    terminal,
    vfs,
  };
};

const readRunOptions = (cm, basePtr) => {
  const view = new DataView(cm.memory.buffer);
  const p = basePtr >>> 0;
  const args = readStringList(
    cm,
    view.getUint32(p, true),
    view.getUint32(p + 4, true),
  );
  const env = readStringPairList(
    cm,
    view.getUint32(p + 8, true),
    view.getUint32(p + 12, true),
  );
  const inheritEnv = view.getUint8(p + 16) !== 0;
  const dirs = readStringPairList(
    cm,
    view.getUint32(p + 20, true),
    view.getUint32(p + 24, true),
  ).map(([source, target]) => ({source, target}));
  const invoke = cm.readString(
    view.getUint32(p + 28, true),
    view.getUint32(p + 32, true),
  );
  const inheritStdio = view.getUint8(p + 36) !== 0;
  const grant = view.getUint8(p + 37) !== 0;
  const grantExtensions = view.getUint8(p + 38) !== 0;
  const debug = view.getUint8(p + 39) !== 0;
  const timeoutNanos = view.getBigInt64(p + 40, true);
  const hasVfs = view.getUint8(p + 48) !== 0;
  const vfs = hasVfs ? view.getUint32(p + 52, true) : null;

  return {
    args,
    env,
    inheritEnv,
    dirs,
    invoke,
    inheritStdio,
    grant,
    grantExtensions,
    debug,
    timeoutNanos,
    vfs,
  };
};

const writeVfsRequestOption = (cm, resultsPtr, req) => {
  const p = resultsPtr >>> 0;
  if (req === null) {
    new DataView(cm.memory.buffer).setUint8(p, 0);
    return;
  }

  // Stage any guest allocations BEFORE grabbing a fresh DataView, since
  // `allocBytes` / `writeString` may grow linear memory.
  const op = req.op;
  let aPtr = 0;
  let aLen = 0;
  let bPtr = 0;
  let bLen = 0;

  if (op.kind === 'write-file') {
    const s = cm.writeString(op.path);
    aPtr = s.ptr;
    aLen = s.len;
    if (op.bytes.length > 0) {
      bPtr = cm.allocBytes(op.bytes.length, 1);
      new Uint8Array(cm.memory.buffer, bPtr, op.bytes.length).set(op.bytes);
      bLen = op.bytes.length;
    }
  } else if (op.kind === 'rename') {
    const s1 = cm.writeString(op.oldPath);
    const s2 = cm.writeString(op.newPath);
    aPtr = s1.ptr;
    aLen = s1.len;
    bPtr = s2.ptr;
    bLen = s2.len;
  } else {
    const s = cm.writeString(op.path);
    aPtr = s.ptr;
    aLen = s.len;
  }

  const view = new DataView(cm.memory.buffer);
  view.setUint8(p, 1);
  view.setBigUint64(p + 8, req.id, true);
  view.setUint8(p + 16, VFS_OP[op.kind]);
  view.setUint32(p + 20, aPtr, true);
  view.setUint32(p + 24, aLen, true);
  if (op.kind === 'write-file' || op.kind === 'rename') {
    view.setUint32(p + 28, bPtr, true);
    view.setUint32(p + 32, bLen, true);
  }
};

const writeSessionResult = (cm, resultsPtr, res) => {
  const rt = cm.writeString(res.resultText ?? '');
  const msg = cm.writeString(res.message ?? '');
  const view = new DataView(cm.memory.buffer);
  const p = resultsPtr >>> 0;
  const outcomeCode = SESSION_OUTCOME[res.outcome] ?? SESSION_OUTCOME.failed;
  view.setUint8(p, outcomeCode);
  view.setInt32(p + 4, (res.exitCode ?? 0) | 0, true);
  view.setUint32(p + 8, rt.ptr, true);
  view.setUint32(p + 12, rt.len, true);
  view.setUint32(p + 16, msg.ptr, true);
  view.setUint32(p + 20, msg.len, true);
  view.setBigInt64(p + 24, BigInt(res.callNanos ?? 0), true);
};

const writeRunResult = (cm, resultsPtr, res) => {
  const rt = cm.writeString(res.resultText ?? '');
  const msg = cm.writeString(res.message ?? '');
  let outPtr = 0;
  let outLen = 0;
  if (res.stdout && res.stdout.length > 0) {
    outPtr = cm.allocBytes(res.stdout.length, 1);
    new Uint8Array(cm.memory.buffer, outPtr, res.stdout.length).set(res.stdout);
    outLen = res.stdout.length;
  }
  let errPtr = 0;
  let errLen = 0;
  if (res.stderr && res.stderr.length > 0) {
    errPtr = cm.allocBytes(res.stderr.length, 1);
    new Uint8Array(cm.memory.buffer, errPtr, res.stderr.length).set(res.stderr);
    errLen = res.stderr.length;
  }
  const view = new DataView(cm.memory.buffer);
  const p = resultsPtr >>> 0;
  const outcomeCode = RUN_OUTCOME[res.outcome] ?? RUN_OUTCOME.failed;
  view.setUint8(p, outcomeCode);
  view.setInt32(p + 4, (res.exitCode ?? 0) | 0, true);
  view.setUint32(p + 8, rt.ptr, true);
  view.setUint32(p + 12, rt.len, true);
  view.setUint32(p + 16, msg.ptr, true);
  view.setUint32(p + 20, msg.len, true);
  view.setUint32(p + 24, outPtr, true);
  view.setUint32(p + 28, outLen, true);
  view.setUint32(p + 32, errPtr, true);
  view.setUint32(p + 36, errLen, true);
  view.setBigInt64(p + 40, BigInt(res.callNanos ?? 0), true);
};

const concatUint8Arrays = (chunks) => {
  let total = 0;
  for (const c of chunks) total += c.length;
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.length;
  }
  return out;
};

/**
 * Create an async `FsBackend` adapter backed by a `zena:wasm/vfs` bridge
 * served by a parent component.
 * @param {any} bridge
 */
export const createVfsBridgeBackend = (bridge) => {
  const send = (op) =>
    new Promise((resolve, reject) => {
      if (bridge.closed) {
        reject(new WasiFsError(FsError.IO, 'VFS bridge is closed'));
        return;
      }
      const id = bridge.nextReqId++;
      bridge.inFlight.set(id, {resolve, reject});
      const req = {id, op};
      if (bridge.waitingNext !== null) {
        const deliver = bridge.waitingNext;
        bridge.waitingNext = null;
        deliver(req);
      } else {
        bridge.queue.push(req);
      }
    });

  return {
    stat: (path) => send({kind: 'stat', path}),
    readFile: (path) => send({kind: 'read-file', path}),
    writeFile: (path, bytes) =>
      send({kind: 'write-file', path, bytes: new Uint8Array(bytes).slice()}),
    readDir: (path) => send({kind: 'list-dir', path}),
    mkdir: (path) => send({kind: 'mkdir', path}),
    unlink: (path) => send({kind: 'unlink', path}),
    rmdir: (path) => send({kind: 'rmdir', path}),
    rename: (oldPath, newPath) => send({kind: 'rename', oldPath, newPath}),
  };
};

/**
 * Handle a single `vfs-req` RPC message from a worker against `mounts[mountIndex]`.
 * @param {Array<{backend: any}>} mounts
 * @param {{reqId: number, mountIndex: number, op: string, args: any[]}} msg
 */
const handleWorkerVfsRequest = async (mounts, msg) => {
  const mount = mounts[msg.mountIndex];
  if (!mount) {
    return {
      type: 'vfs-res',
      reqId: msg.reqId,
      ok: false,
      code: FsError.BAD_DESCRIPTOR,
      message: `Invalid mount index ${msg.mountIndex}`,
    };
  }
  const backend = mount.backend;
  try {
    let value;
    switch (msg.op) {
      case 'stat':
        value = await backend.stat(msg.args[0]);
        break;
      case 'readDir':
        value = await backend.readDir(msg.args[0]);
        break;
      case 'readFile':
        value = await backend.readFile(msg.args[0]);
        break;
      case 'writeFile':
        await backend.writeFile(msg.args[0], msg.args[1]);
        value = null;
        break;
      case 'writeAt':
        if (typeof backend.writeAt === 'function') {
          await backend.writeAt(msg.args[0], msg.args[1], msg.args[2]);
        } else {
          let existing = new Uint8Array(0);
          try {
            existing = await backend.readFile(msg.args[0]);
          } catch (err) {
            if (
              !(err instanceof WasiFsError) ||
              err.code !== FsError.NO_ENTRY
            ) {
              throw err;
            }
          }
          const offset = msg.args[1];
          const data = msg.args[2];
          const next = new Uint8Array(
            Math.max(existing.length, offset + data.length),
          );
          next.set(existing, 0);
          next.set(data, offset);
          await backend.writeFile(msg.args[0], next);
        }
        value = null;
        break;
      case 'setSize':
        if (typeof backend.setSize === 'function') {
          await backend.setSize(msg.args[0], msg.args[1]);
        } else {
          const existing = await backend.readFile(msg.args[0]);
          const size = msg.args[1];
          const next = new Uint8Array(size);
          next.set(existing.subarray(0, Math.min(existing.length, size)), 0);
          await backend.writeFile(msg.args[0], next);
        }
        value = null;
        break;
      case 'mkdir':
        await backend.mkdir(msg.args[0]);
        value = null;
        break;
      case 'unlink':
        await backend.unlink(msg.args[0]);
        value = null;
        break;
      case 'rmdir':
        await backend.rmdir(msg.args[0]);
        value = null;
        break;
      case 'rename':
        await backend.rename(msg.args[0], msg.args[1]);
        value = null;
        break;
      default:
        throw new WasiFsError(
          FsError.UNSUPPORTED,
          `Unsupported VFS op ${msg.op}`,
        );
    }
    return {type: 'vfs-res', reqId: msg.reqId, ok: true, value};
  } catch (err) {
    const code =
      err instanceof WasiFsError
        ? err.code
        : err && typeof err.code === 'number'
          ? err.code
          : FsError.IO;
    return {
      type: 'vfs-res',
      reqId: msg.reqId,
      ok: false,
      code,
      message: err instanceof Error ? err.message : String(err),
    };
  }
};

/**
 * Default browser Web Worker factory using `cli-worker.js`.
 */
const defaultBrowserWorkerFactory = () => {
  if (typeof globalThis.Worker !== 'function') return null;
  return new globalThis.Worker(new URL('./cli-worker.js', import.meta.url), {
    type: 'module',
  });
};

/**
 * Run a non-component core Wasm module (used only if a caller invokes a core
 * module through `zena:wasm/run`).
 * @param {Uint8Array} bytes
 * @param {string} invokeName
 */
const runCoreWasmModule = async (bytes, invokeName) => {
  const start = performance.now();
  try {
    const {instance} = await WebAssembly.instantiate(bytes, {});
    const name = invokeName || 'main';
    const fn = instance.exports[name];
    if (typeof fn !== 'function') {
      return {
        outcome: 'failed',
        exitCode: 1,
        resultText: '',
        message: `Core Wasm module has no export '${name}'`,
        callNanos: Math.round((performance.now() - start) * 1e6),
      };
    }
    const res = fn();
    return {
      outcome: 'returned',
      exitCode: 0,
      resultText: res === undefined ? '' : String(res),
      message: '',
      callNanos: Math.round((performance.now() - start) * 1e6),
    };
  } catch (err) {
    return {
      outcome: 'trapped',
      exitCode: 1,
      resultText: '',
      message: err instanceof Error ? err.message : String(err),
      callNanos: Math.round((performance.now() - start) * 1e6),
    };
  }
};

/**
 * Host implementation of `zena:wasm/{vfs,run,run-interactive}@0.1.0` bound to a
 * parent component's `CmAsyncRuntime` and optional `WasiFilesystemHost`.
 */
export class WasmHost {
  /** @type {import('./cm-async.js').CmAsyncRuntime} */
  #cm;
  /** @type {import('./wasi-fs.js').WasiFilesystemHost | null} */
  #fsHost;
  /** @type {Array<[string, string]>} */
  #parentEnv;
  /** @type {{onStdout?: (b: Uint8Array) => void, onStderr?: (b: Uint8Array) => void, onRawModeChange?: (r: boolean) => void, tty?: boolean, columns?: number, rows?: number} | null} */
  #parentStdio;
  /** @type {(() => any) | null} */
  #workerFactory;
  /** @type {boolean} */
  #useWorker;
  /** @type {import('./wasi-http.js').HttpServerRegistry | null} */
  #httpRegistry;
  /** @type {((port: number, handler: any) => number) | null} */
  #httpBindPort;
  /** @type {((port: number) => void) | null} */
  #httpUnbindPort;
  /** @type {((req: any) => Promise<any>) | null} */
  #httpClientSend;
  /** @type {((name: string) => Promise<Uint8Array>) | null} */
  #lazyBinaryLoader;

  #nextBridgeId = 1;
  /** @type {Map<number, any>} bridgeId -> bridge state */
  #bridgesById = new Map();
  /** @type {Set<() => void>} */
  #activeStoppers = new Set();

  /**
   * @param {import('./cm-async.js').CmAsyncRuntime} cm
   * @param {{
   *   fsHost?: import('./wasi-fs.js').WasiFilesystemHost | null,
   *   parentEnv?: Array<[string, string]>,
   *   parentStdio?: {onStdout?: (b: Uint8Array) => void, onStderr?: (b: Uint8Array) => void, onRawModeChange?: (r: boolean) => void, tty?: boolean, columns?: number, rows?: number} | null,
   *   workerFactory?: (() => any) | null,
   *   useWorker?: boolean,
   *   httpRegistry?: import('./wasi-http.js').HttpServerRegistry | null,
   *   httpBindPort?: ((port: number, handler: any) => number) | null,
   *   httpUnbindPort?: ((port: number) => void) | null,
   *   httpClientSend?: ((req: any) => Promise<any>) | null,
   *   lazyBinaryLoader?: ((name: string) => Promise<Uint8Array>) | null,
   * }} [options]
   */
  constructor(cm, options = {}) {
    this.#cm = cm;
    this.#fsHost = options.fsHost ?? null;
    this.#parentEnv = options.parentEnv ?? [];
    this.#parentStdio = options.parentStdio ?? null;
    this.#workerFactory = options.workerFactory ?? null;
    this.#useWorker = options.useWorker ?? true;
    this.#httpRegistry = options.httpRegistry ?? null;
    this.#httpBindPort = options.httpBindPort ?? null;
    this.#httpUnbindPort = options.httpUnbindPort ?? null;
    this.#httpClientSend = options.httpClientSend ?? null;
    this.#lazyBinaryLoader = options.lazyBinaryLoader ?? null;
  }

  /** Return all `zena:wasm/*` import namespaces for wiring into a component. */
  allImports() {
    return {
      'zena:wasm/vfs@0.1.0': this.vfsImports(),
      'zena:wasm/run@0.1.0': this.runImports(),
      'zena:wasm/run-interactive@0.1.0': this.runInteractiveImports(),
    };
  }

  /** Stop all active child sessions and close all VFS bridges. */
  dispose() {
    for (const stop of [...this.#activeStoppers]) {
      stop();
    }
    this.#activeStoppers.clear();
    for (const bridge of this.#bridgesById.values()) {
      this.#closeBridge(bridge);
    }
    this.#bridgesById.clear();
  }

  // --------------------------------------------------------------------------
  // `zena:wasm/vfs@0.1.0`
  // --------------------------------------------------------------------------

  #closeBridge(bridge) {
    if (bridge.closed) return;
    bridge.closed = true;
    this.#bridgesById.delete(bridge.id);
    if (bridge.waitingNext !== null) {
      const deliver = bridge.waitingNext;
      bridge.waitingNext = null;
      deliver(null);
    }
    for (const {reject} of bridge.inFlight.values()) {
      reject(new WasiFsError(FsError.IO, 'VFS bridge closed'));
    }
    bridge.inFlight.clear();
  }

  vfsImports() {
    const cm = this.#cm;

    return {
      '[static]bridge.create': (mountsPtr, mountsLen) => {
        const mounts = [];
        const view = new DataView(cm.memory.buffer);
        for (let i = 0; i < mountsLen >>> 0; i++) {
          const base = (mountsPtr >>> 0) + i * 20;
          const guest = cm.readString(
            view.getUint32(base, true),
            view.getUint32(base + 4, true),
          );
          const root = cm.readString(
            view.getUint32(base + 8, true),
            view.getUint32(base + 12, true),
          );
          const readOnly = view.getUint8(base + 16) !== 0;
          mounts.push({guest, root, readOnly});
        }
        const id = this.#nextBridgeId++;
        const bridge = {
          id,
          mounts,
          nextReqId: 1n,
          queue: [],
          waitingNext: null,
          inFlight: new Map(),
          closed: false,
        };
        bridge.backend = createVfsBridgeBackend(bridge);
        this.#bridgesById.set(id, bridge);
        return cm.registerResource('wasm-vfs-bridge', bridge, (b) => {
          this.#closeBridge(b);
        });
      },

      '[method]bridge.id': (selfHandle) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        return bridge ? bridge.id >>> 0 : 0;
      },

      '[method]bridge.next-request': (selfHandle, resultsPtr) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        const promise = new Promise((resolve) => {
          if (!bridge || bridge.closed) {
            resolve(null);
            return;
          }
          if (bridge.queue.length > 0) {
            resolve(bridge.queue.shift());
            return;
          }
          bridge.waitingNext = resolve;
        });
        return cm.startSubtask(promise, (_ok, req) => {
          writeVfsRequestOption(cm, resultsPtr, req);
        });
      },

      '[method]bridge.respond-ok': (selfHandle, id) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        const pending = bridge?.inFlight.get(id);
        if (pending) {
          bridge.inFlight.delete(id);
          pending.resolve(undefined);
        }
      },

      '[method]bridge.respond-error': (
        selfHandle,
        id,
        disc,
        _optTag,
        _strPtr,
        _strLen,
      ) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        const pending = bridge?.inFlight.get(id);
        if (pending) {
          bridge.inFlight.delete(id);
          pending.reject(new WasiFsError(disc & 0xff));
        }
      },

      '[method]bridge.respond-bytes': (selfHandle, id, bytesPtr, bytesLen) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        const pending = bridge?.inFlight.get(id);
        if (pending) {
          bridge.inFlight.delete(id);
          pending.resolve(cm.readBytes(bytesPtr, bytesLen));
        }
      },

      '[method]bridge.respond-stat': (paramsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const selfHandle = view.getUint32(p, true);
        const id = view.getBigUint64(p + 8, true);
        const typeDisc = view.getUint8(p + 16);
        const size = Number(view.getBigUint64(p + 40, true));
        let mtimeMs;
        if (view.getUint8(p + 72) !== 0) {
          const secs = Number(view.getBigInt64(p + 80, true));
          const nanos = view.getUint32(p + 88, true);
          mtimeMs = secs * 1000 + Math.floor(nanos / 1e6);
        }
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        const pending = bridge?.inFlight.get(id);
        if (pending) {
          bridge.inFlight.delete(id);
          pending.resolve({
            type: kindFromDescriptorType(typeDisc),
            size,
            mtimeMs,
          });
        }
      },

      '[method]bridge.respond-entries': (
        selfHandle,
        id,
        entriesPtr,
        entriesLen,
      ) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        const pending = bridge?.inFlight.get(id);
        if (pending) {
          bridge.inFlight.delete(id);
          const view = new DataView(cm.memory.buffer);
          const entries = [];
          for (let i = 0; i < entriesLen >>> 0; i++) {
            const base = (entriesPtr >>> 0) + i * 24;
            const typeDisc = view.getUint8(base);
            const name = cm.readString(
              view.getUint32(base + 16, true),
              view.getUint32(base + 20, true),
            );
            entries.push({name, type: kindFromDescriptorType(typeDisc)});
          }
          pending.resolve(entries);
        }
      },

      '[method]bridge.close': (selfHandle) => {
        const bridge = cm.getResource(selfHandle, 'wasm-vfs-bridge');
        if (bridge) {
          this.#closeBridge(bridge);
        }
      },
    };
  }

  // --------------------------------------------------------------------------
  // Child mount & environment resolution
  // --------------------------------------------------------------------------

  #resolveChildMounts(opts) {
    /** @type {Array<{guestPath: string, rootPath: string, backend: any, readOnly: boolean}>} */
    const mounts = [];

    if (opts.vfs !== null) {
      const bridge = this.#bridgesById.get(opts.vfs);
      if (bridge && !bridge.closed) {
        for (const m of bridge.mounts) {
          mounts.push({
            guestPath: m.guest,
            rootPath: m.root,
            backend: bridge.backend,
            readOnly: m.readOnly,
          });
        }
      }
    }

    if (this.#fsHost !== null) {
      for (const dir of opts.dirs) {
        const resolved = this.#fsHost.resolveGuestPath(dir.source);
        if (resolved) {
          mounts.push({
            guestPath: dir.target,
            rootPath: resolved.path,
            backend: resolved.backend,
            readOnly: resolved.readOnly,
          });
        }
      }
      // If neither `vfs` nor explicit `dirs` were given and this is a nested
      // child under a parent with mounts (e.g. `zena run hello.zena`), inherit
      // the parent's mounts so the child can access its workspace.
      if (opts.vfs === null && opts.dirs.length === 0) {
        for (const m of this.#fsHost.mounts) {
          mounts.push({...m});
        }
      }
    }

    return mounts;
  }

  #resolveChildEnv(opts) {
    /** @type {Map<string, string>} */
    const env = new Map();
    if (opts.inheritEnv) {
      for (const [k, v] of this.#parentEnv) {
        env.set(k, v);
      }
    }
    for (const [k, v] of opts.env) {
      env.set(k, v);
    }
    return [...env.entries()];
  }

  #createWorker() {
    if (!this.#useWorker) return null;
    if (this.#workerFactory !== null) {
      return this.#workerFactory();
    }
    return defaultBrowserWorkerFactory();
  }

  /**
   * Launch a child component either in a dedicated Web Worker (browser /
   * workerFactory) or in-process fallback.
   *
   * @param {{
   *   source: {kind: 'path', path: string} | {kind: 'bytes', bytes: Uint8Array},
   *   options: any,
   *   onStdout: (bytes: Uint8Array) => void,
   *   onStderr: (bytes: Uint8Array) => void,
   *   onRawModeChange: (raw: boolean) => void,
   * }} spec
   */
  #launchChild(spec) {
    const {source, options, onStdout, onStderr, onRawModeChange} = spec;
    const childMounts = this.#resolveChildMounts(options);
    const childEnv = this.#resolveChildEnv(options);
    const tty = options.terminal !== null;
    const columns = options.terminal?.columns ?? 80;
    const rows = options.terminal?.rows ?? 24;
    const timeoutMs =
      options.timeoutNanos > 0n ? Number(options.timeoutNanos) / 1e6 : 0;

    let stopped = false;
    let finished = false;
    let rawMode = false;
    let timeoutHandle = null;

    /** @type {((bytes: Uint8Array) => boolean)} */
    let sendStdinImpl = earlyNoop;
    /** @type {(() => void)} */
    let closeStdinImpl = () => {};
    /** @type {((cols: number, r: number) => void)} */
    let resizeImpl = () => {};
    /** @type {(() => void)} */
    let stopImpl = () => {};

    /** @type {Array<Uint8Array>} */
    const earlyStdin = [];
    let earlyStdinClosed = false;

    const setRaw = (next) => {
      if (rawMode !== next) {
        rawMode = next;
        onRawModeChange(next);
      }
    };

    let resolveDone;
    const donePromise = new Promise((resolve) => {
      resolveDone = resolve;
    });

    const complete = (result) => {
      if (finished) return;
      finished = true;
      if (timeoutHandle !== null) {
        clearTimeout(timeoutHandle);
        timeoutHandle = null;
      }
      this.#activeStoppers.delete(stopHandle);
      setRaw(false);
      resolveDone(result);
    };

    const stopHandle = () => {
      if (finished) return;
      stopped = true;
      stopImpl();
      complete({
        outcome: 'stopped',
        exitCode: 130,
        resultText: '',
        message: 'stopped',
        callNanos: 0,
      });
    };
    this.#activeStoppers.add(stopHandle);

    if (timeoutMs > 0) {
      timeoutHandle = setTimeout(() => {
        if (finished) return;
        stopped = true;
        stopImpl();
        complete({
          outcome: 'timed-out',
          exitCode: 124,
          resultText: '',
          message: `timed out after ${Math.round(timeoutMs)}ms`,
          callNanos: Math.round(timeoutMs * 1e6),
        });
      }, timeoutMs);
    }

    const startTime = performance.now();

    const loadBytes = async () => {
      let raw;
      if (source.kind === 'bytes') {
        raw = source.bytes;
      } else {
        if (this.#fsHost === null) {
          throw new Error(
            `Cannot load '${source.path}': parent has no filesystem preopens`,
          );
        }
        raw = await this.#fsHost.readFileByGuestPath(source.path);
      }
      const lazyName = decodeLazyWasmStub(raw);
      if (lazyName !== null) {
        if (!this.#lazyBinaryLoader) {
          throw new Error(
            `Lazy binary '${lazyName}' requested, but no lazyBinaryLoader was configured`,
          );
        }
        const fetched = await this.#lazyBinaryLoader(lazyName);
        return fetched instanceof Uint8Array
          ? fetched
          : new Uint8Array(fetched);
      }
      return raw;
    };

    loadBytes().then(
      async (wasmBytes) => {
        if (stopped || finished) return;

        if (!isWasmComponent(wasmBytes)) {
          const coreRes = await runCoreWasmModule(wasmBytes, options.invoke);
          complete(coreRes);
          return;
        }

        const worker = this.#createWorker();
        if (worker !== null) {
          // Run in a dedicated Web Worker (or Node worker_threads adapter).
          const httpBridge = this.#httpRegistry
            ? createWorkerHttpBridge(worker, this.#httpRegistry)
            : null;
          const terminateWorker = () => {
            httpBridge?.dispose();
            try {
              worker.terminate();
            } catch {
              // ignore
            }
          };
          stopImpl = terminateWorker;

          sendStdinImpl = (bytes) => {
            if (finished) return false;
            worker.postMessage({type: 'stdin', bytes});
            return true;
          };
          closeStdinImpl = () => {
            if (!finished) {
              worker.postMessage({type: 'stdin-close'});
            }
          };
          resizeImpl = (cols, r) => {
            if (!finished) {
              worker.postMessage({type: 'resize', columns: cols, rows: r});
            }
          };

          const handleMessage = (event) => {
            const msg = event && 'data' in event ? event.data : event;
            if (!msg || typeof msg !== 'object') return;
            if (httpBridge?.handleMessage(msg)) return;
            if (msg.type === 'stdout') {
              onStdout(
                msg.bytes instanceof Uint8Array
                  ? msg.bytes
                  : new Uint8Array(msg.bytes),
              );
            } else if (msg.type === 'stderr') {
              onStderr(
                msg.bytes instanceof Uint8Array
                  ? msg.bytes
                  : new Uint8Array(msg.bytes),
              );
            } else if (msg.type === 'raw-mode') {
              setRaw(Boolean(msg.raw));
            } else if (msg.type === 'vfs-req') {
              handleWorkerVfsRequest(childMounts, msg).then((reply) => {
                if (!finished && !stopped) {
                  try {
                    worker.postMessage(reply);
                  } catch {
                    // worker already terminated
                  }
                }
              });
            } else if (msg.type === 'done') {
              terminateWorker();
              complete(msg.result);
            }
          };

          const handleError = (err) => {
            terminateWorker();
            const message =
              err && typeof err === 'object' && 'message' in err
                ? String(err.message)
                : String(err);
            complete({
              outcome: 'failed',
              exitCode: 1,
              resultText: '',
              message,
              callNanos: Math.round((performance.now() - startTime) * 1e6),
            });
          };

          if (typeof worker.addEventListener === 'function') {
            worker.addEventListener('message', handleMessage);
            worker.addEventListener('error', handleError);
          } else if (typeof worker.on === 'function') {
            worker.on('message', handleMessage);
            worker.on('error', handleError);
          } else {
            worker.onmessage = handleMessage;
            worker.onerror = handleError;
          }

          worker.postMessage({
            type: 'start',
            wasmBytes,
            options: {
              args: options.args,
              env: childEnv,
              mounts: childMounts.map((m, i) => ({
                mountIndex: i,
                guestPath: m.guestPath,
                rootPath: m.rootPath,
                readOnly: m.readOnly,
              })),
              tty,
              columns,
              rows,
              allowWasm: Boolean(options.grant),
            },
          });

          // Flush any stdin written while bytes were loading.
          for (const chunk of earlyStdin.splice(0)) {
            sendStdinImpl(chunk);
          }
          if (earlyStdinClosed) {
            closeStdinImpl();
          }
          return;
        }

        // In-process fallback (runs on the current JS event loop).
        let nestedHost = null;
        let currentColumns = columns;
        let currentRows = rows;
        const runner = new WasiCliRunner({
          args: options.args,
          env: childEnv,
          mounts: childMounts,
          tty,
          columns,
          rows,
          onStdout,
          onStderr,
          onRawModeChange: setRaw,
          httpRegistry: this.#httpRegistry,
          httpBindPort: this.#httpBindPort,
          httpUnbindPort: this.#httpUnbindPort,
          httpClientSend: this.#httpClientSend,
        });

        if (options.grant) {
          nestedHost = new WasmHost(runner.runtime, {
            fsHost: runner.fsHost,
            parentEnv: childEnv,
            parentStdio: {
              onStdout,
              onStderr,
              onRawModeChange: setRaw,
              tty,
              get columns() {
                return currentColumns;
              },
              get rows() {
                return currentRows;
              },
            },
            useWorker: false,
            httpRegistry: this.#httpRegistry,
            httpBindPort: this.#httpBindPort,
            httpUnbindPort: this.#httpUnbindPort,
            httpClientSend: this.#httpClientSend,
            lazyBinaryLoader: this.#lazyBinaryLoader,
          });
          runner.setExtraImports(nestedHost.allImports());
        }

        sendStdinImpl = (bytes) => runner.writeStdin(bytes);
        closeStdinImpl = () => runner.closeStdin();
        resizeImpl = (cols, r) => {
          currentColumns = cols;
          currentRows = r;
          runner.resizeTerminal(cols, r);
        };
        stopImpl = () => {
          nestedHost?.dispose();
          runner.stop();
        };

        for (const chunk of earlyStdin.splice(0)) {
          runner.writeStdin(chunk);
        }
        if (earlyStdinClosed) {
          runner.closeStdin();
        }

        try {
          const parsed = await parseZenaFxComponent(wasmBytes);
          if (stopped || finished) return;
          const runRes = await runner.run(parsed);
          nestedHost?.dispose();
          complete({
            outcome: runRes.outcome,
            exitCode: runRes.exitCode,
            resultText: '',
            message: runRes.trapMessage ?? '',
            callNanos: Math.round((performance.now() - startTime) * 1e6),
          });
        } catch (err) {
          nestedHost?.dispose();
          complete({
            outcome: 'failed',
            exitCode: 1,
            resultText: '',
            message: err instanceof Error ? err.message : String(err),
            callNanos: Math.round((performance.now() - startTime) * 1e6),
          });
        }
      },
      (err) => {
        complete({
          outcome: 'failed',
          exitCode: 1,
          resultText: '',
          message: err instanceof Error ? err.message : String(err),
          callNanos: Math.round((performance.now() - startTime) * 1e6),
        });
      },
    );

    return {
      writeStdin(bytes) {
        if (finished || stopped) return false;
        if (sendStdinImpl === null) return false;
        if (earlyStdin.length > 0 || sendStdinImpl === earlyNoop) {
          earlyStdin.push(bytes);
          return true;
        }
        return sendStdinImpl(bytes);
      },
      closeStdin() {
        earlyStdinClosed = true;
        closeStdinImpl();
      },
      resizeTerminal(cols, r) {
        resizeImpl(cols, r);
      },
      isRawMode() {
        return rawMode;
      },
      stop: stopHandle,
      done: donePromise,
    };
  }

  // --------------------------------------------------------------------------
  // `zena:wasm/run-interactive@0.1.0`
  // --------------------------------------------------------------------------

  runInteractiveImports() {
    const cm = this.#cm;

    const spawnSession = (source, options) => {
      const stdoutHandle = cm.createHostByteReadableStream();
      const stderrHandle = cm.createHostByteReadableStream();
      const rawHandle = cm.createHostTypedReadableStream(
        1,
        (mem, _realloc, ptr, val) => {
          new Uint8Array(mem.buffer)[ptr >>> 0] = val ? 1 : 0;
        },
      );
      if (options.terminal === null) {
        cm.closeHostTypedStream(rawHandle);
      }

      const child = this.#launchChild({
        source,
        options,
        onStdout: (bytes) => {
          cm.pushHostByteStream(stdoutHandle, bytes);
        },
        onStderr: (bytes) => {
          cm.pushHostByteStream(stderrHandle, bytes);
        },
        onRawModeChange: (raw) => {
          if (options.terminal !== null) {
            cm.pushHostTypedStream(rawHandle, raw);
          }
        },
      });

      const done = child.done.then((result) => {
        cm.closeHostByteStream(stdoutHandle);
        cm.closeHostByteStream(stderrHandle);
        cm.closeHostTypedStream(rawHandle);
        return result;
      });

      const session = {
        child,
        done,
        stdoutHandle,
        stderrHandle,
        rawHandle,
        stdoutTaken: false,
        stderrTaken: false,
        rawTaken: false,
      };

      return cm.registerResource('wasm-session', session, (s) => {
        s.child.stop();
        cm.closeHostByteStream(s.stdoutHandle);
        cm.closeHostByteStream(s.stderrHandle);
        cm.closeHostTypedStream(s.rawHandle);
      });
    };

    return {
      '[static]session.from-path': (paramsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const path = cm.readString(
          view.getUint32(p, true),
          view.getUint32(p + 4, true),
        );
        const opts = readSpawnOptions(cm, p + 8);
        return spawnSession({kind: 'path', path}, opts);
      },

      '[static]session.from-bytes': (paramsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const bytes = cm.readBytes(
          view.getUint32(p, true),
          view.getUint32(p + 4, true),
        );
        const opts = readSpawnOptions(cm, p + 8);
        return spawnSession({kind: 'bytes', bytes}, opts);
      },

      '[method]session.stdout': (selfHandle) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        if (!session || session.stdoutTaken) {
          const empty = cm.createHostByteReadableStream();
          cm.closeHostByteStream(empty);
          return empty;
        }
        session.stdoutTaken = true;
        return session.stdoutHandle;
      },

      '[method]session.stderr': (selfHandle) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        if (!session || session.stderrTaken) {
          const empty = cm.createHostByteReadableStream();
          cm.closeHostByteStream(empty);
          return empty;
        }
        session.stderrTaken = true;
        return session.stderrHandle;
      },

      '[method]session.raw-mode-events': (selfHandle) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        if (!session || session.rawTaken) {
          const empty = cm.createHostTypedReadableStream(1, () => {});
          cm.closeHostTypedStream(empty);
          return empty;
        }
        session.rawTaken = true;
        return session.rawHandle;
      },

      '[method]session.write-stdin': (
        selfHandle,
        dataPtr,
        dataLen,
        resultsPtr,
      ) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        const bytes = cm.readBytes(dataPtr, dataLen);
        const ok = session ? session.child.writeStdin(bytes) : false;
        return cm.startSubtask(Promise.resolve(ok), (_ok, val) => {
          new DataView(cm.memory.buffer).setUint8(
            resultsPtr >>> 0,
            val ? 1 : 0,
          );
        });
      },

      '[method]session.close-stdin': (selfHandle) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        session?.child.closeStdin();
      },

      '[method]session.resize-terminal': (selfHandle, cols, rows) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        session?.child.resizeTerminal(cols & 0xffff, rows & 0xffff);
      },

      '[method]session.is-raw-mode': (selfHandle) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        return session && session.child.isRawMode() ? 1 : 0;
      },

      '[method]session.stop': (selfHandle) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        session?.child.stop();
      },

      '[method]session.wait': (selfHandle, resultsPtr) => {
        const session = cm.getResource(selfHandle, 'wasm-session');
        const promise = session
          ? session.done
          : Promise.resolve({
              outcome: 'failed',
              exitCode: 1,
              resultText: '',
              message: 'invalid session handle',
              callNanos: 0,
            });
        return cm.startSubtask(promise, (_ok, result) => {
          writeSessionResult(cm, resultsPtr, result);
        });
      },
    };
  }

  // --------------------------------------------------------------------------
  // `zena:wasm/run@0.1.0`
  // --------------------------------------------------------------------------

  runImports() {
    const cm = this.#cm;

    const startBatchRun = (source, opts) => {
      /** @type {Uint8Array[]} */
      const outChunks = [];
      /** @type {Uint8Array[]} */
      const errChunks = [];
      const inheritStdio = Boolean(opts.inheritStdio && this.#parentStdio);
      const terminal =
        inheritStdio && this.#parentStdio?.tty
          ? {
              columns: this.#parentStdio.columns ?? 80,
              rows: this.#parentStdio.rows ?? 24,
            }
          : null;

      const child = this.#launchChild({
        source,
        options: {...opts, terminal},
        onStdout: (bytes) => {
          if (inheritStdio) {
            this.#parentStdio.onStdout?.(bytes);
          } else {
            outChunks.push(bytes);
          }
        },
        onStderr: (bytes) => {
          if (inheritStdio) {
            this.#parentStdio.onStderr?.(bytes);
          } else {
            errChunks.push(bytes);
          }
        },
        onRawModeChange: (raw) => {
          if (inheritStdio) {
            this.#parentStdio.onRawModeChange?.(raw);
          }
        },
      });

      const done = child.done.then((res) => ({
        outcome: res.outcome === 'stopped' ? 'trapped' : res.outcome,
        exitCode: res.exitCode,
        resultText: res.resultText ?? '',
        message: res.message ?? '',
        stdout: inheritStdio ? new Uint8Array(0) : concatUint8Arrays(outChunks),
        stderr: inheritStdio ? new Uint8Array(0) : concatUint8Arrays(errChunks),
        callNanos: res.callNanos ?? 0,
      }));

      return cm.registerResource('wasm-run', {child, done}, (r) => {
        r.child.stop();
      });
    };

    return {
      precompile: (_pathPtr, _pathLen, _debug, retptr) => {
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, 0, true);
        view.setUint32((retptr >>> 0) + 4, 0, true);
      },

      '[static]run.from-path': (paramsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const path = cm.readString(
          view.getUint32(p, true),
          view.getUint32(p + 4, true),
        );
        const opts = readRunOptions(cm, p + 8);
        return startBatchRun({kind: 'path', path}, opts);
      },

      '[static]run.from-bytes': (paramsPtr) => {
        const view = new DataView(cm.memory.buffer);
        const p = paramsPtr >>> 0;
        const bytes = cm.readBytes(
          view.getUint32(p, true),
          view.getUint32(p + 4, true),
        );
        const opts = readRunOptions(cm, p + 8);
        return startBatchRun({kind: 'bytes', bytes}, opts);
      },

      '[method]run.wait': (selfHandle, resultsPtr) => {
        const run = cm.getResource(selfHandle, 'wasm-run');
        const promise = run
          ? run.done
          : Promise.resolve({
              outcome: 'failed',
              exitCode: 1,
              resultText: '',
              message: 'invalid run handle',
              stdout: new Uint8Array(0),
              stderr: new Uint8Array(0),
              callNanos: 0,
            });
        return cm.startSubtask(promise, (_ok, result) => {
          writeRunResult(cm, resultsPtr, result);
        });
      },
    };
  }
}

const earlyNoop = () => false;
