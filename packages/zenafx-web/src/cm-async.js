/**
 * Shared WebAssembly Component Model Async host runtime for browser (and
 * Node.js v26+) component runners.
 *
 * Implements the Component Model Async canonical ABI primitives:
 * - waitable sets (`waitable-set.new`, `waitable-set.drop`, `waitable.join`,
 *   `waitable-set.wait`)
 * - async subtasks (`startSubtask`, `subtask.drop`)
 * - byte streams (`stream.new`, `stream.read`, `stream.write`,
 *   `stream.drop-readable`, `stream.drop-writable`) and host-readable typed
 *   streams (`stream.read#<type>`, `stream.drop-readable#<type>`)
 * - wake futures (`future.*#wake`), host-resolved typed futures
 *   (`future.read#<type>`, `future.drop-readable#<type>`), and generic
 *   guest-to-guest future pairs
 * - resources (`registerResource`, `getResource`, `dropResource`)
 * - component entry/callback microtask pump and `task.return`
 *
 * Zero Node.js builtins — runs identically in browsers, Web Workers, and Node.
 */

export const CALLBACK_EXIT = 0;
export const CALLBACK_WAIT = 2;
export const CALLBACK_CODE_MASK = 0xf;

export const SUBTASK_STATE_STARTED = 1;
export const SUBTASK_STATE_RETURNED = 2;

export const EVENT_SUBTASK = 1;
export const EVENT_STREAM_READ = 2;
export const EVENT_STREAM_WRITE = 3;
export const EVENT_FUTURE_READ = 4;
export const EVENT_FUTURE_WRITE = 5;

export const COPY_COMPLETED = 0;
export const COPY_DROPPED = 1;
export const BLOCKED = -1;

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

/**
 * Internal sentinel thrown by `wasi:cli/exit` to unwind guest execution
 * cleanly without being reported as a Wasm trap.
 */
export class WasiExit extends Error {
  /** @type {number} */
  code;

  /** @param {number} code */
  constructor(code) {
    super(`WASI exit(${code})`);
    this.code = code & 0xff;
  }
}

/**
 * Component Model Async host runtime bound to a single component instance's
 * linear memory, `realloc`, and `__zena_component_callback`.
 */
export class CmAsyncRuntime {
  /** @type {WebAssembly.Memory | null} */
  #memory = null;
  /** @type {((oldPtr: number, oldSize: number, align: number, newSize: number) => number) | null} */
  #realloc = null;
  /** @type {((event: number, waitable: number, code: number) => number) | null} */
  #callbackFn = null;

  #nextHandle = 1;
  /** @type {Map<number, Set<number>>} */
  #waitableSets = new Map();
  /** @type {Map<number, number>} */
  #waitableMembership = new Map();

  /** @type {Map<number, {cancelled: boolean, timer?: any, onCancel?: () => void}>} */
  #subtasks = new Map();

  /**
   * Byte streams (`stream<u8>`). Each stream pair shares one record keyed by
   * both `readable` and `writable` handles (or just `readable` for host->guest
   * streams where the host is the writer).
   * @type {Map<number, {
   *   readable: number,
   *   writable: number,
   *   chunks: Uint8Array[],
   *   headOffset: number,
   *   pendingRead: {ptr: number, len: number} | null,
   *   consumer: {onChunk: (bytes: Uint8Array) => void, onClose: () => void} | null,
   *   writableClosed: boolean,
   *   readableDropped: boolean,
   *   onReadableDrop: (() => void) | null,
   * }>}
   */
  #byteStreams = new Map();

  /**
   * Host-readable typed streams (`stream<T>`).
   * @type {Map<number, {
   *   itemSize: number,
   *   writeItem: (mem: WebAssembly.Memory, realloc: any, ptr: number, item: any) => void,
   *   queue: any[],
   *   pendingRead: {ptr: number, len: number} | null,
   *   closed: boolean,
   *   droppedByGuest: boolean,
   *   onDrop: (() => void) | null,
   * }>}
   */
  #typedStreams = new Map();

  /**
   * Futures (wake futures, host-resolved typed futures, and generic pairs).
   * @type {Map<number, {
   *   kind: 'wake' | 'host' | 'pair',
   *   peer: number,
   *   resolved: boolean,
   *   value: any,
   *   writeValue: ((mem: WebAssembly.Memory, realloc: any, ptr: number, value: any) => void) | null,
   *   pendingRead: {ptr: number} | null,
   *   dropped: boolean,
   * }>}
   */
  #futures = new Map();

  /** @type {Map<number, {kind: string, value: any, onDrop?: (value: any) => void}>} */
  #resources = new Map();

  #waitingSet = 0;
  #inGuest = false;
  #disposed = false;
  #finished = false;
  #pumpScheduled = false;

  /** @type {Array<{event: number, waitable: number, code: number}>} */
  #readyEvents = [];

  /** @type {number | null} */
  #taskReturnCode = null;
  #hasReturnedMain = false;
  /** @type {{outcome: 'returned' | 'exited' | 'stopped' | 'trapped', exitCode: number, trapMessage?: string} | null} */
  #outcome = null;
  /** @type {Array<(outcome: {outcome: 'returned' | 'exited' | 'stopped' | 'trapped', exitCode: number, trapMessage?: string}) => void>} */
  #doneResolvers = [];

  /** @type {(() => void) | null} */
  #onIdle = null;
  /** @type {((err: unknown) => void) | null} */
  #onTrap = null;

  /**
   * @param {{onIdle?: () => void, onTrap?: (err: unknown) => void}} [options]
   */
  constructor(options = {}) {
    this.#onIdle = options.onIdle ?? null;
    this.#onTrap = options.onTrap ?? null;
  }

  /**
   * Bind linear memory, `realloc`, and optional async callback after
   * instantiating the component's core modules.
   * @param {WebAssembly.Memory | null} memory
   * @param {((oldPtr: number, oldSize: number, align: number, newSize: number) => number) | null} realloc
   * @param {((event: number, waitable: number, code: number) => number) | null} callbackFn
   */
  bindInstance(memory, realloc, callbackFn) {
    this.#memory = memory;
    this.#realloc = realloc;
    this.#callbackFn = callbackFn;
  }

  get memory() {
    return this.#memory;
  }

  get realloc() {
    return this.#realloc;
  }

  get isDisposed() {
    return this.#disposed;
  }

  get isFinished() {
    return this.#finished;
  }

  allocHandle() {
    return this.#nextHandle++;
  }

  // --------------------------------------------------------------------------
  // Guest linear memory helpers
  // --------------------------------------------------------------------------

  /**
   * Read a UTF-8 string from guest linear memory.
   * @param {number} ptr
   * @param {number} len
   */
  readString(ptr, len) {
    if (len === 0 || this.#memory === null) return '';
    return textDecoder.decode(
      new Uint8Array(this.#memory.buffer, ptr >>> 0, len >>> 0),
    );
  }

  /**
   * Read raw bytes (copied) from guest linear memory.
   * @param {number} ptr
   * @param {number} len
   */
  readBytes(ptr, len) {
    if (len === 0 || this.#memory === null) return new Uint8Array(0);
    return new Uint8Array(this.#memory.buffer, ptr >>> 0, len >>> 0).slice();
  }

  /**
   * Allocate `byteLen` bytes in guest linear memory with alignment `align`.
   * @param {number} byteLen
   * @param {number} [align]
   */
  allocBytes(byteLen, align = 1) {
    if (byteLen === 0) return 0;
    if (this.#realloc === null) {
      throw new Error('Guest component has no realloc export');
    }
    return this.#realloc(0, 0, align, byteLen) >>> 0;
  }

  /**
   * Encode `str` as UTF-8 into freshly allocated guest linear memory.
   * @param {string} str
   * @returns {{ptr: number, len: number}}
   */
  writeString(str) {
    const encoded = textEncoder.encode(str);
    if (encoded.length === 0) {
      return {ptr: 0, len: 0};
    }
    const ptr = this.allocBytes(encoded.length, 1);
    new Uint8Array(this.#memory.buffer, ptr, encoded.length).set(encoded);
    return {ptr, len: encoded.length};
  }

  /**
   * Write a `(ptr, len)` string record at `destPtr` in guest linear memory.
   * @param {number} destPtr
   * @param {string} str
   */
  writeStringAt(destPtr, str) {
    const {ptr, len} = this.writeString(str);
    const view = new DataView(this.#memory.buffer);
    view.setUint32(destPtr >>> 0, ptr, true);
    view.setUint32((destPtr >>> 0) + 4, len, true);
  }

  // --------------------------------------------------------------------------
  // Resource table
  // --------------------------------------------------------------------------

  /**
   * @param {string} kind
   * @param {any} value
   * @param {(value: any) => void} [onDrop]
   */
  registerResource(kind, value, onDrop) {
    const handle = this.allocHandle();
    this.#resources.set(handle, {kind, value, onDrop});
    return handle;
  }

  /**
   * @param {number} handle
   * @param {string} [expectedKind]
   */
  getResource(handle, expectedKind) {
    const rec = this.#resources.get(handle >>> 0);
    if (!rec) return null;
    if (expectedKind !== undefined && rec.kind !== expectedKind) return null;
    return rec.value;
  }

  /**
   * @param {number} handle
   */
  dropResource(handle) {
    const h = handle >>> 0;
    const rec = this.#resources.get(h);
    if (!rec) return false;
    this.#resources.delete(h);
    if (rec.onDrop) {
      rec.onDrop(rec.value);
    }
    return true;
  }

  // --------------------------------------------------------------------------
  // Async subtasks
  // --------------------------------------------------------------------------

  /**
   * Start an async host subtask backed by a JS Promise. Returns the packed
   * `(subtaskHandle << 4) | SUBTASK_STATE_STARTED` value for an async-lowered
   * WIT import. When `promise` settles, `onResult(ok, valueOrError)` writes
   * the canonical ABI result into guest memory before notifying the guest.
   *
   * @param {Promise<any>} promise
   * @param {(ok: boolean, value: any) => void} onResult
   * @param {() => void} [onCancel]
   */
  startSubtask(promise, onResult, onCancel) {
    const handle = this.allocHandle();
    const rec = {cancelled: false, onCancel};
    this.#subtasks.set(handle, rec);

    promise.then(
      (value) => {
        if (this.#disposed || this.#finished || rec.cancelled) return;
        onResult(true, value);
        this.enqueueReadyEvent(EVENT_SUBTASK, handle, SUBTASK_STATE_RETURNED);
      },
      (err) => {
        if (this.#disposed || this.#finished || rec.cancelled) return;
        onResult(false, err);
        this.enqueueReadyEvent(EVENT_SUBTASK, handle, SUBTASK_STATE_RETURNED);
      },
    );

    return ((handle << 4) | SUBTASK_STATE_STARTED) >>> 0;
  }

  /**
   * Start a timer subtask (for `wasi:clocks/monotonic-clock.wait-for` /
   * `wait-until`).
   * @param {number} delayMs
   */
  startTimerSubtask(delayMs) {
    const handle = this.allocHandle();
    const rec = {cancelled: false, timer: null};
    this.#subtasks.set(handle, rec);
    rec.timer = setTimeout(
      () => {
        rec.timer = null;
        if (this.#disposed || this.#finished || rec.cancelled) return;
        this.enqueueReadyEvent(EVENT_SUBTASK, handle, SUBTASK_STATE_RETURNED);
      },
      Math.max(0, delayMs),
    );
    return ((handle << 4) | SUBTASK_STATE_STARTED) >>> 0;
  }

  // --------------------------------------------------------------------------
  // Byte streams (`stream<u8>`)
  // --------------------------------------------------------------------------

  /**
   * Create a host->guest readable byte stream (`stream<u8>`). Returns the
   * readable end handle to hand to the guest.
   * @param {() => void} [onReadableDrop]
   */
  createHostByteReadableStream(onReadableDrop = null) {
    const readable = this.allocHandle();
    this.#byteStreams.set(readable, {
      readable,
      writable: 0,
      chunks: [],
      headOffset: 0,
      pendingRead: null,
      consumer: null,
      writableClosed: false,
      readableDropped: false,
      onReadableDrop,
    });
    return readable;
  }

  /**
   * Push bytes into a host->guest readable byte stream.
   * @param {number} readableHandle
   * @param {Uint8Array} bytes
   */
  pushHostByteStream(readableHandle, bytes) {
    if (bytes.length === 0) return false;
    const stream = this.#byteStreams.get(readableHandle >>> 0);
    if (!stream || stream.writableClosed || stream.readableDropped) {
      return false;
    }
    if (stream.pendingRead !== null && stream.pendingRead.len > 0) {
      const {ptr, len} = stream.pendingRead;
      stream.pendingRead = null;
      const n = Math.min(bytes.length, len);
      new Uint8Array(this.#memory.buffer, ptr, n).set(bytes.subarray(0, n));
      if (n < bytes.length) {
        stream.chunks.push(bytes.subarray(n).slice());
      }
      this.enqueueReadyEvent(
        EVENT_STREAM_READ,
        stream.readable,
        ((n << 4) | COPY_COMPLETED) >>> 0,
      );
    } else {
      stream.chunks.push(bytes.slice());
    }
    return true;
  }

  /**
   * Close the host writer side of a host->guest readable byte stream.
   * @param {number} readableHandle
   */
  closeHostByteStream(readableHandle) {
    const stream = this.#byteStreams.get(readableHandle >>> 0);
    if (!stream || stream.writableClosed) return;
    stream.writableClosed = true;
    if (stream.pendingRead !== null) {
      stream.pendingRead = null;
      this.enqueueReadyEvent(EVENT_STREAM_READ, stream.readable, COPY_DROPPED);
    }
  }

  /**
   * Attach a host consumer to a guest-created `stream<u8>` readable handle
   * (e.g. passed to `wasi:cli/stdout.write-via-stream` or
   * `wasi:filesystem/types.write-via-stream`).
   *
   * Drains any bytes already buffered before attachment, forwards subsequent
   * `stream.write` chunks immediately, and calls `onClose()` once the guest
   * drops the writable end.
   *
   * @param {number} readableHandle
   * @param {(bytes: Uint8Array) => void} onChunk
   * @param {() => void} onClose
   */
  attachGuestByteStreamConsumer(readableHandle, onChunk, onClose) {
    const h = readableHandle >>> 0;
    const stream = this.#byteStreams.get(h);
    if (!stream) {
      onClose();
      return;
    }
    // Host takes ownership of the readable handle.
    this.#byteStreams.delete(h);
    stream.consumer = {onChunk, onClose};

    // Drain any chunks written before the consumer attached.
    while (stream.chunks.length > 0) {
      const chunk = stream.chunks.shift();
      const slice =
        stream.headOffset > 0 ? chunk.subarray(stream.headOffset) : chunk;
      stream.headOffset = 0;
      if (slice.length > 0) {
        onChunk(slice);
      }
    }

    if (stream.writableClosed) {
      onClose();
    }
  }

  // --------------------------------------------------------------------------
  // Typed host->guest streams (`stream<T>`)
  // --------------------------------------------------------------------------

  /**
   * Create a host->guest typed readable stream (`stream<T>`).
   * @param {number} itemSize
   * @param {(mem: WebAssembly.Memory, realloc: any, ptr: number, item: any) => void} writeItem
   * @param {() => void} [onDrop]
   */
  createHostTypedReadableStream(itemSize, writeItem, onDrop = null) {
    const handle = this.allocHandle();
    this.#typedStreams.set(handle, {
      itemSize,
      writeItem,
      queue: [],
      pendingRead: null,
      closed: false,
      droppedByGuest: false,
      onDrop,
    });
    return handle;
  }

  /**
   * Push one item into a host->guest typed stream.
   * @param {number} handle
   * @param {any} item
   */
  pushHostTypedStream(handle, item) {
    const stream = this.#typedStreams.get(handle >>> 0);
    if (!stream || stream.closed || stream.droppedByGuest) return false;
    if (stream.pendingRead !== null && stream.pendingRead.len > 0) {
      const {ptr} = stream.pendingRead;
      stream.pendingRead = null;
      stream.writeItem(this.#memory, this.#realloc, ptr, item);
      this.enqueueReadyEvent(
        EVENT_STREAM_READ,
        handle >>> 0,
        ((1 << 4) | COPY_COMPLETED) >>> 0,
      );
    } else {
      stream.queue.push(item);
    }
    return true;
  }

  /**
   * Close a host->guest typed stream.
   * @param {number} handle
   */
  closeHostTypedStream(handle) {
    const stream = this.#typedStreams.get(handle >>> 0);
    if (!stream || stream.closed) return;
    stream.closed = true;
    if (stream.pendingRead !== null) {
      stream.pendingRead = null;
      this.enqueueReadyEvent(EVENT_STREAM_READ, handle >>> 0, COPY_DROPPED);
    }
  }

  // --------------------------------------------------------------------------
  // Host-resolved futures (`future<T>`)
  // --------------------------------------------------------------------------

  /**
   * Create a host-resolved `future<T>` readable handle.
   * @param {(mem: WebAssembly.Memory, realloc: any, ptr: number, value: any) => void} writeValue
   */
  createHostFuture(writeValue) {
    const handle = this.allocHandle();
    this.#futures.set(handle, {
      kind: 'host',
      peer: 0,
      resolved: false,
      value: undefined,
      writeValue,
      pendingRead: null,
      dropped: false,
    });
    return handle;
  }

  /**
   * Resolve a host-created `future<T>` with `value`.
   * @param {number} handle
   * @param {any} value
   */
  resolveHostFuture(handle, value) {
    const h = handle >>> 0;
    const fut = this.#futures.get(h);
    if (!fut || fut.dropped || fut.resolved) return;
    fut.resolved = true;
    fut.value = value;
    if (fut.pendingRead !== null) {
      const {ptr} = fut.pendingRead;
      fut.pendingRead = null;
      if (fut.writeValue && this.#memory !== null) {
        fut.writeValue(this.#memory, this.#realloc, ptr, value);
      }
      this.enqueueReadyEvent(EVENT_FUTURE_READ, h, COPY_COMPLETED);
    }
  }

  // --------------------------------------------------------------------------
  // Canonical ABI builtin resolver (`canon` module)
  // --------------------------------------------------------------------------

  /**
   * Resolve a canonical builtin import name from the `canon` module.
   * @param {string} name
   * @param {{onResourceDrop?: (name: string, handle: number) => void}} [hooks]
   */
  resolveCanonBuiltin(name, hooks = {}) {
    if (name === 'waitable-set.new') {
      return () => {
        const id = this.allocHandle();
        this.#waitableSets.set(id, new Set());
        return id;
      };
    }
    if (name === 'waitable-set.drop') {
      return (setId) => {
        const members = this.#waitableSets.get(setId);
        if (members) {
          for (const w of members) {
            this.#waitableMembership.delete(w);
          }
          this.#waitableSets.delete(setId);
        }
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
    if (name === 'waitable-set.wait') {
      return (setId, outPtr) => {
        const members = this.#waitableSets.get(setId);
        const idx = this.#readyEvents.findIndex(
          (ev) => members?.has(ev.waitable) ?? false,
        );
        if (idx === -1) {
          throw new Error(
            `Blocking waitable-set.wait(${setId}) called with no ready event`,
          );
        }
        const ev = this.#readyEvents.splice(idx, 1)[0];
        const view = new DataView(this.#memory.buffer);
        view.setUint32(outPtr >>> 0, ev.waitable >>> 0, true);
        view.setUint32((outPtr >>> 0) + 4, ev.code >>> 0, true);
        return ev.event;
      };
    }
    if (name === 'subtask.cancel') {
      return (subtask) => {
        const rec = this.#subtasks.get(subtask);
        if (rec) {
          rec.cancelled = true;
          if (rec.timer) clearTimeout(rec.timer);
          if (rec.onCancel) rec.onCancel();
        }
        return 4; // RETURN_CANCELLED
      };
    }
    if (name === 'subtask.drop') {
      return (subtask) => {
        const rec = this.#subtasks.get(subtask);
        if (rec) {
          rec.cancelled = true;
          if (rec.timer) clearTimeout(rec.timer);
          if (rec.onCancel) rec.onCancel();
          this.#subtasks.delete(subtask);
        }
        this.#removeWaitableFromSets(subtask);
      };
    }
    if (name === 'task.return') {
      return () => {
        this.#taskReturnCode = 0;
      };
    }
    if (name.startsWith('task.return#')) {
      return (resultTag) => {
        // `wasi:cli/run.run: async func() -> result`: 0 = ok, 1 = err.
        this.#taskReturnCode = (resultTag | 0) === 0 ? 0 : 1;
        this.#hasReturnedMain = true;
      };
    }
    if (name.startsWith('resource.drop#')) {
      return (handle) => {
        if (hooks.onResourceDrop) {
          hooks.onResourceDrop(name, handle >>> 0);
        }
        this.dropResource(handle >>> 0);
      };
    }
    if (name === 'stream.new') {
      return () => {
        const readable = this.allocHandle();
        const writable = this.allocHandle();
        const rec = {
          readable,
          writable,
          chunks: [],
          headOffset: 0,
          pendingRead: null,
          consumer: null,
          writableClosed: false,
          readableDropped: false,
          onReadableDrop: null,
        };
        this.#byteStreams.set(readable, rec);
        this.#byteStreams.set(writable, rec);
        return (BigInt(writable) << 32n) | BigInt(readable);
      };
    }
    if (name === 'stream.write') {
      return (writableHandle, ptr, len) => {
        const stream = this.#byteStreams.get(writableHandle >>> 0);
        if (!stream || stream.readableDropped) {
          return COPY_DROPPED;
        }
        const count = len >>> 0;
        if (count === 0) {
          return COPY_COMPLETED;
        }
        const bytes = this.readBytes(ptr >>> 0, count);
        if (stream.consumer !== null) {
          stream.consumer.onChunk(bytes);
          return ((count << 4) | COPY_COMPLETED) >>> 0;
        }
        if (stream.pendingRead !== null && stream.pendingRead.len > 0) {
          const {ptr: rptr, len: rlen} = stream.pendingRead;
          stream.pendingRead = null;
          const n = Math.min(bytes.length, rlen);
          new Uint8Array(this.#memory.buffer, rptr, n).set(
            bytes.subarray(0, n),
          );
          if (n < bytes.length) {
            stream.chunks.push(bytes.subarray(n).slice());
          }
          this.enqueueReadyEvent(
            EVENT_STREAM_READ,
            stream.readable,
            ((n << 4) | COPY_COMPLETED) >>> 0,
          );
          return ((count << 4) | COPY_COMPLETED) >>> 0;
        }
        stream.chunks.push(bytes);
        return ((count << 4) | COPY_COMPLETED) >>> 0;
      };
    }
    if (name === 'stream.read') {
      return (readableHandle, ptr, len) => {
        const stream = this.#byteStreams.get(readableHandle >>> 0);
        if (!stream) return COPY_DROPPED;
        const maxLen = len >>> 0;
        if (stream.chunks.length > 0 && maxLen > 0) {
          let copied = 0;
          const dst = new Uint8Array(this.#memory.buffer, ptr >>> 0, maxLen);
          while (copied < maxLen && stream.chunks.length > 0) {
            const head = stream.chunks[0];
            const avail = head.length - stream.headOffset;
            const take = Math.min(avail, maxLen - copied);
            dst.set(
              head.subarray(stream.headOffset, stream.headOffset + take),
              copied,
            );
            copied += take;
            stream.headOffset += take;
            if (stream.headOffset >= head.length) {
              stream.chunks.shift();
              stream.headOffset = 0;
            }
          }
          return ((copied << 4) | COPY_COMPLETED) >>> 0;
        }
        if (stream.writableClosed) {
          return COPY_DROPPED;
        }
        stream.pendingRead = {ptr: ptr >>> 0, len: maxLen};
        return BLOCKED;
      };
    }
    if (name === 'stream.drop-readable') {
      return (readableHandle) => {
        const h = readableHandle >>> 0;
        const stream = this.#byteStreams.get(h);
        if (stream) {
          stream.readableDropped = true;
          stream.chunks.length = 0;
          stream.pendingRead = null;
          this.#byteStreams.delete(h);
          if (stream.onReadableDrop) stream.onReadableDrop();
        }
        this.#removeWaitableFromSets(h);
      };
    }
    if (name === 'stream.drop-writable') {
      return (writableHandle) => {
        const h = writableHandle >>> 0;
        const stream = this.#byteStreams.get(h);
        if (stream) {
          stream.writableClosed = true;
          this.#byteStreams.delete(h);
          if (stream.consumer !== null) {
            stream.consumer.onClose();
          } else if (stream.pendingRead !== null) {
            stream.pendingRead = null;
            this.enqueueReadyEvent(
              EVENT_STREAM_READ,
              stream.readable,
              COPY_DROPPED,
            );
          }
        }
        this.#removeWaitableFromSets(h);
      };
    }
    if (name.startsWith('stream.read#')) {
      return (streamHandle, ptr, len) => {
        const stream = this.#typedStreams.get(streamHandle >>> 0);
        if (!stream) return COPY_DROPPED;
        const maxItems = len >>> 0;
        if (stream.queue.length > 0 && maxItems > 0) {
          const limit = stream.itemSize > 0 ? maxItems : 1;
          const count = Math.min(stream.queue.length, limit);
          for (let i = 0; i < count; i++) {
            const item = stream.queue.shift();
            stream.writeItem(
              this.#memory,
              this.#realloc,
              (ptr >>> 0) + i * stream.itemSize,
              item,
            );
          }
          return ((count << 4) | COPY_COMPLETED) >>> 0;
        }
        if (stream.closed) {
          return COPY_DROPPED;
        }
        stream.pendingRead = {ptr: ptr >>> 0, len: maxItems};
        return BLOCKED;
      };
    }
    if (name.startsWith('stream.drop-readable#')) {
      return (streamHandle) => {
        const h = streamHandle >>> 0;
        const stream = this.#typedStreams.get(h);
        if (stream) {
          stream.droppedByGuest = true;
          stream.queue.length = 0;
          stream.pendingRead = null;
          this.#typedStreams.delete(h);
          if (stream.onDrop) stream.onDrop();
        }
        this.#removeWaitableFromSets(h);
      };
    }
    if (name.startsWith('future.new#')) {
      const isWake = name === 'future.new#wake';
      return () => {
        const readable = this.allocHandle();
        const writable = this.allocHandle();
        this.#futures.set(readable, {
          kind: isWake ? 'wake' : 'pair',
          peer: writable,
          resolved: false,
          value: undefined,
          writeValue: null,
          pendingRead: null,
          dropped: false,
        });
        this.#futures.set(writable, {
          kind: isWake ? 'wake' : 'pair',
          peer: readable,
          resolved: false,
          value: undefined,
          writeValue: null,
          pendingRead: null,
          dropped: false,
        });
        return (BigInt(writable) << 32n) | BigInt(readable);
      };
    }
    if (name.startsWith('future.read#')) {
      return (end, ptr) => {
        const fut = this.#futures.get(end >>> 0);
        if (!fut || fut.dropped) return COPY_DROPPED;
        if (fut.resolved) {
          if (fut.writeValue && this.#memory !== null) {
            fut.writeValue(this.#memory, this.#realloc, ptr >>> 0, fut.value);
          }
          return COPY_COMPLETED;
        }
        fut.pendingRead = {ptr: ptr >>> 0};
        return BLOCKED;
      };
    }
    if (name.startsWith('future.write#')) {
      return (end, _ptr) => {
        const w = this.#futures.get(end >>> 0);
        if (!w || w.dropped) return COPY_DROPPED;
        const r = this.#futures.get(w.peer);
        if (r && !r.dropped) {
          r.resolved = true;
          if (r.pendingRead !== null) {
            r.pendingRead = null;
            this.enqueueReadyEvent(EVENT_FUTURE_READ, w.peer, COPY_COMPLETED);
          }
          return COPY_COMPLETED;
        }
        return COPY_DROPPED;
      };
    }
    if (
      name.startsWith('future.drop-readable#') ||
      name.startsWith('future.drop-writable#')
    ) {
      return (end) => {
        const h = end >>> 0;
        const fut = this.#futures.get(h);
        if (fut) {
          fut.dropped = true;
          if (name.startsWith('future.drop-writable#') && fut.peer !== 0) {
            const peer = this.#futures.get(fut.peer);
            if (peer && !peer.resolved && peer.pendingRead !== null) {
              peer.pendingRead = null;
              peer.dropped = true;
              this.enqueueReadyEvent(EVENT_FUTURE_READ, fut.peer, COPY_DROPPED);
            }
          }
          this.#futures.delete(h);
        }
        this.#removeWaitableFromSets(h);
      };
    }
    throw new Error(`Unsupported canonical builtin '${name}'`);
  }

  // --------------------------------------------------------------------------
  // Task execution & event pump
  // --------------------------------------------------------------------------

  /**
   * Wait until the component task completes (returns, exits, stops, or traps).
   */
  waitDone() {
    if (this.#outcome !== null) {
      return Promise.resolve(this.#outcome);
    }
    return new Promise((resolve) => {
      this.#doneResolvers.push(resolve);
    });
  }

  /**
   * Invoke the component's entry export (`entryFn`), driving its async
   * callback loop until it exits, calls `wasi:cli/exit`, stops, or traps.
   * @param {() => number} entryFn
   */
  startEntry(entryFn) {
    this.#inGuest = true;
    try {
      const code = entryFn();
      if (this.#callbackFn !== null) {
        this.#handleCallbackResult(code);
      } else {
        this.#finish({
          outcome: 'returned',
          exitCode: this.#taskReturnCode ?? 0,
        });
      }
    } catch (err) {
      this.#handleGuestError(err);
    } finally {
      this.#inGuest = false;
    }

    if (!this.#finished) {
      this.#schedulePump();
    }
    return this.waitDone();
  }

  /**
   * Enqueue a ready event for a waitable and schedule the callback pump.
   * @param {number} event
   * @param {number} waitable
   * @param {number} code
   */
  enqueueReadyEvent(event, waitable, code) {
    if (this.#disposed || this.#finished) return;
    this.#readyEvents.push({event, waitable, code});
    this.#schedulePump();
  }

  #schedulePump() {
    if (this.#pumpScheduled || this.#disposed || this.#finished) return;
    this.#pumpScheduled = true;
    queueMicrotask(() => {
      this.#pumpScheduled = false;
      this.#pumpEvents();
    });
  }

  #pumpEvents() {
    if (
      this.#disposed ||
      this.#finished ||
      this.#inGuest ||
      this.#waitingSet === 0 ||
      this.#callbackFn === null
    ) {
      return;
    }
    while (
      !this.#disposed &&
      !this.#finished &&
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
      } catch (err) {
        this.#handleGuestError(err);
      } finally {
        this.#inGuest = false;
      }
    }
    if (!this.#finished && this.#onIdle) {
      this.#onIdle();
    }
  }

  #handleCallbackResult(code) {
    const tag = code & CALLBACK_CODE_MASK;
    if (tag === CALLBACK_EXIT || this.#hasReturnedMain) {
      this.#waitingSet = 0;
      this.#finish({
        outcome: 'returned',
        exitCode: this.#taskReturnCode ?? 0,
      });
    } else if (tag === CALLBACK_WAIT) {
      this.#waitingSet = code >>> 4;
    }
  }

  #handleGuestError(err) {
    if (err instanceof WasiExit) {
      this.#waitingSet = 0;
      this.#finish({outcome: 'exited', exitCode: err.code});
    } else {
      this.#waitingSet = 0;
      if (this.#onTrap) {
        this.#onTrap(err);
      }
      this.#finish({
        outcome: 'trapped',
        exitCode: 1,
        trapMessage: err instanceof Error ? err.message : String(err),
      });
    }
  }

  #finish(outcome) {
    if (this.#finished) return;
    this.#finished = true;
    this.#outcome = outcome;
    this.#cleanupActiveHandles();
    const resolvers = this.#doneResolvers.splice(0);
    for (const r of resolvers) {
      r(outcome);
    }
  }

  #removeWaitableFromSets(waitable) {
    const setId = this.#waitableMembership.get(waitable);
    if (setId !== undefined) {
      this.#waitableSets.get(setId)?.delete(waitable);
      this.#waitableMembership.delete(waitable);
    }
  }

  #cleanupActiveHandles() {
    for (const rec of this.#subtasks.values()) {
      rec.cancelled = true;
      if (rec.timer) clearTimeout(rec.timer);
      if (rec.onCancel) rec.onCancel();
    }
    this.#subtasks.clear();
    // Drop any remaining resources (e.g. `raw-mode` on abrupt exit/stop/trap).
    for (const rec of this.#resources.values()) {
      if (rec.onDrop) {
        rec.onDrop(rec.value);
      }
    }
    this.#resources.clear();
  }

  /**
   * Stop execution cleanly (e.g. Ctrl+C / cancellation).
   */
  stop() {
    if (this.#finished) return;
    this.#disposed = true;
    this.#waitingSet = 0;
    this.#finish({outcome: 'stopped', exitCode: 130});
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    if (!this.#finished) {
      this.#finish({outcome: 'stopped', exitCode: 130});
    } else {
      this.#cleanupActiveHandles();
    }
  }
}
