/**
 * Runtime WebAssembly Component Model Async host for ZenaFX components in the
 * browser (and Node.js v26+).
 *
 * Loads unmodified ZenaFX `.wasm` components (`cards.wasm`, `button.wasm`,
 * `counter.wasm`, `scroll.wasm`, `styles.wasm`, `terminal.wasm`, `shell.wasm`,
 * etc.), runs the ZenaFX platform component (`platform.wasm`) over the wasm32
 * `RenderEngine` (`RenderCore`), shares `CmAsyncRuntime` for the Component
 * Model Async protocol, bridges `zenafx:host/{scene,style,events}` to
 * `PlatformRuntime`, and optionally grants `wasi:filesystem/*`,
 * `wasi:cli/environment`, and `zena:wasm/*` capabilities when explicitly
 * enabled.
 */

import {
  writeDelivery,
  writeKeyDelivery,
  writeSnapshottedOptStyleValue,
} from './cabi.js';
import {CmAsyncRuntime} from './cm-async.js';
import {parseZenaFxComponent} from './component-parser.js';
import {PlatformModule} from './platform-runtime.js';
import {WasiFilesystemHost} from './wasi-fs.js';
import {WasiHttpHost} from './wasi-http.js';
import {WasmHost} from './wasm-host.js';

const DEFAULT_ANSWER = {
  stopPropagation: false,
  preventDefault: false,
  capture: false,
};

const isShortcut = (event, letter) => {
  const m = event.modifiers ?? {};
  return (
    Boolean(event.down) &&
    (Boolean(m.control) || Boolean(m.meta)) &&
    !m.alt &&
    typeof event.key === 'string' &&
    event.key.length === 1 &&
    event.key.toLowerCase() === letter
  );
};

const createMemoryClipboard = () => {
  let value = null;
  return {
    read: () => value,
    write: (text) => {
      value = String(text);
    },
  };
};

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
    return [
      {guestPath: '/', rootPath: '/', backend: options.fs, readOnly: false},
    ];
  }
  return [];
};

/**
 * Runs one isolated ZenaFX WebAssembly component instance connected to a
 * `RenderEngine` (`RenderCore`) via `PlatformRuntime` (`platform.wasm`).
 */
export class ZenaFxComponentRunner {
  /** @type {import('./engine-bridge.js').RenderEngine} */
  #engine;
  /** @type {PlatformModule | null} */
  #platformModule;
  /** @type {import('./platform-runtime.js').PlatformRuntime | null} */
  #platform = null;
  #onWake;
  #onStdout;
  #onStderr;
  #onTrap;
  #clipboard;
  #disposed = false;

  /** @type {CmAsyncRuntime} */
  #cm;
  /** @type {WasiFilesystemHost | null} */
  #fsHost = null;
  /** @type {WasiHttpHost} */
  #httpHost;
  /** @type {WasmHost | null} */
  #wasmHost = null;
  /** @type {boolean} */
  #allowWasm;
  /** @type {boolean} */
  #allowEnv;
  /** @type {string[]} */
  #args;
  /** @type {Array<[string, string]>} */
  #env;

  #nextListenerId = 1;
  /** @type {Map<number, {streamHandle: number, pendingAnswers: Set<Function>}>} */
  #listeners = new Map();
  /** @type {Map<number, number>} watcherId -> streamHandle */
  #watcherToStream = new Map();
  /** @type {Map<number, number>} nodeId -> streamHandle */
  #overlayToStream = new Map();
  /** @type {Set<Function>} */
  #allPendingAnswers = new Set();

  // Delivery queue (sequential across inputs, matching native `Worker`)
  /** @type {Array<{type: 'pointer', batches: Array<{stopsWhenHandled: boolean, calls: Array<{listener: number, event: any}>}>} | {type: 'key', event: any, listeners: number[], defaultAction: number}>} */
  #deliveryQueue = [];
  #delivering = false;
  #undelivered = 0;
  #deliveryIdleResolvers = [];

  // Telemetry & lifecycle
  #guestEntries = 0;
  #eventsDelivered = 0;
  #ready = false;
  #readyResolve = () => {};
  #readyReject = () => {};
  #readyPromise;

  /**
   * @param {import('./engine-bridge.js').RenderEngine} engine
   * @param {{
   *   onWake?: () => void,
   *   clipboard?: {read: () => string | null, write: (text: string) => void},
   *   platformModule?: PlatformModule | null,
   *   allowWasm?: boolean,
   *   mounts?: Array<{guestPath?: string, guest?: string, rootPath?: string, root?: string, backend: any, readOnly?: boolean}>,
   *   fs?: any,
   *   args?: string[],
   *   env?: Record<string, string> | Map<string, string> | Array<[string, string]>,
   *   allowedHttpHosts?: string[],
   *   httpRegistry?: import('./wasi-http.js').HttpServerRegistry | null,
   *   httpClientSend?: ((req: any) => Promise<any>) | null,
   *   workerFactory?: (() => any) | null,
   *   useWorker?: boolean,
   * }} [options]
   */
  constructor(engine, options = {}) {
    this.#engine = engine;
    this.#platformModule =
      options.platformModule ?? engine.platformModule ?? null;
    this.#onWake = options.onWake ?? (() => {});
    this.#onStdout = options.onStdout ?? null;
    this.#onStderr = options.onStderr ?? null;
    this.#onTrap = options.onTrap ?? null;
    this.#clipboard = options.clipboard ?? createMemoryClipboard();

    this.#readyPromise = new Promise((resolve, reject) => {
      this.#readyResolve = resolve;
      this.#readyReject = reject;
    });
    // Prevent unhandled rejection warnings if a trap happens after `ready()`.
    this.#readyPromise.catch(() => {});

    this.#cm = new CmAsyncRuntime({
      onTrap: (err) => {
        const error = err instanceof Error ? err : new Error(String(err));
        if (!this.#ready) {
          this.#readyReject(error);
        }
        this.#onTrap?.(error);
      },
    });

    const mounts = normalizeMounts(options);
    this.#allowWasm = Boolean(options.allowWasm);
    this.#args = (options.args ?? []).map(String);
    this.#env = normalizeEnv(options.env);
    this.#allowEnv =
      this.#allowWasm ||
      mounts.length > 0 ||
      options.args !== undefined ||
      options.env !== undefined;

    if (mounts.length > 0) {
      this.#fsHost = new WasiFilesystemHost(this.#cm, mounts);
    }
    const allowedHttpHosts = Array.isArray(options.allowedHttpHosts)
      ? options.allowedHttpHosts.map(String)
      : [];
    this.#httpHost = new WasiHttpHost(this.#cm, {
      registry: options.httpRegistry ?? null,
      clientSend: options.httpClientSend ?? null,
      allowExternalFetch: allowedHttpHosts.length > 0,
      allowedHosts: allowedHttpHosts,
    });
    if (this.#allowWasm) {
      this.#wasmHost = new WasmHost(this.#cm, {
        fsHost: this.#fsHost,
        parentEnv: this.#env,
        workerFactory: options.workerFactory ?? null,
        useWorker: options.useWorker ?? true,
        httpRegistry: options.httpRegistry ?? null,
        lazyBinaryLoader: options.lazyBinaryLoader ?? null,
      });
    }
  }

  get clipboard() {
    return this.#clipboard;
  }

  get guestEntries() {
    return this.#guestEntries;
  }

  get eventsDelivered() {
    return this.#eventsDelivered;
  }

  get undelivered() {
    return this.#undelivered;
  }

  get isReady() {
    return this.#ready;
  }

  waitForDeliveries() {
    if (this.#undelivered === 0) return Promise.resolve();
    return new Promise((resolve) => {
      this.#deliveryIdleResolvers.push(resolve);
    });
  }

  /**
   * Instantiate and start an unmodified ZenaFX `.wasm` component, resolving
   * once the component calls `zenafx:host/scene.ready()`.
   *
   * @param {Uint8Array | ArrayBuffer} componentBytes
   */
  async load(componentBytes) {
    // 0. Instantiate the platform component over `RenderEngine` (`RenderCore`).
    const platformMod = this.#platformModule;
    if (platformMod === null) {
      throw new Error(
        'Missing platform.wasm: pass `platformBytes` to `RenderEngineModule.compile(engineBytes, platformBytes)` or `platformModule` to `ZenaFxComponentRunner`',
      );
    }
    this.#platform = await platformMod.instantiate(this.#engine);

    const parsed = await parseZenaFxComponent(componentBytes);

    // 1. Instantiate the embedded `zena:runtime` linear memory module.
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

    // 2. Build fresh per-instance capability imports for the app core module.
    const importObject = this.#buildImports(parsed.appImports, runtimeExports);

    // 3. Instantiate the app core module.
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

    // 4. Invoke the component entry (`main`).
    this.#guestEntries += 1;
    this.#cm.startEntry(entryFn);

    if (!this.#ready) {
      await Promise.race([
        this.#readyPromise,
        new Promise((_, reject) =>
          setTimeout(
            () =>
              reject(
                new Error(
                  'ZenaFX component did not call `zenafx:host/scene.ready()` within 10s',
                ),
              ),
            10_000,
          ),
        ),
      ]);
    }
  }

  #buildImports(appImports, runtimeExports) {
    /** @type {Record<string, Record<string, any>>} */
    const imports = {};
    const ensureNs = (ns) => {
      if (!imports[ns]) imports[ns] = {};
      return imports[ns];
    };

    /** @type {Record<string, Record<string, any>>} */
    const providers = {
      'zenafx:host/scene@0.1.0': this.#sceneImports(),
      'zenafx:host/style@0.1.0': this.#styleImports(),
      'zenafx:host/events@0.1.0': this.#eventsImports(),
      'zenafx:host/embed@0.1.0': this.#embedImports(),
      'wasi:clocks/monotonic-clock@0.3.0': this.#clockImports(),
      'wasi:clocks/system-clock@0.3.0': this.#systemClockImports(),
      'wasi:http/types@0.3.0': this.#httpHost.typesImports(),
      'wasi:http/client@0.3.0': this.#httpHost.clientImports(),
      'zena:host/stack-trace@1.0.0': this.#stackTraceImports(),
      'wasi:cli/stdout@0.3.0': this.#outputImports((bytes) => {
        if (this.#onStdout) {
          this.#onStdout(bytes);
        } else {
          console.log(new TextDecoder().decode(bytes));
        }
      }),
      'wasi:cli/stderr@0.3.0': this.#outputImports((bytes) => {
        if (this.#onStderr) {
          this.#onStderr(bytes);
        } else {
          console.error(new TextDecoder().decode(bytes));
        }
      }),
    };

    if (this.#allowEnv) {
      providers['wasi:cli/environment@0.3.0'] = this.#environmentImports();
    }
    if (this.#fsHost !== null) {
      providers['wasi:filesystem/preopens@0.3.0'] =
        this.#fsHost.preopensImports();
      providers['wasi:filesystem/types@0.3.0'] = this.#fsHost.typesImports();
    }
    if (this.#wasmHost !== null) {
      Object.assign(providers, this.#wasmHost.allImports());
    }

    const canonHooks = {
      onResourceDrop: (name, handle) => {
        if (name === 'resource.drop#zenafx:host/scene@0.1.0#node') {
          if (this.#platform?.dropNode(handle)) {
            this.#afterSceneMutation();
          }
        } else {
          this.#httpHost.onResourceDrop(name, handle);
        }
      },
    };

    for (const desc of appImports) {
      const ns = ensureNs(desc.module);
      if (desc.module === 'zena:runtime') {
        if (!(desc.name in runtimeExports)) {
          throw new Error(`Missing zena:runtime export '${desc.name}'`);
        }
        ns[desc.name] = runtimeExports[desc.name];
      } else if (desc.module === 'canon') {
        ns[desc.name] = this.#cm.resolveCanonBuiltin(desc.name, canonHooks);
      } else if (desc.module in providers) {
        const impl = providers[desc.module];
        if (!(desc.name in impl)) {
          throw new Error(`Unsupported ${desc.module} import '${desc.name}'`);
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
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
    };
  }

  #createEventStream(kind, listenerId) {
    const pendingAnswers = new Set();
    const streamHandle = this.#cm.createHostTypedReadableStream(
      0,
      (mem, realloc, ptr, item) => {
        let replyHandle = null;
        if (item.answered !== null) {
          const answered = item.answered;
          const entry = {
            stopPropagation: false,
            preventDefault: false,
            capture: false,
          };
          replyHandle = this.#cm.registerResource('reply', entry, (e) => {
            pendingAnswers.delete(answered);
            this.#allPendingAnswers.delete(answered);
            answered({
              stopPropagation: e.stopPropagation,
              preventDefault: e.preventDefault,
              capture: e.capture,
            });
          });
        }
        if (kind === 'key') {
          if (realloc === null) {
            throw new Error('Guest component has no realloc for key delivery');
          }
          writeKeyDelivery(mem, realloc, ptr, item.event, replyHandle ?? 0);
        } else {
          writeDelivery(mem, ptr, item.event, replyHandle);
        }
      },
      () => {
        for (const answered of pendingAnswers) {
          this.#allPendingAnswers.delete(answered);
          answered(DEFAULT_ANSWER);
        }
        pendingAnswers.clear();
        this.#listeners.delete(listenerId);
        this.#platform?.unlisten(listenerId);
      },
    );
    this.#listeners.set(listenerId, {streamHandle, pendingAnswers});
    return streamHandle;
  }

  #sceneImports() {
    const cm = this.#cm;
    return {
      ready: () => {
        if (!this.#ready) {
          this.#ready = true;
          this.#readyResolve();
        }
        this.#onWake();
      },

      root: () => this.#platform.root(),

      'create-node': () => this.#platform.createNode(),

      '[method]node.render': (
        node,
        templateTag,
        templateId,
        nodesPtr,
        nodesLen,
        bindingsPtr,
        bindingsLen,
        holesPtr,
        holesLen,
      ) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.renderFromGuest(
          cm.memory,
          node,
          templateTag,
          templateId,
          nodesPtr,
          nodesLen,
          bindingsPtr,
          bindingsLen,
          holesPtr,
          holesLen,
        );
        this.#afterSceneMutation();
      },

      '[method]node.content': (node, slot, count, retptr) => {
        if (cm.memory === null || cm.realloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        const ids = this.#platform.content(node, slot, count);
        this.#afterSceneMutation();
        if (ids === null) {
          throw new Error(`a node has no slot ${slot}`);
        }
        const byteLen = ids.length * 4;
        const listPtr = byteLen > 0 ? cm.allocBytes(byteLen, 4) : 0;
        const view = new DataView(cm.memory.buffer);
        for (let i = 0; i < ids.length; i++) {
          view.setUint32(listPtr + i * 4, ids[i] >>> 0, true);
        }
        view.setUint32(retptr, listPtr, true);
        view.setUint32(retptr + 4, ids.length, true);
      },

      '[method]node.set-slot': (node, slot, listPtr, listLen) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const ok = this.#platform.setSlotFromGuest(
          cm.memory,
          node,
          slot,
          listPtr,
          listLen,
        );
        if (!ok) {
          throw new Error(`could not set slot ${slot} on node`);
        }
        this.#afterSceneMutation();
      },

      '[method]node.listen-pointer': (node, target, kind, scope, phase) => {
        const listenerId = this.#nextListenerId++;
        const ok = this.#platform.listenPointer(
          node,
          target,
          listenerId,
          kind,
          scope,
          phase,
        );
        if (!ok) {
          throw new Error(
            `a node shows no template with a position ${target} to listen at`,
          );
        }
        return this.#createEventStream('pointer', listenerId);
      },

      '[method]node.listen-keys': (node, target, phase) => {
        const listenerId = this.#nextListenerId++;
        const ok = this.#platform.listenKeys(node, target, listenerId, phase);
        if (!ok) {
          throw new Error(
            `a node shows no template with a position ${target} to listen at`,
          );
        }
        return this.#createEventStream('key', listenerId);
      },

      '[method]node.selection': (node, target, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const sel = this.#platform.selection(node, target);
        const view = new DataView(cm.memory.buffer);
        if (sel === null) {
          view.setUint32(retptr, 0, true);
          view.setUint32(retptr + 4, 0, true);
          view.setUint32(retptr + 8, 0, true);
        } else {
          view.setUint32(retptr, 1, true);
          view.setUint32(retptr + 4, sel.anchor >>> 0, true);
          view.setUint32(retptr + 8, sel.focus >>> 0, true);
        }
      },

      '[method]node.select': (node, target, anchor, focus) => {
        const ok = this.#platform.select(node, target, anchor, focus);
        if (!ok) {
          throw new Error(
            `a node shows no template with text at position ${target} to select in`,
          );
        }
        this.#afterSceneMutation();
      },

      '[method]node.set-scroll': (node, target, x, y) => {
        const ok = this.#platform.setScroll(node, target, x, y);
        if (!ok) {
          throw new Error(
            `a node shows no template position ${target} to scroll`,
          );
        }
        this.#afterSceneMutation();
      },

      '[method]node.focus': (node, target) => {
        const ok = this.#platform.focus(node, target);
        if (ok) {
          this.#afterSceneMutation();
        }
        return ok ? 1 : 0;
      },

      blur: () => {
        this.#platform.blur();
        this.#afterSceneMutation();
      },

      '[method]node.show-overlay': (argsPtr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const {node, ok} = this.#platform.showOverlayFromGuest(
          cm.memory,
          argsPtr,
        );
        const prev = this.#overlayToStream.get(node);
        if (prev !== undefined) {
          this.#overlayToStream.delete(node);
          cm.closeHostTypedStream(prev);
        }
        const streamHandle = cm.createHostTypedReadableStream(
          1,
          (mem, _realloc, ptr, reason) => {
            new Uint8Array(mem.buffer)[ptr >>> 0] = reason & 0xff;
          },
          () => {
            if (this.#overlayToStream.get(node) === streamHandle) {
              this.#overlayToStream.delete(node);
            }
          },
        );
        if (ok) {
          this.#overlayToStream.set(node, streamHandle);
          this.#afterSceneMutation();
        } else {
          cm.closeHostTypedStream(streamHandle);
        }
        return streamHandle;
      },

      '[method]node.hide-overlay': (node) => {
        this.#platform.hideOverlay(node);
        const streamHandle = this.#overlayToStream.get(node);
        if (streamHandle !== undefined) {
          this.#overlayToStream.delete(node);
          cm.closeHostTypedStream(streamHandle);
        }
        this.#afterSceneMutation();
      },

      '[method]node.set-text-spans': (node, target, ptr, len) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.setTextSpansFromGuest(cm.memory, node, target, ptr, len);
        this.#afterSceneMutation();
      },

      '[method]node.set-text-decorations': (node, target, ptr, len) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.setTextDecorationsFromGuest(
          cm.memory,
          node,
          target,
          ptr,
          len,
        );
        this.#afterSceneMutation();
      },

      '[method]node.set-text-carets': (node, target, ptr, len) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.setTextCaretsFromGuest(
          cm.memory,
          node,
          target,
          ptr,
          len,
        );
        this.#afterSceneMutation();
      },

      '[method]node.text-index-at': (node, target, x, y) =>
        this.#platform.textIndexAt(node, target, x, y),

      '[method]node.text-caret-rect': (node, target, offset, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const rect = this.#platform.textCaretRect(node, target, offset);
        const view = new DataView(cm.memory.buffer);
        if (rect === null) {
          view.setUint8(retptr, 0);
        } else {
          view.setUint8(retptr, 1);
          view.setFloat32(retptr + 4, rect.x, true);
          view.setFloat32(retptr + 8, rect.y, true);
          view.setFloat32(retptr + 12, rect.width, true);
          view.setFloat32(retptr + 16, rect.height, true);
        }
      },

      '[method]node.text-range-rects': (node, target, start, end, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const rects = this.#platform.textRangeRects(node, target, start, end);
        const byteLen = rects.length * 16;
        const listPtr = byteLen > 0 ? cm.allocBytes(byteLen, 4) : 0;
        const view = new DataView(cm.memory.buffer);
        for (let i = 0; i < rects.length; i++) {
          const r = rects[i];
          const o = listPtr + i * 16;
          view.setFloat32(o, r.x, true);
          view.setFloat32(o + 4, r.y, true);
          view.setFloat32(o + 8, r.width, true);
          view.setFloat32(o + 12, r.height, true);
        }
        view.setUint32(retptr, listPtr, true);
        view.setUint32(retptr + 4, rects.length, true);
      },

      '[method]node.text-move-line': (
        node,
        target,
        offset,
        delta,
        hasPref,
        prefX,
      ) =>
        this.#platform.textMoveLine(
          node,
          target,
          offset,
          delta,
          hasPref !== 0,
          prefX,
        ),

      '[method]node.text-word-bounds': (node, target, offset, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const r = this.#platform.textWordBounds(node, target, offset);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr, r.start >>> 0, true);
        view.setUint32(retptr + 4, r.end >>> 0, true);
      },

      '[method]node.set-mark': (node, target, markPtr, markLen) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.setMarkFromGuest(
          cm.memory,
          node,
          target,
          markPtr,
          markLen,
        );
      },

      '[method]node.logical-id': (node, target, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.resolveLogicalToGuest(cm.memory, node, target, retptr);
      },

      'node-children': (id, retptr) => {
        if (cm.memory === null || cm.realloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        this.#platform.logicalChildrenToGuest(
          cm.memory,
          cm.realloc,
          id,
          retptr,
        );
      },

      'find-nodes': (root, hasMark, markPtr, markLen, retptr) => {
        if (cm.memory === null || cm.realloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        this.#platform.findLogicalNodesFromGuest(
          cm.memory,
          cm.realloc,
          root,
          hasMark !== 0,
          markPtr,
          markLen,
          retptr,
        );
      },

      'get-node-metrics': (id, hasRel, rel, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.logicalNodeMetricsToGuest(
          cm.memory,
          id,
          hasRel !== 0,
          rel,
          retptr,
        );
      },

      'get-text-metrics': (id, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.logicalTextMetricsToGuest(cm.memory, id, retptr);
      },

      'create-image': (bytesPtr, bytesLen, retptr) => {
        if (cm.memory === null || cm.realloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        this.#platform.createImageFromGuest(
          cm.memory,
          cm.realloc,
          bytesPtr,
          bytesLen,
          retptr,
        );
      },

      'drop-image': (id) => {
        this.#platform.dropImage(id);
        this.#afterSceneMutation();
      },

      'image-size': (id, retptr) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const sz = this.#platform.imageSize(id);
        const view = new DataView(cm.memory.buffer);
        if (sz === null) {
          view.setUint8(retptr, 0);
        } else {
          view.setUint8(retptr, 1);
          view.setFloat32(retptr + 4, sz.width, true);
          view.setFloat32(retptr + 8, sz.height, true);
        }
      },
    };
  }

  #styleImports() {
    const cm = this.#cm;
    return {
      'define-property': (kind, inherits) =>
        this.#platform.defineProperty(kind, inherits !== 0),

      'define-attribute': (kind) => this.#platform.defineAttribute(kind),

      'define-stylesheet': (id, condsPtr, condsLen, rulesPtr, rulesLen) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.defineStylesheetFromGuest(
          cm.memory,
          id,
          condsPtr,
          condsLen,
          rulesPtr,
          rulesLen,
        );
        this.#afterSceneMutation();
      },

      'attach-stylesheet': (node, target, sheet, reach) => {
        const ok = this.#platform.attachStylesheet(node, target, sheet, reach);
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'detach-stylesheet': (node, target, sheet) => {
        const ok = this.#platform.detachStylesheet(node, target, sheet);
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'set-flag': (node, target, key, value) => {
        const ok = this.#platform.setFlag(node, target, key, value !== 0);
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'set-state': (node, target, state, value) => {
        const ok = this.#platform.setState(node, target, state, value !== 0);
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'set-forced-states': (
        node,
        target,
        hasHovered,
        hovered,
        hasPressed,
        pressed,
        hasFocused,
        focused,
        subtree,
      ) => {
        const ok = this.#platform.setForcedStates(
          node,
          target,
          hasHovered !== 0,
          hovered !== 0,
          hasPressed !== 0,
          pressed !== 0,
          hasFocused !== 0,
          focused !== 0,
          subtree !== 0,
        );
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'set-number': (node, target, key, hasVal, val) => {
        const ok = this.#platform.setNumber(
          node,
          target,
          key,
          hasVal !== 0,
          val,
        );
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'set-declarations': (node, target, declsPtr, declsLen) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const ok = this.#platform.setDeclarationsFromGuest(
          cm.memory,
          node,
          target,
          declsPtr,
          declsLen,
        );
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'set-scope-owner': (node, owner) => {
        const ok = this.#platform.setScopeOwner(node, owner);
        if (ok) this.#afterSceneMutation();
        return ok ? 1 : 0;
      },

      'resolved-property': (node, target, keyTag, keyVal, retptr) => {
        if (cm.memory === null || cm.realloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        this.#platform.resolvedPropertyToGuest(
          cm.memory,
          cm.realloc,
          node,
          target,
          keyTag,
          keyVal,
          retptr,
        );
      },

      'watch-condition': (node, target, condsPtr, condsLen, root) => {
        if (cm.memory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const watcherId = this.#nextListenerId++;
        const initial = this.#platform.watchConditionFromGuest(
          cm.memory,
          node,
          target,
          watcherId,
          condsPtr,
          condsLen,
          root,
        );
        if (initial === null) {
          throw new Error(`a node has no position ${target} to watch`);
        }
        const streamHandle = cm.createHostTypedReadableStream(
          0,
          (mem, _realloc, ptr, item) => {
            new Uint8Array(mem.buffer)[ptr >>> 0] = item ? 1 : 0;
          },
          () => {
            this.#watcherToStream.delete(watcherId);
            this.#platform?.unwatch(watcherId);
          },
        );
        cm.pushHostTypedStream(streamHandle, initial);
        this.#watcherToStream.set(watcherId, streamHandle);
        return streamHandle;
      },

      'watch-property': (node, target, keyTag, keyVal) => {
        const watcherId = this.#nextListenerId++;
        const initial = this.#platform.watchProperty(
          node,
          target,
          watcherId,
          keyTag,
          keyVal,
        );
        const streamHandle = cm.createHostTypedReadableStream(
          0,
          (mem, realloc, ptr, item) => {
            if (realloc === null) {
              throw new Error(
                'Guest component has no realloc for property stream',
              );
            }
            writeSnapshottedOptStyleValue(mem, realloc, ptr >>> 0, item);
          },
          () => {
            this.#watcherToStream.delete(watcherId);
            this.#platform?.unwatch(watcherId);
          },
        );
        cm.pushHostTypedStream(streamHandle, initial);
        this.#watcherToStream.set(watcherId, streamHandle);
        return streamHandle;
      },
    };
  }

  #eventsImports() {
    const cm = this.#cm;
    return {
      '[method]reply.stop-propagation': (replyHandle) => {
        const entry = cm.getResource(replyHandle, 'reply');
        if (entry) entry.stopPropagation = true;
      },
      '[method]reply.prevent-default': (replyHandle) => {
        const entry = cm.getResource(replyHandle, 'reply');
        if (entry) entry.preventDefault = true;
      },
      '[method]reply.capture': (replyHandle) => {
        const entry = cm.getResource(replyHandle, 'reply');
        if (entry) entry.capture = true;
      },
    };
  }

  #clockImports() {
    const cm = this.#cm;
    const nowNs = () => BigInt(Math.round(performance.now() * 1_000_000));
    return {
      now: nowNs,
      'get-resolution': () => 1_000_000n,
      'wait-for': (durationNs) => {
        const ms = Number(BigInt.asUintN(64, durationNs)) / 1_000_000;
        return cm.startTimerSubtask(Math.max(0, ms));
      },
      'wait-until': (whenNs) => {
        const diffMs = Number(BigInt.asUintN(64, whenNs) - nowNs()) / 1_000_000;
        return cm.startTimerSubtask(Math.max(0, diffMs));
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

  #stackTraceImports() {
    const cm = this.#cm;
    return {
      capture: (retptr) => {
        const view = new DataView(cm.memory.buffer);
        const p = retptr >>> 0;
        view.setUint32(p, 0, true);
        view.setUint32(p + 4, 0, true);
      },
    };
  }

  #embedImports() {
    const cm = this.#cm;
    const writeUnsupported = (retptr) => {
      const {ptr, len} = cm.writeString(
        'zenafx:host/embed is not supported in browser mode',
      );
      const view = new DataView(cm.memory.buffer);
      const p = retptr >>> 0;
      view.setUint8(p, 1);
      view.setUint32(p + 4, ptr, true);
      view.setUint32(p + 8, len, true);
    };
    return {
      'has-cached': () => 0,
      'mount-bytes': (
        _viewport,
        _wasmPtr,
        _wasmLen,
        _initPtr,
        _initLen,
        _titleTag,
        _titlePtr,
        _titleLen,
        retptr,
      ) => {
        writeUnsupported(retptr);
      },
      'mount-cached': (
        _viewport,
        _shaPtr,
        _shaLen,
        _initPtr,
        _initLen,
        _titleTag,
        _titlePtr,
        _titleLen,
        retptr,
      ) => {
        writeUnsupported(retptr);
      },
      '[method]embedded-app.messages': () => {
        const empty = cm.createHostTypedReadableStream(8, () => {});
        cm.closeHostTypedStream(empty);
        return empty;
      },
      '[method]embedded-app.send': (
        _selfHandle,
        _payloadPtr,
        _payloadLen,
        resultsPtr,
      ) =>
        cm.startSubtask(Promise.resolve(false), () => {
          new DataView(cm.memory.buffer).setUint8(resultsPtr >>> 0, 0);
        }),
      '[method]embedded-app.wait': (_selfHandle, resultsPtr) =>
        cm.startSubtask(Promise.resolve(null), () => {
          const view = new DataView(cm.memory.buffer);
          const p = resultsPtr >>> 0;
          view.setUint8(p, 1); // ExitKind.Closed
          view.setInt32(p + 4, 1, true);
          view.setUint8(p + 8, 0); // summary = None
          view.setUint32(p + 20, 0, true); // message ptr
          view.setUint32(p + 24, 0, true); // message len
        }),
      '[method]embedded-app.close': () => {},
    };
  }

  #outputImports(onChunk) {
    const cm = this.#cm;
    return {
      'write-via-stream': (dataStreamHandle) => {
        const futureHandle = cm.createHostFuture((mem, _realloc, ptr) => {
          new DataView(mem.buffer).setUint8(ptr >>> 0, 0);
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

  #flushWatcherUpdates() {
    if (this.#platform === null) return;
    const updates = this.#platform.takeWatcherUpdates();
    for (const u of updates) {
      const streamHandle = this.#watcherToStream.get(u.watcher);
      if (streamHandle === undefined) continue;
      if (u.kind === 'ended') {
        this.#watcherToStream.delete(u.watcher);
        this.#cm.closeHostTypedStream(streamHandle);
      } else {
        const val = u.kind === 'condition' ? u.holds : u.value;
        this.#cm.pushHostTypedStream(streamHandle, val);
      }
    }
    const dismissals = this.#platform.takeOverlayDismissals();
    for (const d of dismissals) {
      const streamHandle = this.#overlayToStream.get(d.node);
      if (streamHandle === undefined) continue;
      this.#cm.pushHostTypedStream(streamHandle, d.reason);
    }
  }

  #afterSceneMutation() {
    const ended = this.#platform.takeEndedListeners();
    for (const listenerId of ended) {
      this.#endListener(listenerId);
    }
    this.#flushWatcherUpdates();
    this.#onWake();
  }

  #endListener(listenerId) {
    const entry = this.#listeners.get(listenerId);
    if (!entry) return;
    this.#listeners.delete(listenerId);
    this.#cm.closeHostTypedStream(entry.streamHandle);
  }

  #offerToListener(listenerId, event, answered) {
    const entry = this.#listeners.get(listenerId);
    if (!entry) return false;
    if (answered !== null) {
      entry.pendingAnswers.add(answered);
      this.#allPendingAnswers.add(answered);
    }
    const pushed = this.#cm.pushHostTypedStream(entry.streamHandle, {
      event,
      answered,
    });
    if (!pushed) {
      if (answered !== null) {
        entry.pendingAnswers.delete(answered);
        this.#allPendingAnswers.delete(answered);
      }
      return false;
    }
    this.#eventsDelivered += 1;
    return true;
  }

  handOver(deliveries) {
    if (this.#disposed || deliveries.length === 0) return;
    this.#enqueueDelivery({type: 'pointer', batches: deliveries});
  }

  #enqueueDelivery(item) {
    if (this.#disposed) return;
    this.#undelivered += 1;
    this.#deliveryQueue.push(item);
    if (!this.#delivering) {
      this.#drainDeliveries();
    }
  }

  async #drainDeliveries() {
    this.#delivering = true;
    try {
      while (!this.#disposed && this.#deliveryQueue.length > 0) {
        const item = this.#deliveryQueue.shift();
        if (item.type === 'pointer') {
          for (const delivery of item.batches) {
            for (const call of delivery.calls) {
              if (this.#disposed) return;
              if (!delivery.stopsWhenHandled) {
                this.#offerToListener(call.listener, call.event, null);
                continue;
              }
              let resolveAnswer;
              const answeredPromise = new Promise((resolve) => {
                resolveAnswer = resolve;
              });
              const offered = this.#offerToListener(
                call.listener,
                call.event,
                resolveAnswer,
              );
              if (!offered) continue;
              const answer = await answeredPromise;
              if (answer.capture) {
                if (this.#platform.captureListener(call.listener)) {
                  this.#flushWatcherUpdates();
                  this.#onWake();
                }
              }
              if (answer.stopPropagation) break;
            }
          }
        } else if (item.type === 'key') {
          let prevented = false;
          for (const listenerId of item.listeners) {
            if (this.#disposed) return;
            let resolveAnswer;
            const answeredPromise = new Promise((resolve) => {
              resolveAnswer = resolve;
            });
            const offered = this.#offerToListener(
              listenerId,
              item.event,
              resolveAnswer,
            );
            if (!offered) continue;
            const answer = await answeredPromise;
            prevented = prevented || answer.preventDefault;
            if (answer.stopPropagation) break;
          }
          if (!prevented && !this.#disposed && item.defaultAction !== 0) {
            if (this.#platform.actOnKeyDefault(item.defaultAction)) {
              this.#flushWatcherUpdates();
              this.#onWake();
            }
          }
        }
        this.#undelivered -= 1;
        if (this.#undelivered === 0) {
          const resolvers = this.#deliveryIdleResolvers.splice(0);
          for (const r of resolvers) r();
        }
      }
    } finally {
      this.#delivering = false;
    }
  }

  setModifiers(modifiers) {
    this.#platform?.setModifiers(modifiers);
  }

  setEnv(env) {
    if (!this.#platform) return false;
    const dirty = this.#platform.setEnv(env);
    this.#flushWatcherUpdates();
    if (dirty) {
      this.#onWake();
    }
    return dirty;
  }

  pointer(input, nowMs = performance.now()) {
    const {deliveries, dirty} = this.#platform.pointer(input, nowMs);
    this.#flushWatcherUpdates();
    this.handOver(deliveries);
    if (dirty) {
      this.#onWake();
    }
    return dirty;
  }

  #dispatchKey(event) {
    const {defaultAction, dirty, listeners} =
      this.#platform.noticeAndRouteKey(event);
    this.#flushWatcherUpdates();
    if (listeners.length > 0) {
      this.#enqueueDelivery({
        type: 'key',
        event,
        listeners,
        defaultAction,
      });
    }
    if (dirty) {
      this.#onWake();
    }
    return dirty;
  }

  key(event, options = {}) {
    const copies = isShortcut(event, 'c') || isShortcut(event, 'x');
    const pasted =
      !options.skipClipboardPaste && isShortcut(event, 'v')
        ? this.#clipboard.read()
        : null;
    if (copies) {
      const selected = this.#engine.selectedText();
      if (selected !== null) {
        this.#clipboard.write(selected);
      }
    }
    let owed = this.#dispatchKey(event);
    if (pasted !== null && pasted.length > 0) {
      owed = this.pasteText(pasted) || owed;
    }
    return owed;
  }

  pasteText(text) {
    if (!text) return false;
    return this.#dispatchKey({
      down: true,
      key: 'Paste',
      code: '',
      modifiers: {shift: false, control: false, alt: false, meta: false},
      repeat: false,
      text,
    });
  }

  cursor() {
    return this.#engine.cursor();
  }

  #findNearestFocusable(nodeId) {
    const a11y = this.#engine.inspectA11y();
    const byId = new Map(a11y.nodes.map((n) => [n.id, n]));
    let cur = nodeId;
    while (cur !== null && cur !== undefined) {
      const node = byId.get(cur);
      if (!node) return null;
      if (node.states?.includes('disabled')) return null;
      if (node.focusable) return cur;
      cur = node.parent;
    }
    return null;
  }

  focusNode(nodeId) {
    if (this.#disposed || !this.#platform) return false;
    const target = nodeId === null ? null : this.#findNearestFocusable(nodeId);
    if (nodeId !== null && target === null) return false;
    const {events, dirty} = this.#engine.coreFocus(target);
    const restyled = this.#platform.onCoreEvents(events);
    this.#flushWatcherUpdates();
    const owed = restyled || dirty || this.#engine.isDirty();
    if (owed) {
      this.#onWake();
    }
    return owed;
  }

  clickNode(nodeId) {
    if (this.#disposed || !this.#platform) return false;
    const a11y = this.#engine.inspectA11y();
    const byId = new Map(a11y.nodes.map((n) => [n.id, n]));
    const target = byId.get(nodeId);
    if (!target || target.states?.includes('disabled')) return false;

    if (target.bounds && target.bounds.w > 0 && target.bounds.h > 0) {
      const cx = target.bounds.x + target.bounds.w * 0.5;
      const cy = target.bounds.y + target.bounds.h * 0.5;
      const hit = this.#engine.coreHitTest(cx, cy);
      if (hit !== null) {
        let cur = hit;
        while (cur !== null && cur !== undefined) {
          if (cur === nodeId) {
            let dirty = this.pointer({type: 'moved', x: cx, y: cy});
            dirty =
              this.pointer({
                type: 'button',
                x: cx,
                y: cy,
                button: 0,
                down: true,
              }) || dirty;
            dirty =
              this.pointer({
                type: 'button',
                x: cx,
                y: cy,
                button: 0,
                down: false,
              }) || dirty;
            return dirty;
          }
          cur = byId.get(cur)?.parent ?? null;
        }
      }
    }

    let owed = this.focusNode(nodeId);
    const defaultMods = {shift: false, control: false, alt: false, meta: false};
    const down = this.#platform.routePointer(
      0,
      nodeId,
      0,
      0,
      0,
      defaultMods,
      1,
      false,
    );
    const up = this.#platform.routePointer(
      1,
      nodeId,
      0,
      0,
      0,
      defaultMods,
      1,
      false,
    );
    this.handOver(down);
    this.handOver(up);
    if (down.length > 0 || up.length > 0) {
      owed = true;
      this.#onWake();
    }
    return owed;
  }

  setNodeValue(nodeId, value) {
    if (this.#disposed || !this.#platform) return false;
    let owed = this.focusNode(nodeId);
    owed =
      this.#dispatchKey({
        down: true,
        key: 'a',
        code: 'KeyA',
        modifiers: {shift: false, control: true, alt: false, meta: false},
        repeat: false,
        text: null,
      }) || owed;
    const text = String(value ?? '');
    if (text.length === 0) {
      owed =
        this.#dispatchKey({
          down: true,
          key: 'Backspace',
          code: 'Backspace',
          modifiers: {shift: false, control: false, alt: false, meta: false},
          repeat: false,
          text: null,
        }) || owed;
    } else {
      owed = this.pasteText(text) || owed;
    }
    return owed;
  }

  scrollNodeIntoView(nodeId) {
    if (this.#disposed) return false;
    const dirty = this.#engine.coreScrollIntoView(nodeId);
    if (dirty) {
      this.#onWake();
    }
    return dirty;
  }

  frame(width, height, bg) {
    const {result, owed} = this.#platform.drawWithOwed(width, height, bg);
    this.#flushWatcherUpdates();
    this.handOver(owed);
    return result;
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#httpHost.dispose();
    this.#wasmHost?.dispose();
    this.#cm.dispose();
    for (const answered of [...this.#allPendingAnswers]) {
      answered(DEFAULT_ANSWER);
    }
    this.#allPendingAnswers.clear();
    this.#listeners.clear();
    this.#watcherToStream.clear();
    this.#overlayToStream.clear();
    this.#deliveryQueue.length = 0;
    this.#undelivered = 0;
    const resolvers = this.#deliveryIdleResolvers.splice(0);
    for (const r of resolvers) r();
  }
}
