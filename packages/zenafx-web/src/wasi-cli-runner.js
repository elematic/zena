/**
 * Browser-compatible WASI 0.3 + `zena:host/terminal` runtime for unmodified
 * `--target zena-component` CLI binaries (`prompts.wasm`, `changes.wasm`,
 * `zenadoc.wasm`, `zebra.wasm`, `zena.wasm`, and user-built CLIs).
 *
 * Built on `CmAsyncRuntime` and `WasiFilesystemHost` with zero Node.js
 * builtins, so it runs identically in browsers, Web Workers, and Node.js v26+.
 */

import {parseZenaFxComponent} from './component-parser.js';
import {CmAsyncRuntime, WasiExit} from './cm-async.js';
import {MemoryFileSystem, WasiFilesystemHost} from './wasi-fs.js';

const textEncoder = new TextEncoder();

/**
 * Fill `target` with cryptographically strong random bytes, respecting the
 * Web Crypto 65,536-byte per-call quota.
 * @param {Uint8Array} target
 */
const fillRandomBytes = (target) => {
  const MAX_CHUNK = 65536;
  for (let offset = 0; offset < target.length; offset += MAX_CHUNK) {
    const end = Math.min(offset + MAX_CHUNK, target.length);
    globalThis.crypto.getRandomValues(target.subarray(offset, end));
  }
};

/**
 * Write `result<_, wasi:cli/types.error-code>` (size 2) at `ptr`.
 * @param {WebAssembly.Memory} mem
 * @param {number} ptr
 * @param {number | null} errCode `null` for `ok`, otherwise 0=io, 1=illegal-byte-sequence, 2=pipe
 */
const writeCliResult = (mem, ptr, errCode) => {
  const view = new DataView(mem.buffer);
  const p = ptr >>> 0;
  if (errCode === null) {
    view.setUint8(p, 0);
  } else {
    view.setUint8(p, 1);
    view.setUint8(p + 1, errCode & 0xff);
  }
};

/**
 * Normalize a preopen mount spec into `{guestPath, rootPath, backend, readOnly}`.
 * @param {any} options
 */
const normalizeMounts = (options) => {
  if (Array.isArray(options.mounts) && options.mounts.length > 0) {
    return options.mounts.map((m) => ({
      guestPath: m.guestPath ?? m.guest ?? '/',
      rootPath: m.rootPath ?? m.root ?? '/',
      backend: m.backend,
      readOnly: Boolean(m.readOnly),
    }));
  }
  if (options.fs) {
    const cwd = options.cwd ?? '/';
    const mounts = [
      {guestPath: '.', rootPath: cwd, backend: options.fs, readOnly: false},
    ];
    if (cwd !== '/') {
      mounts.push({
        guestPath: '/',
        rootPath: '/',
        backend: options.fs,
        readOnly: false,
      });
    } else {
      mounts.push({
        guestPath: '/',
        rootPath: '/',
        backend: options.fs,
        readOnly: false,
      });
    }
    return mounts;
  }
  return [];
};

/**
 * Normalize `env` option (Map, object, or `[key, value][]`) into `[string, string][]`.
 * @param {Record<string, string> | Map<string, string> | Array<[string, string]> | undefined} env
 * @returns {Array<[string, string]>}
 */
const normalizeEnv = (env) => {
  if (!env) return [];
  if (Array.isArray(env)) {
    return env.map(([k, v]) => [String(k), String(v)]);
  }
  if (env instanceof Map) {
    return [...env.entries()].map(([k, v]) => [String(k), String(v)]);
  }
  return Object.entries(env).map(([k, v]) => [String(k), String(v)]);
};

/**
 * Runs a single `--target zena-component` CLI `.wasm` instance over WASI 0.3
 * and `zena:host/terminal@1.0.0`.
 */
export class WasiCliRunner {
  /** @type {CmAsyncRuntime} */
  #cm;
  /** @type {WasiFilesystemHost} */
  #fsHost;

  /** @type {string[]} */
  #args;
  /** @type {Array<[string, string]>} */
  #env;
  /** @type {string | null} */
  #initialCwd;

  /** @type {boolean} */
  #tty;
  /** @type {number} */
  #columns;
  /** @type {number} */
  #rows;
  /** @type {boolean} */
  #rawMode = false;

  /** @type {(bytes: Uint8Array) => void} */
  #onStdout;
  /** @type {(bytes: Uint8Array) => void} */
  #onStderr;
  /** @type {(raw: boolean) => void} */
  #onRawModeChange;
  /** @type {Record<string, Record<string, Function>>} */
  #extraImports;

  // Live stdin queue shared across `wasi:cli/stdin.read-via-stream` calls
  /** @type {Uint8Array[]} */
  #stdinQueue = [];
  /** @type {boolean} */
  #stdinClosed = false;
  /** @type {number | null} */
  #activeStdinStream = null;
  /** @type {number | null} */
  #activeStdinFuture = null;

  /**
   * @param {{
   *   args?: string[],
   *   env?: Record<string, string> | Map<string, string> | Array<[string, string]>,
   *   cwd?: string,
   *   fs?: any,
   *   mounts?: Array<{guestPath?: string, guest?: string, rootPath?: string, root?: string, backend: any, readOnly?: boolean}>,
   *   tty?: boolean,
   *   columns?: number,
   *   rows?: number,
   *   onStdout?: (bytes: Uint8Array) => void,
   *   onStderr?: (bytes: Uint8Array) => void,
   *   onRawModeChange?: (raw: boolean) => void,
   *   extraImports?: Record<string, Record<string, Function>>,
   * }} [options]
   */
  constructor(options = {}) {
    this.#cm = new CmAsyncRuntime();
    this.#args = (options.args ?? []).map(String);
    this.#env = normalizeEnv(options.env);
    this.#initialCwd = options.cwd ?? null;
    this.#tty = Boolean(options.tty);
    this.#columns = Math.max(1, (options.columns ?? 80) | 0);
    this.#rows = Math.max(1, (options.rows ?? 24) | 0);
    this.#onStdout = options.onStdout ?? (() => {});
    this.#onStderr = options.onStderr ?? (() => {});
    this.#onRawModeChange = options.onRawModeChange ?? (() => {});
    this.#extraImports = options.extraImports ?? {};

    const mounts = normalizeMounts(options);
    this.#fsHost = new WasiFilesystemHost(this.#cm, mounts);
  }

  get isRawMode() {
    return this.#rawMode;
  }

  get runtime() {
    return this.#cm;
  }

  get fsHost() {
    return this.#fsHost;
  }

  /**
   * Merge additional import namespaces before calling `run()`.
   * @param {Record<string, Record<string, Function>>} extraImports
   */
  setExtraImports(extraImports) {
    Object.assign(this.#extraImports, extraImports);
  }

  /**
   * Push bytes into the running component's stdin stream.
   * @param {Uint8Array | string} data
   */
  writeStdin(data) {
    if (this.#stdinClosed || this.#cm.isFinished) return false;
    const bytes =
      typeof data === 'string'
        ? textEncoder.encode(data)
        : new Uint8Array(data).slice();
    if (bytes.length === 0) return true;

    if (this.#activeStdinStream !== null) {
      if (this.#cm.pushHostByteStream(this.#activeStdinStream, bytes)) {
        return true;
      }
      // Stream was dropped by guest; fall through and queue for a future read.
      this.#activeStdinStream = null;
    }
    this.#stdinQueue.push(bytes);
    return true;
  }

  /**
   * Close the running component's stdin stream (EOF).
   */
  closeStdin() {
    if (this.#stdinClosed) return;
    this.#stdinClosed = true;
    if (this.#activeStdinStream !== null) {
      this.#cm.closeHostByteStream(this.#activeStdinStream);
      this.#activeStdinStream = null;
    }
    if (this.#activeStdinFuture !== null) {
      this.#cm.resolveHostFuture(this.#activeStdinFuture, null);
      this.#activeStdinFuture = null;
    }
  }

  /**
   * Update the virtual terminal dimensions reported by
   * `zena:host/terminal.stdout-size`.
   * @param {number} columns
   * @param {number} rows
   */
  resizeTerminal(columns, rows) {
    if (columns > 0) this.#columns = columns | 0;
    if (rows > 0) this.#rows = rows | 0;
  }

  /**
   * Stop execution cleanly (and exit raw mode if held).
   */
  stop() {
    this.#cm.stop();
  }

  dispose() {
    this.#cm.dispose();
  }

  /**
   * Instantiate and run an unmodified `.wasm` component, resolving when the
   * program returns, exits via `wasi:cli/exit`, is stopped, or traps.
   *
   * @param {Uint8Array | ArrayBuffer | Awaited<ReturnType<typeof parseZenaFxComponent>>} componentOrParsed
   * @returns {Promise<{outcome: 'returned' | 'exited' | 'stopped' | 'trapped', exitCode: number, trapMessage?: string}>}
   */
  async run(componentOrParsed) {
    const parsed =
      componentOrParsed instanceof Uint8Array ||
      componentOrParsed instanceof ArrayBuffer
        ? await parseZenaFxComponent(componentOrParsed)
        : componentOrParsed;

    /** @type {Record<string, any>} */
    const runtimeExports = {};
    /** @type {WebAssembly.Memory | null} */
    let guestMemory = null;
    /** @type {any} */
    let guestRealloc = null;

    if (parsed.runtimeModule !== null) {
      const rtInst = await WebAssembly.instantiate(parsed.runtimeModule, {});
      Object.assign(runtimeExports, rtInst.exports);
      guestMemory = /** @type {WebAssembly.Memory} */ (rtInst.exports.memory);
      guestRealloc = rtInst.exports.realloc;
    }

    const importObject = this.#buildImports(parsed.appImports, runtimeExports);
    const appInstance = await WebAssembly.instantiate(
      parsed.appModule,
      importObject,
    );
    const exports = /** @type {any} */ (appInstance.exports);

    if (guestMemory === null && exports.memory) {
      guestMemory = exports.memory;
    }
    if (guestRealloc === null && exports.cabi_realloc) {
      guestRealloc = exports.cabi_realloc;
    }

    const entryFn = exports[parsed.entryExport];
    const callbackFn = parsed.callbackExport
      ? exports[parsed.callbackExport]
      : null;

    this.#cm.bindInstance(guestMemory, guestRealloc, callbackFn);
    return this.#cm.startEntry(entryFn);
  }

  #buildImports(appImports, runtimeExports) {
    /** @type {Record<string, Record<string, any>>} */
    const imports = {};
    const ensureNs = (ns) => {
      if (!imports[ns]) imports[ns] = {};
      return imports[ns];
    };

    const providers = {
      'wasi:cli/environment@0.3.0': this.#environmentImports(),
      'wasi:cli/exit@0.3.0': this.#exitImports(),
      'wasi:cli/stdin@0.3.0': this.#stdinImports(),
      'wasi:cli/stdout@0.3.0': this.#outputImports(this.#onStdout),
      'wasi:cli/stderr@0.3.0': this.#outputImports(this.#onStderr),
      'wasi:cli/terminal-stdin@0.3.0':
        this.#terminalStdioImports('terminal-stdin'),
      'wasi:cli/terminal-stdout@0.3.0':
        this.#terminalStdioImports('terminal-stdout'),
      'wasi:cli/terminal-stderr@0.3.0':
        this.#terminalStdioImports('terminal-stderr'),
      'wasi:clocks/monotonic-clock@0.3.0': this.#monotonicClockImports(),
      'wasi:clocks/system-clock@0.3.0': this.#systemClockImports(),
      'wasi:random/random@0.3.0': this.#randomImports(),
      'wasi:filesystem/preopens@0.3.0': this.#fsHost.preopensImports(),
      'wasi:filesystem/types@0.3.0': this.#fsHost.typesImports(),
      'zena:host/stack-trace@1.0.0': this.#stackTraceImports(),
      'zena:host/terminal@1.0.0': this.#terminalImports(),
      'zena:host/process@1.0.0': this.#processStubImports(),
      'wasi:http/types@0.3.0': this.#httpTypesStubImports(),
      'wasi:http/client@0.3.0': this.#httpClientStubImports(),
      'zena:host/http-server@1.0.0': this.#httpServerStubImports(),
      'zena:host/secrets@1.0.0': this.#secretsStubImports(),
      'zena:host/permissions@1.0.0': this.#permissionsStubImports(),
      'zena:wasm/run@0.1.0': this.#wasmRunStubImports(),
      'zena:wasm/vfs@0.1.0': this.#wasmVfsStubImports(),
      ...this.#extraImports,
    };

    for (const desc of appImports) {
      const ns = ensureNs(desc.module);
      if (desc.module === 'zena:runtime') {
        if (!(desc.name in runtimeExports)) {
          throw new Error(`Missing zena:runtime export '${desc.name}'`);
        }
        ns[desc.name] = runtimeExports[desc.name];
      } else if (desc.module === 'canon') {
        ns[desc.name] = this.#cm.resolveCanonBuiltin(desc.name);
      } else if (desc.module in providers) {
        const impl = providers[desc.module];
        if (!(desc.name in impl)) {
          throw new Error(`Unsupported import '${desc.module}'.'${desc.name}'`);
        }
        ns[desc.name] = impl[desc.name];
      } else {
        throw new Error(
          `Component requested unpermitted import '${desc.module}'.'${desc.name}'`,
        );
      }
    }

    return imports;
  }

  // --------------------------------------------------------------------------
  // WASI 0.3 CLI, Clocks, Random
  // --------------------------------------------------------------------------

  #environmentImports() {
    const cm = this.#cm;
    return {
      'get-arguments': (retptr) => {
        const count = this.#args.length;
        let listPtr = 0;
        if (count > 0) {
          listPtr = cm.allocBytes(count * 8, 4);
          for (let i = 0; i < count; i++) {
            const {ptr, len} = cm.writeString(this.#args[i]);
            const view = new DataView(cm.memory.buffer);
            view.setUint32(listPtr + i * 8, ptr, true);
            view.setUint32(listPtr + i * 8 + 4, len, true);
          }
        }
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, listPtr, true);
        view.setUint32((retptr >>> 0) + 4, count, true);
      },

      'get-environment': (retptr) => {
        const count = this.#env.length;
        let listPtr = 0;
        if (count > 0) {
          listPtr = cm.allocBytes(count * 16, 4);
          for (let i = 0; i < count; i++) {
            const [k, v] = this.#env[i];
            const kEnc = cm.writeString(k);
            const vEnc = cm.writeString(v);
            const view = new DataView(cm.memory.buffer);
            const base = listPtr + i * 16;
            view.setUint32(base, kEnc.ptr, true);
            view.setUint32(base + 4, kEnc.len, true);
            view.setUint32(base + 8, vEnc.ptr, true);
            view.setUint32(base + 12, vEnc.len, true);
          }
        }
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, listPtr, true);
        view.setUint32((retptr >>> 0) + 4, count, true);
      },

      'get-initial-cwd': (retptr) => {
        const view = new DataView(cm.memory.buffer);
        const p = retptr >>> 0;
        if (this.#initialCwd === null) {
          view.setUint8(p, 0);
        } else {
          const {ptr, len} = cm.writeString(this.#initialCwd);
          const v = new DataView(cm.memory.buffer);
          v.setUint8(p, 1);
          v.setUint32(p + 4, ptr, true);
          v.setUint32(p + 8, len, true);
        }
      },
    };
  }

  #exitImports() {
    return {
      exit: (statusTag) => {
        throw new WasiExit((statusTag | 0) === 0 ? 0 : 1);
      },
      'exit-with-code': (code) => {
        throw new WasiExit(code & 0xff);
      },
    };
  }

  #stdinImports() {
    const cm = this.#cm;
    return {
      'read-via-stream': (retptr) => {
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr, err) => {
          writeCliResult(mem, ptr, err);
        });
        const streamHandle = cm.createHostByteReadableStream(() => {
          if (this.#activeStdinStream === streamHandle) {
            this.#activeStdinStream = null;
          }
          if (this.#activeStdinFuture === futureHandle) {
            this.#activeStdinFuture = null;
          }
          cm.resolveHostFuture(futureHandle, null);
        });

        this.#activeStdinStream = streamHandle;
        this.#activeStdinFuture = futureHandle;

        while (this.#stdinQueue.length > 0) {
          const chunk = this.#stdinQueue.shift();
          cm.pushHostByteStream(streamHandle, chunk);
        }
        if (this.#stdinClosed) {
          cm.closeHostByteStream(streamHandle);
          cm.resolveHostFuture(futureHandle, null);
          this.#activeStdinStream = null;
          this.#activeStdinFuture = null;
        }

        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, streamHandle >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, futureHandle >>> 0, true);
      },
    };
  }

  #outputImports(onChunk) {
    const cm = this.#cm;
    return {
      'write-via-stream': (dataStreamHandle) => {
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr, err) => {
          writeCliResult(mem, ptr, err);
        });
        cm.attachGuestByteStreamConsumer(
          dataStreamHandle,
          (bytes) => {
            onChunk(bytes);
          },
          () => {
            cm.resolveHostFuture(futureHandle, null);
          },
        );
        return futureHandle;
      },
    };
  }

  #terminalStdioImports(kind) {
    const cm = this.#cm;
    const fnName = `get-${kind}`;
    return {
      [fnName]: (retptr) => {
        const view = new DataView(cm.memory.buffer);
        const p = retptr >>> 0;
        if (!this.#tty) {
          view.setUint8(p, 0);
          return;
        }
        const handle = cm.registerResource(kind, {});
        view.setUint8(p, 1);
        view.setUint32(p + 4, handle >>> 0, true);
      },
    };
  }

  #monotonicClockImports() {
    const cm = this.#cm;
    const nowNs = () => BigInt(Math.round(performance.now() * 1e6));
    return {
      now: nowNs,
      'get-resolution': () => 1_000_000n,
      'wait-for': (durationNs) => {
        const delayMs = Number(BigInt.asUintN(64, durationNs)) / 1e6;
        return cm.startTimerSubtask(delayMs);
      },
      'wait-until': (whenNs) => {
        const delta = BigInt.asUintN(64, whenNs) - nowNs();
        const delayMs = delta > 0n ? Number(delta) / 1e6 : 0;
        return cm.startTimerSubtask(delayMs);
      },
    };
  }

  #systemClockImports() {
    const cm = this.#cm;
    return {
      now: (retptr) => {
        const ms = Date.now();
        const secs = Math.floor(ms / 1000);
        const nanos = Math.floor((ms - secs * 1000) * 1e6);
        const view = new DataView(cm.memory.buffer);
        const p = retptr >>> 0;
        view.setBigInt64(p, BigInt(secs), true);
        view.setUint32(p + 8, Math.max(0, Math.min(999_999_999, nanos)), true);
      },
      'get-resolution': () => 1_000_000n,
    };
  }

  #randomImports() {
    const cm = this.#cm;
    return {
      'get-random-bytes': (lenBig, retptr) => {
        const len = Number(BigInt.asUintN(64, lenBig));
        let ptr = 0;
        if (len > 0) {
          ptr = cm.allocBytes(len, 1);
          const slice = new Uint8Array(cm.memory.buffer, ptr, len);
          fillRandomBytes(slice);
        }
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, ptr, true);
        view.setUint32((retptr >>> 0) + 4, len >>> 0, true);
      },
      'get-random-u64': () => {
        const buf = new Uint8Array(8);
        fillRandomBytes(buf);
        return new DataView(buf.buffer).getBigUint64(0, true);
      },
    };
  }

  // --------------------------------------------------------------------------
  // `zena:host/*`
  // --------------------------------------------------------------------------

  #stackTraceImports() {
    const cm = this.#cm;
    return {
      capture: (retptr) => {
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, 0, true);
        view.setUint32((retptr >>> 0) + 4, 0, true);
      },
    };
  }

  #terminalImports() {
    const cm = this.#cm;
    return {
      'stdout-size': (retptr) => {
        const view = new DataView(cm.memory.buffer);
        const p = retptr >>> 0;
        if (!this.#tty) {
          view.setUint8(p, 0);
          return;
        }
        view.setUint8(p, 1);
        view.setUint16(p + 2, this.#columns & 0xffff, true);
        view.setUint16(p + 4, this.#rows & 0xffff, true);
      },

      '[static]raw-mode.enter': (retptr) => {
        const p = retptr >>> 0;
        if (!this.#tty) {
          const {ptr, len} = cm.writeString('stdin is not a terminal');
          const view = new DataView(cm.memory.buffer);
          view.setUint8(p, 1);
          view.setUint32(p + 4, ptr, true);
          view.setUint32(p + 8, len, true);
          return;
        }
        if (this.#rawMode) {
          const {ptr, len} = cm.writeString('terminal is already in raw mode');
          const view = new DataView(cm.memory.buffer);
          view.setUint8(p, 1);
          view.setUint32(p + 4, ptr, true);
          view.setUint32(p + 8, len, true);
          return;
        }
        this.#rawMode = true;
        this.#onRawModeChange(true);
        const handle = cm.registerResource('raw-mode', {}, () => {
          if (this.#rawMode) {
            this.#rawMode = false;
            this.#onRawModeChange(false);
          }
        });
        const view = new DataView(cm.memory.buffer);
        view.setUint8(p, 0);
        view.setUint32(p + 4, handle >>> 0, true);
      },
    };
  }

  // --------------------------------------------------------------------------
  // Graceful stubs for optional host interfaces not available in the browser
  // --------------------------------------------------------------------------

  #processStubImports() {
    const cm = this.#cm;
    return {
      '[constructor]command': (_progPtr, _progLen) =>
        cm.registerResource('process-command', {}),
      '[method]command.cwd': () => {},
      '[method]command.env': () => {},
      '[method]command.env-remove': () => {},
      '[method]command.input': () => {},
      '[method]command.inherit-stdio': () => {},
      '[method]command.process-group': () => {},
      '[method]command.spawn': (_self, retptr) => {
        const {ptr, len} = cm.writeString(
          'process spawning is not supported in the browser runtime',
        );
        const view = new DataView(cm.memory.buffer);
        const p = retptr >>> 0;
        view.setUint8(p, 1);
        view.setUint32(p + 4, ptr, true);
        view.setUint32(p + 8, len, true);
      },
      '[method]process.has-exited': () => 1,
      '[method]process.read-line': (_self, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          new DataView(cm.memory.buffer).setUint8(resultsPtr >>> 0, 0);
        }),
      '[method]process.stop': (_self, _timeoutMs, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          new DataView(cm.memory.buffer).setInt32(resultsPtr >>> 0, -1, true);
        }),
      '[method]process.wait': (_self, _timeoutMs, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          const view = new DataView(cm.memory.buffer);
          view.setUint8(resultsPtr >>> 0, 0);
        }),
      'check-signal': () => 0,
      'listen-signals': () => {},
      'wait-signal': (_timeoutMs, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          new DataView(cm.memory.buffer).setUint32(resultsPtr >>> 0, 0, true);
        }),
    };
  }

  #httpTypesStubImports() {
    const cm = this.#cm;
    return {
      '[constructor]fields': () => cm.registerResource('http-fields', []),
      '[method]fields.append': () => {},
      '[method]fields.get': (_self, _kPtr, _kLen, retptr) => {
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, 0, true);
        view.setUint32((retptr >>> 0) + 4, 0, true);
      },
      '[method]fields.has': () => 0,
      '[static]request.new': (
        _headers,
        _contentsTag,
        _contents,
        _trailers,
        _optionsTag,
        _options,
        retptr,
      ) => {
        const req = cm.registerResource('http-request', {});
        const fut = cm.createHostFuture((mem, _r, ptr) => {
          new DataView(mem.buffer).setUint8(ptr >>> 0, 0);
        });
        cm.resolveHostFuture(fut, null);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, req >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, fut >>> 0, true);
      },
      '[method]request.set-method': () => 0,
      '[method]request.set-scheme': () => 0,
      '[method]request.set-authority': () => 0,
      '[method]request.set-path-with-query': () => 0,
      '[method]request.get-scheme': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request.get-authority': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request.get-path-with-query': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[static]response.new': (
        _headers,
        _contentsTag,
        _contents,
        _trailers,
        retptr,
      ) => {
        const res = cm.registerResource('http-response', {});
        const fut = cm.createHostFuture((mem, _r, ptr) => {
          new DataView(mem.buffer).setUint8(ptr >>> 0, 0);
        });
        cm.resolveHostFuture(fut, null);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, res >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, fut >>> 0, true);
      },
      '[method]response.get-status-code': () => 0,
      '[method]response.set-status-code': () => 0,
      '[method]response.get-headers': () =>
        cm.registerResource('http-fields', []),
      '[static]response.consume-body': (_res, _fut, retptr) => {
        const stream = cm.createHostByteReadableStream();
        cm.closeHostByteStream(stream);
        const fut = cm.createHostFuture((mem, _r, ptr) => {
          new DataView(mem.buffer).setUint8(ptr >>> 0, 0);
        });
        cm.resolveHostFuture(fut, null);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, stream >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, fut >>> 0, true);
      },
    };
  }

  #httpClientStubImports() {
    const cm = this.#cm;
    return {
      send: (_reqHandle, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          const {ptr, len} = cm.writeString(
            'wasi:http/client is not supported in this runner',
          );
          const view = new DataView(cm.memory.buffer);
          const p = resultsPtr >>> 0;
          // result<response, error-code>: tag=1 (err), error-code::internal-error (36)
          view.setUint8(p, 1);
          view.setUint8(p + 4, 36);
          view.setUint8(p + 8, 1);
          view.setUint32(p + 12, ptr, true);
          view.setUint32(p + 16, len, true);
        }),
    };
  }

  #httpServerStubImports() {
    const cm = this.#cm;
    const unsupportedErr = (retptr) => {
      const {ptr, len} = cm.writeString(
        'http-server is not supported in the browser runtime',
      );
      const view = new DataView(cm.memory.buffer);
      const p = retptr >>> 0;
      view.setUint8(p, 1);
      view.setUint32(p + 4, ptr, true);
      view.setUint32(p + 8, len, true);
    };
    return {
      '[static]server.create': (_addrPtr, _addrLen, _port, retptr) => {
        unsupportedErr(retptr);
      },
      '[method]server.port': () => 0,
      '[method]server.close': () => {},
      '[method]server.listen': () => {
        const s = cm.createHostTypedReadableStream(8, () => {});
        cm.closeHostTypedStream(s);
        return s;
      },
      '[static]response-writer.respond': () => {},
      '[static]response-writer.complete-text': () => {},
    };
  }

  #secretsStubImports() {
    const cm = this.#cm;
    const unsupportedErr = (retptr) => {
      const {ptr, len} = cm.writeString(
        'secrets host interface is not supported in the browser runtime',
      );
      const view = new DataView(cm.memory.buffer);
      const p = retptr >>> 0;
      view.setUint8(p, 1);
      view.setUint32(p + 4, ptr, true);
      view.setUint32(p + 8, len, true);
    };
    return {
      'write-private': (_pPtr, _pLen, _cPtr, _cLen, retptr) => {
        unsupportedErr(retptr);
      },
      'read-hidden': (_pPtr, _pLen, retptr) => {
        unsupportedErr(retptr);
      },
    };
  }

  #permissionsStubImports() {
    const cm = this.#cm;
    const unsupportedErr = (retptr) => {
      const {ptr, len} = cm.writeString(
        'zena:host/permissions is not enabled in this runner',
      );
      const view = new DataView(cm.memory.buffer);
      const p = retptr >>> 0;
      view.setUint8(p, 1);
      view.setUint32(p + 4, ptr, true);
      view.setUint32(p + 8, len, true);
    };
    return {
      'is-executable': (_pPtr, _pLen, retptr) => {
        unsupportedErr(retptr);
      },
      'set-executable': (_pPtr, _pLen, _exec, retptr) => {
        unsupportedErr(retptr);
      },
    };
  }

  #wasmRunStubImports() {
    const cm = this.#cm;
    return {
      precompile: () => {},
      '[static]run.from-path': () => cm.registerResource('wasm-run', {}),
      '[static]run.from-bytes': () => cm.registerResource('wasm-run', {}),
      '[method]run.wait': (_self, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          const {ptr, len} = cm.writeString(
            'zena:wasm/run is not enabled in this runner',
          );
          const view = new DataView(cm.memory.buffer);
          const p = resultsPtr >>> 0;
          // result<run-result, string> -> err(string)
          view.setUint8(p, 1);
          view.setUint32(p + 4, ptr, true);
          view.setUint32(p + 8, len, true);
        }),
    };
  }

  #wasmVfsStubImports() {
    const cm = this.#cm;
    return {
      '[static]bridge.create': () => cm.registerResource('wasm-vfs-bridge', {}),
      '[method]bridge.id': () => 0n,
      '[method]bridge.next-request': (_self, resultsPtr) =>
        cm.startSubtask(Promise.resolve(), () => {
          new DataView(cm.memory.buffer).setUint8(resultsPtr >>> 0, 0);
        }),
      '[method]bridge.close': () => {},
      '[method]bridge.respond-ok': () => {},
      '[method]bridge.respond-error': () => {},
      '[method]bridge.respond-bytes': () => {},
      '[method]bridge.respond-stat': () => {},
      '[method]bridge.respond-entries': () => {},
    };
  }
}

/**
 * Convenience helper: run a CLI component to completion and capture UTF-8
 * stdout and stderr strings.
 *
 * @param {Uint8Array | ArrayBuffer | Awaited<ReturnType<typeof parseZenaFxComponent>>} componentOrParsed
 * @param {ConstructorParameters<typeof WasiCliRunner>[0] & {stdin?: string | Uint8Array}} [options]
 */
export const runWasiCli = async (componentOrParsed, options = {}) => {
  const decoderOut = new TextDecoder();
  const decoderErr = new TextDecoder();
  let stdout = '';
  let stderr = '';
  const runner = new WasiCliRunner({
    ...options,
    onStdout: (chunk) => {
      stdout += decoderOut.decode(chunk, {stream: true});
      options.onStdout?.(chunk);
    },
    onStderr: (chunk) => {
      stderr += decoderErr.decode(chunk, {stream: true});
      options.onStderr?.(chunk);
    },
  });
  if (options.stdin !== undefined) {
    runner.writeStdin(options.stdin);
    runner.closeStdin();
  }
  const result = await runner.run(componentOrParsed);
  stdout += decoderOut.decode();
  stderr += decoderErr.decode();
  return {
    ...result,
    stdout,
    stderr,
  };
};

export {MemoryFileSystem};
