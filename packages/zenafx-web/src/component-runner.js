/**
 * Runtime WebAssembly Component Model Async host for ZenaFX components in the
 * browser (and Node.js v26+).
 *
 * Loads unmodified ZenaFX `.wasm` components (`widgets.wasm`, `button.wasm`,
 * `counter.wasm`, `scroll.wasm`, `styles.wasm`, etc.), runs the ZenaFX
 * platform component (`platform.wasm`) over the wasm32 `RenderEngine`
 * (`RenderCore`), implements the Component Model Async waitable/stream/subtask
 * protocol and `wasi:clocks/monotonic-clock`, and bridges
 * `zenafx:host/{scene,style,events}` to `PlatformRuntime`.
 */

import {parseZenaFxComponent} from './component-parser.js';
import {
  writeDelivery,
  writeKeyDelivery,
  writeSnapshottedOptStyleValue,
} from './cabi.js';
import {PlatformModule} from './platform-runtime.js';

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

/** @type {Promise<PlatformModule> | null} */
let defaultNodePlatformPromise = null;

const loadDefaultPlatformModule = async () => {
  if (
    typeof process === 'undefined' ||
    !process.versions ||
    !process.versions.node
  ) {
    throw new Error(
      'Missing platform.wasm: pass `platformBytes` to `RenderEngineModule.compile(engineBytes, platformBytes)` or `platformModule` to `ZenaFxComponentRunner`',
    );
  }
  if (defaultNodePlatformPromise === null) {
    defaultNodePlatformPromise = (async () => {
      const fs = await import('node:fs');
      const path = await import('node:path');
      const url = await import('node:url');
      const here = path.dirname(url.fileURLToPath(import.meta.url));
      const platformPath = path.resolve(here, '../../zenafx/out/platform.wasm');
      return PlatformModule.compile(fs.readFileSync(platformPath));
    })();
  }
  return defaultNodePlatformPromise;
};

// Component Model Async canonical ABI constants (matches `zena:wasi/async.zena`)
const CALLBACK_EXIT = 0;
const CALLBACK_WAIT = 2;
const CALLBACK_CODE_MASK = 0xf;

const SUBTASK_STATE_STARTED = 1;
const SUBTASK_STATE_RETURNED = 2;

const EVENT_SUBTASK = 1;
const EVENT_STREAM_READ = 2;
const EVENT_FUTURE_READ = 4;

const COPY_COMPLETED = 0;
const COPY_DROPPED = 1;
const BLOCKED = -1;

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
  #clipboard;
  #disposed = false;

  // Component instance handles & runtime
  /** @type {WebAssembly.Memory | null} */
  #guestMemory = null;
  /** @type {((oldPtr: number, oldSize: number, align: number, newSize: number) => number) | null} */
  #guestRealloc = null;
  /** @type {((event: number, waitable: number, code: number) => number) | null} */
  #callbackFn = null;

  // Component Model Async state (handle table starts at 1; 0 means none)
  #nextHandle = 1;
  /** @type {Map<number, Set<number>>} waitableSetId -> Set<waitableId> */
  #waitableSets = new Map();
  /** @type {Map<number, number>} waitableId -> waitableSetId */
  #waitableMembership = new Map();
  /** @type {Map<number, {timer: any, settled: boolean}>} */
  #subtasks = new Map();
  /** @type {Map<number, {id: number, kind: 'pointer' | 'key' | 'condition' | 'property', queue: Array<any>, pendingRead: {ptr: number, len: number} | null, closed: boolean, droppedByGuest: boolean}>} */
  #streams = new Map();
  /** @type {Map<number, number>} listenerId -> streamHandle */
  #listenerToStream = new Map();
  /** @type {Map<number, number>} watcherId -> streamHandle */
  #watcherToStream = new Map();
  /** @type {Map<number, {stopPropagation: boolean, preventDefault: boolean, capture: boolean, answered: (answer: {stopPropagation: boolean, preventDefault: boolean, capture: boolean}) => void}>} */
  #replies = new Map();
  /** @type {Map<number, {readPending: boolean, written: boolean, peer: number}>} */
  #wakeFutures = new Map();

  // Task execution state
  #waitingSet = 0;
  #inGuest = false;
  #taskExited = false;
  /** @type {Array<{event: number, waitable: number, code: number}>} */
  #readyEvents = [];
  #pumpScheduled = false;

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
  #readyPromise;

  /**
   * @param {import('./engine-bridge.js').RenderEngine} engine
   * @param {{onWake?: () => void, clipboard?: {read: () => string | null, write: (text: string) => void}, platformModule?: PlatformModule | null}} [options]
   */
  constructor(engine, options = {}) {
    this.#engine = engine;
    this.#platformModule =
      options.platformModule ?? engine.platformModule ?? null;
    this.#onWake = options.onWake ?? (() => {});
    this.#clipboard = options.clipboard ?? createMemoryClipboard();
    this.#readyPromise = new Promise((resolve) => {
      this.#readyResolve = resolve;
    });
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

  #allocHandle() {
    return this.#nextHandle++;
  }

  /**
   * Instantiate and start an unmodified ZenaFX `.wasm` component, resolving
   * once the component calls `zenafx:host/scene.ready()`.
   *
   * @param {Uint8Array | ArrayBuffer} componentBytes
   */
  async load(componentBytes) {
    // 0. Instantiate the platform component over `RenderEngine` (`RenderCore`).
    const platformMod =
      this.#platformModule ?? (await loadDefaultPlatformModule());
    this.#platform = await platformMod.instantiate(this.#engine);

    const parsed = await parseZenaFxComponent(componentBytes);

    // 1. Instantiate the embedded `zena:runtime` linear memory module.
    /** @type {Record<string, any>} */
    const runtimeExports = {};
    if (parsed.runtimeModule !== null) {
      const rtInst = await WebAssembly.instantiate(parsed.runtimeModule, {});
      Object.assign(runtimeExports, rtInst.exports);
      this.#guestMemory = /** @type {WebAssembly.Memory} */ (
        rtInst.exports.memory
      );
      this.#guestRealloc = /** @type {any} */ (rtInst.exports.realloc);
    }

    // 2. Build fresh per-instance capability imports for the app core module.
    const importObject = this.#buildImports(parsed.appImports, runtimeExports);

    // 3. Instantiate the app core module.
    const appInstance = await WebAssembly.instantiate(
      parsed.appModule,
      importObject,
    );
    const exports = /** @type {any} */ (appInstance.exports);

    if (this.#guestMemory === null && exports.memory) {
      this.#guestMemory = exports.memory;
    }
    if (this.#guestRealloc === null && exports.cabi_realloc) {
      this.#guestRealloc = exports.cabi_realloc;
    }

    const entryFn = exports[parsed.entryExport];
    this.#callbackFn = parsed.callbackExport
      ? exports[parsed.callbackExport]
      : null;

    // 4. Invoke the component entry (`main`).
    this.#guestEntries += 1;
    this.#inGuest = true;
    try {
      const code = entryFn();
      if (this.#callbackFn !== null) {
        this.#handleCallbackResult(code);
      } else {
        this.#taskExited = true;
      }
    } finally {
      this.#inGuest = false;
    }

    this.#schedulePump();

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

    const sceneImpl = this.#sceneImports();
    const styleImpl = this.#styleImports();
    const eventsImpl = this.#eventsImports();
    const clockImpl = this.#clockImports();

    for (const desc of appImports) {
      const ns = ensureNs(desc.module);
      if (desc.module === 'zena:runtime') {
        if (!(desc.name in runtimeExports)) {
          throw new Error(`Missing zena:runtime export '${desc.name}'`);
        }
        ns[desc.name] = runtimeExports[desc.name];
      } else if (desc.module === 'zenafx:host/scene@0.1.0') {
        if (!(desc.name in sceneImpl)) {
          throw new Error(
            `Unsupported zenafx:host/scene import '${desc.name}'`,
          );
        }
        ns[desc.name] = sceneImpl[desc.name];
      } else if (desc.module === 'zenafx:host/style@0.1.0') {
        if (!(desc.name in styleImpl)) {
          throw new Error(
            `Unsupported zenafx:host/style import '${desc.name}'`,
          );
        }
        ns[desc.name] = styleImpl[desc.name];
      } else if (desc.module === 'zenafx:host/events@0.1.0') {
        if (!(desc.name in eventsImpl)) {
          throw new Error(
            `Unsupported zenafx:host/events import '${desc.name}'`,
          );
        }
        ns[desc.name] = eventsImpl[desc.name];
      } else if (desc.module === 'wasi:clocks/monotonic-clock@0.3.0') {
        if (!(desc.name in clockImpl)) {
          throw new Error(
            `Unsupported wasi:clocks/monotonic-clock import '${desc.name}'`,
          );
        }
        ns[desc.name] = clockImpl[desc.name];
      } else if (desc.module === 'canon') {
        ns[desc.name] = this.#resolveCanonBuiltin(desc.name);
      } else {
        throw new Error(
          `Component requested unpermitted import '${desc.module}'.'${desc.name}'`,
        );
      }
    }

    return imports;
  }

  #sceneImports() {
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
        if (this.#guestMemory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.renderFromGuest(
          this.#guestMemory,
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
        if (this.#guestMemory === null || this.#guestRealloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        const ids = this.#platform.content(node, slot, count);
        this.#afterSceneMutation();
        if (ids === null) {
          throw new Error(`a node has no slot ${slot}`);
        }
        const byteLen = ids.length * 4;
        const listPtr =
          byteLen > 0 ? this.#guestRealloc(0, 0, 4, byteLen) >>> 0 : 0;
        const view = new DataView(this.#guestMemory.buffer);
        for (let i = 0; i < ids.length; i++) {
          view.setUint32(listPtr + i * 4, ids[i] >>> 0, true);
        }
        view.setUint32(retptr, listPtr, true);
        view.setUint32(retptr + 4, ids.length, true);
      },

      '[method]node.set-slot': (node, slot, listPtr, listLen) => {
        if (this.#guestMemory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const ok = this.#platform.setSlotFromGuest(
          this.#guestMemory,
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
        const streamHandle = this.#allocHandle();
        const listenerId = streamHandle;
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
        this.#streams.set(streamHandle, {
          id: listenerId,
          kind: 'pointer',
          queue: [],
          pendingRead: null,
          closed: false,
          droppedByGuest: false,
        });
        this.#listenerToStream.set(listenerId, streamHandle);
        return streamHandle;
      },

      '[method]node.listen-keys': (node, target, phase) => {
        const streamHandle = this.#allocHandle();
        const listenerId = streamHandle;
        const ok = this.#platform.listenKeys(node, target, listenerId, phase);
        if (!ok) {
          throw new Error(
            `a node shows no template with a position ${target} to listen at`,
          );
        }
        this.#streams.set(streamHandle, {
          id: listenerId,
          kind: 'key',
          queue: [],
          pendingRead: null,
          closed: false,
          droppedByGuest: false,
        });
        this.#listenerToStream.set(listenerId, streamHandle);
        return streamHandle;
      },

      '[method]node.selection': (node, target, retptr) => {
        if (this.#guestMemory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const sel = this.#platform.selection(node, target);
        const view = new DataView(this.#guestMemory.buffer);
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
    };
  }

  #styleImports() {
    return {
      'define-property': (kind, inherits) =>
        this.#platform.defineProperty(kind, inherits !== 0),

      'define-attribute': (kind) => this.#platform.defineAttribute(kind),

      'define-stylesheet': (id, condsPtr, condsLen, rulesPtr, rulesLen) => {
        if (this.#guestMemory === null) {
          throw new Error('Guest component has no linear memory');
        }
        this.#platform.defineStylesheetFromGuest(
          this.#guestMemory,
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
        if (this.#guestMemory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const ok = this.#platform.setDeclarationsFromGuest(
          this.#guestMemory,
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
        if (this.#guestMemory === null || this.#guestRealloc === null) {
          throw new Error('Guest component has no linear memory or realloc');
        }
        this.#platform.resolvedPropertyToGuest(
          this.#guestMemory,
          this.#guestRealloc,
          node,
          target,
          keyTag,
          keyVal,
          retptr,
        );
      },

      'watch-condition': (node, target, condsPtr, condsLen, root) => {
        if (this.#guestMemory === null) {
          throw new Error('Guest component has no linear memory');
        }
        const streamHandle = this.#allocHandle();
        const watcherId = streamHandle;
        const initial = this.#platform.watchConditionFromGuest(
          this.#guestMemory,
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
        this.#streams.set(streamHandle, {
          id: watcherId,
          kind: 'condition',
          queue: [initial],
          pendingRead: null,
          closed: false,
          droppedByGuest: false,
        });
        this.#watcherToStream.set(watcherId, streamHandle);
        return streamHandle;
      },

      'watch-property': (node, target, keyTag, keyVal) => {
        const streamHandle = this.#allocHandle();
        const watcherId = streamHandle;
        const initial = this.#platform.watchProperty(
          node,
          target,
          watcherId,
          keyTag,
          keyVal,
        );
        this.#streams.set(streamHandle, {
          id: watcherId,
          kind: 'property',
          queue: [initial],
          pendingRead: null,
          closed: false,
          droppedByGuest: false,
        });
        this.#watcherToStream.set(watcherId, streamHandle);
        return streamHandle;
      },
    };
  }

  #eventsImports() {
    return {
      '[method]reply.stop-propagation': (replyHandle) => {
        const entry = this.#replies.get(replyHandle);
        if (entry) entry.stopPropagation = true;
      },
      '[method]reply.prevent-default': (replyHandle) => {
        const entry = this.#replies.get(replyHandle);
        if (entry) entry.preventDefault = true;
      },
      '[method]reply.capture': (replyHandle) => {
        const entry = this.#replies.get(replyHandle);
        if (entry) entry.capture = true;
      },
    };
  }

  #clockImports() {
    return {
      now: () => BigInt(Math.round(performance.now() * 1_000_000)),
      'get-resolution': () => 1_000_000n,
      'wait-for': (durationNs) => {
        const ms = Number(durationNs) / 1_000_000;
        return this.#spawnTimerSubtask(Math.max(0, ms));
      },
      'wait-until': (whenNs) => {
        const nowNs = BigInt(Math.round(performance.now() * 1_000_000));
        const diffMs = Number(whenNs - nowNs) / 1_000_000;
        return this.#spawnTimerSubtask(Math.max(0, diffMs));
      },
    };
  }

  #spawnTimerSubtask(delayMs) {
    if (delayMs <= 0) {
      return SUBTASK_STATE_RETURNED;
    }
    const handle = this.#allocHandle();
    const record = {timer: null, settled: false};
    record.timer = setTimeout(() => {
      if (this.#disposed || record.settled) return;
      record.settled = true;
      record.timer = null;
      this.#enqueueReadyEvent(EVENT_SUBTASK, handle, SUBTASK_STATE_RETURNED);
    }, delayMs);
    this.#subtasks.set(handle, record);
    return (handle << 4) | SUBTASK_STATE_STARTED;
  }

  #resolveCanonBuiltin(name) {
    if (name === 'waitable-set.new') {
      return () => {
        const id = this.#allocHandle();
        this.#waitableSets.set(id, new Set());
        return id;
      };
    }
    if (name === 'waitable-set.drop') {
      return (setId) => {
        this.#waitableSets.delete(setId);
      };
    }
    if (name === 'waitable.join') {
      return (waitable, setId) => {
        const prev = this.#waitableMembership.get(waitable);
        if (prev !== undefined) {
          this.#waitableSets.get(prev)?.delete(waitable);
        }
        if (setId === 0) {
          this.#waitableMembership.delete(waitable);
        } else {
          this.#waitableMembership.set(waitable, setId);
          let set = this.#waitableSets.get(setId);
          if (!set) {
            set = new Set();
            this.#waitableSets.set(setId, set);
          }
          set.add(waitable);
        }
      };
    }
    if (name === 'subtask.drop') {
      return (subtask) => {
        const rec = this.#subtasks.get(subtask);
        if (rec?.timer) clearTimeout(rec.timer);
        this.#subtasks.delete(subtask);
        this.#removeWaitableFromSets(subtask);
      };
    }
    if (name === 'task.return') {
      return () => {};
    }
    if (name.startsWith('resource.drop#')) {
      if (name.endsWith('#reply')) {
        return (replyHandle) => {
          const entry = this.#replies.get(replyHandle);
          if (entry) {
            this.#replies.delete(replyHandle);
            entry.answered({
              stopPropagation: entry.stopPropagation,
              preventDefault: entry.preventDefault,
              capture: entry.capture,
            });
          }
        };
      }
      return (nodeHandle) => {
        if (this.#platform.dropNode(nodeHandle)) {
          this.#afterSceneMutation();
        }
      };
    }
    if (name.startsWith('stream.read#')) {
      return (streamHandle, ptr, len) => {
        const stream = this.#streams.get(streamHandle);
        if (!stream) return COPY_DROPPED;
        if (stream.queue.length > 0 && len > 0) {
          const item = stream.queue.shift();
          this.#writeStreamItemToGuest(stream, ptr, item);
          return (1 << 4) | COPY_COMPLETED;
        }
        if (stream.closed) {
          return COPY_DROPPED;
        }
        stream.pendingRead = {ptr: ptr >>> 0, len: len >>> 0};
        return BLOCKED;
      };
    }
    if (name.startsWith('stream.drop-readable#')) {
      return (streamHandle) => {
        const stream = this.#streams.get(streamHandle);
        if (!stream) return;
        stream.droppedByGuest = true;
        if (stream.kind === 'pointer' || stream.kind === 'key') {
          for (const item of stream.queue) {
            if (item.answered) item.answered(DEFAULT_ANSWER);
          }
          this.#listenerToStream.delete(stream.id);
          this.#platform.unlisten(stream.id);
        } else {
          this.#watcherToStream.delete(stream.id);
          this.#platform.unwatch(stream.id);
        }
        stream.queue.length = 0;
        this.#streams.delete(streamHandle);
        this.#removeWaitableFromSets(streamHandle);
      };
    }
    if (name.startsWith('future.new#')) {
      return () => {
        const readable = this.#allocHandle();
        const writable = this.#allocHandle();
        this.#wakeFutures.set(readable, {
          readPending: false,
          written: false,
          peer: writable,
        });
        this.#wakeFutures.set(writable, {
          readPending: false,
          written: false,
          peer: readable,
        });
        return (BigInt(writable) << 32n) | BigInt(readable);
      };
    }
    if (name.startsWith('future.read#')) {
      return (end, _ptr) => {
        const f = this.#wakeFutures.get(end);
        if (!f) return COPY_DROPPED;
        if (f.written) return COPY_COMPLETED;
        f.readPending = true;
        return BLOCKED;
      };
    }
    if (name.startsWith('future.write#')) {
      return (end, _ptr) => {
        const w = this.#wakeFutures.get(end);
        if (!w) return COPY_DROPPED;
        const r = this.#wakeFutures.get(w.peer);
        if (r) {
          r.written = true;
          if (r.readPending) {
            r.readPending = false;
            this.#enqueueReadyEvent(EVENT_FUTURE_READ, w.peer, COPY_COMPLETED);
          }
        }
        return COPY_COMPLETED;
      };
    }
    if (
      name.startsWith('future.drop-readable#') ||
      name.startsWith('future.drop-writable#')
    ) {
      return (end) => {
        this.#wakeFutures.delete(end);
        this.#removeWaitableFromSets(end);
      };
    }
    throw new Error(`Unsupported canonical builtin '${name}'`);
  }

  #removeWaitableFromSets(waitable) {
    const setId = this.#waitableMembership.get(waitable);
    if (setId !== undefined) {
      this.#waitableSets.get(setId)?.delete(waitable);
      this.#waitableMembership.delete(waitable);
    }
  }

  #writeStreamItemToGuest(stream, ptr, item) {
    if (this.#guestMemory === null) return;
    if (stream.kind === 'condition') {
      new Uint8Array(this.#guestMemory.buffer)[ptr >>> 0] = item ? 1 : 0;
      return;
    }
    if (stream.kind === 'property') {
      if (this.#guestRealloc === null) {
        throw new Error('Guest component has no realloc for property stream');
      }
      writeSnapshottedOptStyleValue(
        this.#guestMemory,
        this.#guestRealloc,
        ptr >>> 0,
        item,
      );
      return;
    }
    let replyHandle = null;
    if (item.answered !== null) {
      replyHandle = this.#allocHandle();
      this.#replies.set(replyHandle, {
        stopPropagation: false,
        preventDefault: false,
        capture: false,
        answered: item.answered,
      });
    }
    if (stream.kind === 'key') {
      if (this.#guestRealloc === null) {
        throw new Error('Guest component has no realloc for key delivery');
      }
      writeKeyDelivery(
        this.#guestMemory,
        this.#guestRealloc,
        ptr,
        item.event,
        replyHandle ?? 0,
      );
    } else {
      writeDelivery(this.#guestMemory, ptr, item.event, replyHandle);
    }
  }

  #flushWatcherUpdates() {
    if (this.#platform === null) return;
    const updates = this.#platform.takeWatcherUpdates();
    for (const u of updates) {
      const streamHandle = this.#watcherToStream.get(u.watcher);
      if (streamHandle === undefined) continue;
      const stream = this.#streams.get(streamHandle);
      if (!stream || stream.droppedByGuest) continue;
      if (u.kind === 'ended') {
        this.#watcherToStream.delete(u.watcher);
        stream.closed = true;
        if (stream.pendingRead !== null) {
          stream.pendingRead = null;
          this.#enqueueReadyEvent(
            EVENT_STREAM_READ,
            streamHandle,
            COPY_DROPPED,
          );
        }
      } else {
        const val = u.kind === 'condition' ? u.holds : u.value;
        if (stream.pendingRead !== null && stream.pendingRead.len > 0) {
          const {ptr} = stream.pendingRead;
          stream.pendingRead = null;
          this.#writeStreamItemToGuest(stream, ptr, val);
          this.#enqueueReadyEvent(
            EVENT_STREAM_READ,
            streamHandle,
            (1 << 4) | COPY_COMPLETED,
          );
        } else {
          stream.queue.push(val);
        }
      }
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
    const streamHandle = this.#listenerToStream.get(listenerId);
    if (streamHandle === undefined) return;
    this.#listenerToStream.delete(listenerId);
    const stream = this.#streams.get(streamHandle);
    if (!stream) return;
    stream.closed = true;
    if (stream.pendingRead !== null) {
      stream.pendingRead = null;
      this.#enqueueReadyEvent(EVENT_STREAM_READ, streamHandle, COPY_DROPPED);
    }
  }

  #offerToListener(listenerId, event, answered) {
    const streamHandle = this.#listenerToStream.get(listenerId);
    if (streamHandle === undefined) return false;
    const stream = this.#streams.get(streamHandle);
    if (!stream || stream.closed || stream.droppedByGuest) return false;

    this.#eventsDelivered += 1;
    const offered = {event, answered};
    if (stream.pendingRead !== null && stream.pendingRead.len > 0) {
      const {ptr} = stream.pendingRead;
      stream.pendingRead = null;
      this.#writeStreamItemToGuest(stream, ptr, offered);
      this.#enqueueReadyEvent(
        EVENT_STREAM_READ,
        streamHandle,
        (1 << 4) | COPY_COMPLETED,
      );
    } else {
      stream.queue.push(offered);
    }
    return true;
  }

  #handleCallbackResult(code) {
    const tag = code & CALLBACK_CODE_MASK;
    if (tag === CALLBACK_EXIT) {
      this.#taskExited = true;
      this.#waitingSet = 0;
    } else if (tag === CALLBACK_WAIT) {
      this.#waitingSet = code >>> 4;
    }
  }

  #enqueueReadyEvent(event, waitable, code) {
    if (this.#disposed || this.#taskExited) return;
    this.#readyEvents.push({event, waitable, code});
    this.#schedulePump();
  }

  #schedulePump() {
    if (this.#pumpScheduled || this.#disposed || this.#taskExited) return;
    this.#pumpScheduled = true;
    queueMicrotask(() => {
      this.#pumpScheduled = false;
      this.#pumpEvents();
    });
  }

  #pumpEvents() {
    if (
      this.#disposed ||
      this.#taskExited ||
      this.#inGuest ||
      this.#waitingSet === 0 ||
      this.#callbackFn === null
    ) {
      return;
    }
    while (
      !this.#disposed &&
      !this.#taskExited &&
      this.#waitingSet !== 0 &&
      this.#readyEvents.length > 0
    ) {
      const waitingMembers = this.#waitableSets.get(this.#waitingSet);
      const idx = this.#readyEvents.findIndex(
        (ev) => waitingMembers?.has(ev.waitable) ?? false,
      );
      if (idx === -1) break;
      const ev = this.#readyEvents.splice(idx, 1)[0];
      this.#inGuest = true;
      try {
        const code = this.#callbackFn(ev.event, ev.waitable, ev.code);
        this.#handleCallbackResult(code);
      } finally {
        this.#inGuest = false;
      }
    }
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

  frame(width, height, bg) {
    const {result, owed} = this.#platform.drawWithOwed(width, height, bg);
    this.#flushWatcherUpdates();
    this.handOver(owed);
    return result;
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    for (const rec of this.#subtasks.values()) {
      if (rec.timer) clearTimeout(rec.timer);
    }
    this.#subtasks.clear();
    for (const entry of this.#replies.values()) {
      entry.answered(DEFAULT_ANSWER);
    }
    this.#replies.clear();
    for (const stream of this.#streams.values()) {
      if (stream.kind === 'pointer' || stream.kind === 'key') {
        for (const item of stream.queue) {
          if (item.answered) item.answered(DEFAULT_ANSWER);
        }
      }
      stream.queue.length = 0;
    }
    this.#streams.clear();
    this.#listenerToStream.clear();
    this.#watcherToStream.clear();
    this.#deliveryQueue.length = 0;
    this.#undelivered = 0;
    const resolvers = this.#deliveryIdleResolvers.splice(0);
    for (const r of resolvers) r();
  }
}
