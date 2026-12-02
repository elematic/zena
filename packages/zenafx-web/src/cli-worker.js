/**
 * Web Worker entrypoint for executing interactive `zena-component` CLI
 * sessions off the main thread over async `postMessage` VFS RPC.
 *
 * Also exports `attachCliWorkerPort(port)` so test harnesses (such as Node.js
 * `worker_threads`) can run the exact same worker protocol without importing
 * any `node:` builtins inside `packages/zenafx-web/src/`.
 */

import {parseZenaFxComponent} from './component-parser.js';
import {WasiCliRunner} from './wasi-cli-runner.js';
import {FsError, WasiFsError} from './wasi-fs.js';
import {HttpServerRegistry} from './wasi-http.js';
import {WasmHost} from './wasm-host.js';

/**
 * Attach the CLI worker message handler to a `MessagePort` / `DedicatedWorkerGlobalScope`
 * / `worker_threads` `parentPort`.
 *
 * @param {{
 *   postMessage: (msg: any) => void,
 *   addEventListener?: (type: string, fn: (ev: any) => void) => void,
 *   on?: (type: string, fn: (msg: any) => void) => void,
 *   onmessage?: ((ev: any) => void) | null,
 * }} port
 */
export const attachCliWorkerPort = (port) => {
  let nextReqId = 1;
  /** @type {Map<number, {resolve: (v: any) => void, reject: (e: any) => void}>} */
  const pendingVfs = new Map();
  /** @type {Map<number, {resolve: (v: any) => void, reject: (e: any) => void}>} */
  const pendingHttpClient = new Map();
  /** @type {HttpServerRegistry} */
  const localHttpRegistry = new HttpServerRegistry();
  /** @type {WasiCliRunner | null} */
  let runner = null;
  /** @type {WasmHost | null} */
  let nestedHost = null;
  let currentCols = 80;
  let currentRows = 24;

  const rpc = (mountIndex, op, args) =>
    new Promise((resolve, reject) => {
      const reqId = nextReqId++;
      pendingVfs.set(reqId, {resolve, reject});
      port.postMessage({type: 'vfs-req', reqId, mountIndex, op, args});
    });

  const makePortFsBackend = (mountIndex) => ({
    stat: (path) => rpc(mountIndex, 'stat', [path]),
    readDir: (path) => rpc(mountIndex, 'readDir', [path]),
    readFile: async (path) => {
      const val = await rpc(mountIndex, 'readFile', [path]);
      return val instanceof Uint8Array ? val : new Uint8Array(val);
    },
    writeFile: (path, bytes) =>
      rpc(mountIndex, 'writeFile', [path, new Uint8Array(bytes).slice()]),
    writeAt: (path, offset, bytes) =>
      rpc(mountIndex, 'writeAt', [path, offset, new Uint8Array(bytes).slice()]),
    setSize: (path, size) => rpc(mountIndex, 'setSize', [path, size]),
    mkdir: (path) => rpc(mountIndex, 'mkdir', [path]),
    unlink: (path) => rpc(mountIndex, 'unlink', [path]),
    rmdir: (path) => rpc(mountIndex, 'rmdir', [path]),
    rename: (oldPath, newPath) => rpc(mountIndex, 'rename', [oldPath, newPath]),
  });

  const onMessage = async (event) => {
    const msg = event && 'data' in event ? event.data : event;
    if (!msg || typeof msg !== 'object') return;

    if (msg.type === 'vfs-res') {
      const pending = pendingVfs.get(msg.reqId);
      if (!pending) return;
      pendingVfs.delete(msg.reqId);
      if (msg.ok) {
        pending.resolve(msg.value);
      } else {
        pending.reject(
          new WasiFsError(
            typeof msg.code === 'number' ? msg.code : FsError.IO,
            msg.message,
          ),
        );
      }
      return;
    }

    if (msg.type === 'stdin') {
      const bytes =
        msg.bytes instanceof Uint8Array ? msg.bytes : new Uint8Array(msg.bytes);
      runner?.writeStdin(bytes);
      return;
    }

    if (msg.type === 'stdin-close') {
      runner?.closeStdin();
      return;
    }

    if (msg.type === 'resize') {
      currentCols = msg.columns | 0;
      currentRows = msg.rows | 0;
      runner?.resizeTerminal(currentCols, currentRows);
      return;
    }

    if (msg.type === 'http-req') {
      const response = await localHttpRegistry.dispatch(msg.port, msg.request);
      port.postMessage({
        type: 'http-res',
        reqId: msg.reqId,
        response,
      });
      return;
    }

    if (msg.type === 'http-client-res') {
      const pending = pendingHttpClient.get(msg.reqId);
      if (!pending) return;
      pendingHttpClient.delete(msg.reqId);
      if (msg.ok) {
        pending.resolve(msg.response);
      } else {
        pending.reject(new Error(msg.message || 'HTTP client error'));
      }
      return;
    }

    if (msg.type === 'stop') {
      nestedHost?.dispose();
      localHttpRegistry.closeAll();
      runner?.stop();
      return;
    }

    if (msg.type === 'start') {
      const startTime = performance.now();
      const opts = msg.options ?? {};
      currentCols = opts.columns ?? 80;
      currentRows = opts.rows ?? 24;

      const mounts = (opts.mounts ?? []).map((m) => ({
        guestPath: m.guestPath,
        rootPath: m.rootPath,
        readOnly: Boolean(m.readOnly),
        backend: makePortFsBackend(m.mountIndex),
      }));

      const onStdout = (bytes) => {
        port.postMessage({type: 'stdout', bytes});
      };
      const onStderr = (bytes) => {
        port.postMessage({type: 'stderr', bytes});
      };
      const onRawModeChange = (raw) => {
        port.postMessage({type: 'raw-mode', raw});
      };

      const httpEnabled = opts.allowHttp !== false;
      const httpBindPort = httpEnabled
        ? (requestedPort, handler) => {
            const bound = localHttpRegistry.bind(requestedPort, handler);
            port.postMessage({type: 'http-bind', port: bound});
            return bound;
          }
        : null;
      const httpUnbindPort = httpEnabled
        ? (boundPort) => {
            localHttpRegistry.unbind(boundPort);
            port.postMessage({type: 'http-unbind', port: boundPort});
          }
        : null;
      const httpClientSend = httpEnabled
        ? (request) =>
            new Promise((resolve, reject) => {
              const reqId = nextReqId++;
              pendingHttpClient.set(reqId, {resolve, reject});
              port.postMessage({type: 'http-client-req', reqId, request});
            })
        : null;

      runner = new WasiCliRunner({
        args: opts.args ?? [],
        env: opts.env ?? [],
        mounts,
        tty: Boolean(opts.tty),
        columns: currentCols,
        rows: currentRows,
        onStdout,
        onStderr,
        onRawModeChange,
        httpRegistry: localHttpRegistry,
        httpBindPort,
        httpUnbindPort,
        httpClientSend,
        allowExternalFetch: Boolean(opts.allowExternalFetch),
      });

      if (opts.allowWasm) {
        nestedHost = new WasmHost(runner.runtime, {
          fsHost: runner.fsHost,
          parentEnv: opts.env ?? [],
          parentStdio: {
            onStdout,
            onStderr,
            onRawModeChange,
            tty: Boolean(opts.tty),
            get columns() {
              return currentCols;
            },
            get rows() {
              return currentRows;
            },
          },
          useWorker: false,
          httpRegistry: localHttpRegistry,
          httpBindPort,
          httpUnbindPort,
          httpClientSend,
        });
        runner.setExtraImports(nestedHost.allImports());
      }

      try {
        const bytes =
          msg.wasmBytes instanceof Uint8Array
            ? msg.wasmBytes
            : new Uint8Array(msg.wasmBytes);
        const parsed = await parseZenaFxComponent(bytes);
        const res = await runner.run(parsed);
        nestedHost?.dispose();
        port.postMessage({
          type: 'done',
          result: {
            outcome: res.outcome,
            exitCode: res.exitCode,
            resultText: '',
            message: res.trapMessage ?? '',
            callNanos: Math.round((performance.now() - startTime) * 1e6),
          },
        });
      } catch (err) {
        nestedHost?.dispose();
        port.postMessage({
          type: 'done',
          result: {
            outcome: 'failed',
            exitCode: 1,
            resultText: '',
            message: err instanceof Error ? err.message : String(err),
            callNanos: Math.round((performance.now() - startTime) * 1e6),
          },
        });
      }
    }
  };

  if (typeof port.addEventListener === 'function') {
    port.addEventListener('message', onMessage);
  } else if (typeof port.on === 'function') {
    port.on('message', onMessage);
  } else {
    port.onmessage = onMessage;
  }
};

// Auto-attach when executed directly as a browser DedicatedWorker module.
if (
  typeof globalThis.DedicatedWorkerGlobalScope === 'function' &&
  globalThis instanceof globalThis.DedicatedWorkerGlobalScope
) {
  attachCliWorkerPort(globalThis);
}
