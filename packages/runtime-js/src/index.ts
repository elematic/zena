import {numberImports} from './number-format.js';
import {hostTimeImports} from './time-host.js';

export {numberImports, hostTimeImports};

/**
 * `zena:host:string`: the `String` methods a `--target zena-js` module calls
 * (stdlib `core/string-js-host.zena`), JavaScript's own, each with the receiver
 * as the first argument. Arrows rather than `Function.prototype.call`
 * bound to each method: V8 calls an arrow from Wasm faster, by about a
 * quarter in `split`'s tight loop of `indexOf` calls.
 */
export const stringImports = {
  toLowerCase: (s: string) => s.toLowerCase(),
  toUpperCase: (s: string) => s.toUpperCase(),
  indexOf: (s: string, needle: string, from: number) => s.indexOf(needle, from),
  replaceAll: (s: string, needle: string, replacement: string) =>
    s.replaceAll(needle, replacement),
};

/**
 * `zena:host:url`: the host's WHATWG `URL`, which a `--target zena-js` module's
 * `zena:url` uses in place of its own parser (stdlib `url/url-js.zena`):
 * `URL.parse` itself, and `get_<component>` and `set_<component>` for each
 * accessor on `URL.prototype`, with the `URL` as the first argument.
 */
export const urlImports: Record<string, Function> = {parse: URL.parse};
for (const name of Object.getOwnPropertyNames(URL.prototype)) {
  urlImports[`get_${name}`] = (url: Record<string, unknown>) => url[name];
  urlImports[`set_${name}`] = (url: Record<string, unknown>, value: string) => {
    url[name] = value;
  };
}

/**
 * `zena:host:random`: the host's `crypto.getRandomValues`, which a
 * `--target zena-js` module's `zena:random` draws from (stdlib
 * `random/source-js.zena`), one 32-bit word per call.
 */
const randomWord = new Uint32Array(1);
export const randomImports = {
  u32: () => crypto.getRandomValues(randomWord)[0],
};

export interface ZenaImports {
  env?: Record<string, Function>;
  console?: Record<string, Function>;
  // Values may be `WebAssembly.Suspending` objects, not just functions.
  time?: Record<string, unknown>;
  /** Overrides for the `js` imports behind `zena:js`'s `toPromise`. */
  js?: Record<string, unknown>;
  /**
   * The imports behind `zena:fetch`.
   * Pass `false` to completely omit the `web` namespace from imports (causing LinkError if imported).
   * Pass an object to override specific `web.*` functions.
   */
  web?: Record<string, unknown> | boolean;
  /**
   * Controls the `fetch` import in the `web` namespace:
   * - `true`: enable using `globalThis.fetch`
   * - `false` or `undefined` (default): fetch is disabled (opt-in)
   * - `Function`: custom or mock fetch implementation, e.g. `(url: string, init?: RequestInit) => Promise<Response>`
   */
  fetch?: boolean | typeof globalThis.fetch;
  /**
   * The module the program's string literals are imported from: what it
   * was built with `--imported-string-constants`. Defaults to `'_'`.
   * Ignored when `instantiate` is given a `WebAssembly.Module`, which was
   * compiled with its own.
   */
  importedStringConstants?: string;
  /**
   * Enable the `wasm:js-prototypes` builtin (`js-prototypes`) when compiling
   * modules built with `--js-prototypes`. Exported class constructors are
   * attached to `instance.exports` as well as `createImports().constructors`.
   */
  jsPrototypes?: boolean;
  /**
   * Promise-returning host functions, exposed to Zena as async imports
   * (async.md §4, Level 2). Keyed by import module, then by name.
   *
   * Zena mints a handle and passes it out with the call:
   *
   * ```zena
   * @external("db", "lookup")
   * declare function __lookup(handle: i32, key: String, len: i32): void;
   *
   * export let lookup = (key: String): Future<String> => {
   *   let p = pending<String>();
   *   __lookup(p.handle, key, key.length);
   *   return p.future;
   * };
   * ```
   *
   * The function written here does *not* see the handle — it takes the
   * remaining arguments and returns a promise, and `kind` says which
   * payload the handle was registered for:
   *
   * ```ts
   * let exports: WebAssembly.Exports;
   * const instance = await instantiate(wasm, {
   *   asyncImports: {
   *     db: {
   *       lookup: {
   *         kind: 'string',
   *         fn: (ref: unknown, len: number) =>
   *           database.get(createStringReader(exports)(ref, len)),
   *       },
   *     },
   *   },
   * });
   * exports = instance.exports;
   * ```
   *
   * Wrapping them here rather than by hand is what keeps `run()` honest:
   * these operations share the outstanding-work count with timers, so a
   * program is not "finished" while one is in flight.
   */
  asyncImports?: Record<
    string,
    Record<
      string,
      {
        kind: CompletionKind;
        fn: (...args: any[]) => PromiseLike<unknown> | unknown;
      }
    >
  >;
  /**
   * Initial files for `zena:fs` on the `zena-js` target, mapping virtual paths
   * (such as `'input.txt'`) to their UTF-8 text contents.
   */
  files?: Record<string, string>;
  [key: string]: any;
}

/**
 * A JavaScript Error representing an uncaught exception from a Zena WebAssembly module.
 *
 * WebAssembly.Exception does not inherit from Error and lacks standard .stack and
 * .message properties in V8. ZenaException wraps it with the real call stack
 * captured inside WebAssembly.
 */
export class ZenaException extends Error {
  readonly wasmException?: unknown;

  constructor(message: string, options?: {cause?: unknown; stack?: string}) {
    super(message, {cause: options?.cause});
    this.name = 'ZenaException';
    this.wasmException = options?.cause;
    if (options?.stack) {
      const lines = options.stack.split('\n');
      const frameLines = lines.filter(
        (line) =>
          line.trim().startsWith('at ') && !line.includes('captureStackTrace'),
      );
      if (frameLines.length > 0) {
        this.stack = `${this.name}: ${message}\n${frameLines.join('\n')}`;
      } else {
        const firstAt = options.stack.indexOf('    at ');
        this.stack =
          firstAt !== -1
            ? `${this.name}: ${message}\n${options.stack.slice(firstAt)}`
            : options.stack;
      }
    }
  }
}

/** Check if a value is an instance of WebAssembly.Exception. */
export function isWebAssemblyException(val: unknown): boolean {
  const wasmGlobal =
    typeof WebAssembly !== 'undefined'
      ? (WebAssembly as unknown as {Exception?: Function})
      : undefined;
  return (
    val != null &&
    typeof val === 'object' &&
    (val.constructor?.name === 'Exception' ||
      val.constructor?.name === 'WebAssembly.Exception' ||
      (typeof wasmGlobal?.Exception === 'function' &&
        val instanceof wasmGlobal.Exception))
  );
}

/**
 * Convert any caught value (including WebAssembly.Exception) to a standard JavaScript Error.
 */
export function toError(
  err: unknown,
  exports?: WebAssembly.Exports,
  lastCaptured?: Error | null,
): Error {
  if (err instanceof Error && !(err instanceof ZenaException && !err.stack)) {
    return err;
  }
  if (isWebAssemblyException(err)) {
    let message = 'Zena runtime exception';
    let stack: string | undefined = lastCaptured?.stack;

    if (exports) {
      try {
        const getMsg = exports['getLastErrorMessage'] as
          (() => unknown) | undefined;
        if (typeof getMsg === 'function') {
          const msgRef = getMsg();
          if (msgRef != null) {
            const getLen = exports['$stringGetLength'] as
              ((s: unknown) => number) | undefined;
            const len = getLen ? getLen(msgRef) : undefined;
            if (len != null || exports['$stringGetHandle']) {
              message = createStringReader(exports)(msgRef, len);
            }
          }
        }
      } catch {}

      try {
        const getStack = exports['getLastErrorStack'] as
          (() => unknown) | undefined;
        if (typeof getStack === 'function') {
          const stackRef = getStack();
          if (stackRef != null) {
            const getLen = exports['$stringGetLength'] as
              ((s: unknown) => number) | undefined;
            const len = getLen ? getLen(stackRef) : undefined;
            if (len != null || exports['$stringGetHandle']) {
              stack = createStringReader(exports)(stackRef, len);
            }
          }
        }
      } catch {}
    }

    if (!stack && lastCaptured?.stack) {
      stack = lastCaptured.stack;
    }

    return new ZenaException(message, {cause: err, stack});
  }
  return new Error(String(err));
}

/**
 * Format any error for display or logging, including WebAssembly stack traces.
 */
export function formatError(
  err: unknown,
  instanceOrExports?: WebAssembly.Instance | WebAssembly.Exports,
): string {
  const exports =
    instanceOrExports && 'exports' in instanceOrExports
      ? (instanceOrExports.exports as WebAssembly.Exports)
      : (instanceOrExports as WebAssembly.Exports | undefined);
  const e = toError(err, exports);
  return e.stack ?? e.message;
}

/**
 * ByteArray - a WASM GC array of i8 (signed bytes).
 *
 * A WASM GC array is opaque to JS: it has no indexed access, no length,
 * and no iterator. The only way to read one is to call back into wasm,
 * which is what `createStringReader` does. This alias describes the
 * shape a host function would need, not something JS can consume.
 */
export type ByteArray = Iterable<number>;

/**
 * Read a ByteArray (WASM GC array of i8) and decode it to a JavaScript string.
 *
 * @param bytes - The ByteArray from WASM
 * @param length - The length of the string (number of bytes to read)
 * @returns The decoded JavaScript string
 */
export function readByteArray(bytes: ByteArray, length: number): string {
  // Only usable on something already iterable in JS. A WASM GC array is
  // not: reading one goes through createStringReader's exported getter.
  const uint8 = new Uint8Array(length);
  let i = 0;
  for (const byte of bytes) {
    if (i >= length) break;
    // Handle signed i8 -> unsigned u8 conversion
    uint8[i++] = byte & 0xff;
  }

  // Decode UTF-8 to JavaScript string
  return new TextDecoder().decode(uint8);
}

/**
 * Zena String struct - passed from WASM as a reference.
 *
 * A Zena string is a WASM GC struct with fields:
 * - __vtable: ref (index 0)
 * - bytes: ByteArray (WASM GC array of i8) containing UTF-8 encoded data (index 1)
 * - length: i32 (index 2)
 *
 * NOTE: WASM GC structs are OPAQUE from JavaScript. You cannot access their
 * fields directly. Use exported helper functions or pass bytes/length separately.
 * This type is kept for documentation purposes only.
 */
export interface ZenaString {
  /** The vtable field (index 0) - internal, not accessible from JS */
  readonly __vtable: unknown;
  /** The bytes field (index 1) - a WASM GC array of i8, NOT accessible from JS */
  readonly bytes: ByteArray;
  /** The length field (index 2), NOT accessible from JS */
  readonly length: number;
}

/**
 * @deprecated WASM GC structs are opaque from JavaScript. Use readByteArray instead.
 */
export function readZenaString(zenaString: ZenaString): string {
  // This function cannot work because WASM GC structs are opaque from JS.
  // Kept for backwards compatibility warning.
  throw new Error(
    'WASM GC structs are opaque from JavaScript. ' +
      'Pass ByteArray and length separately to host functions.',
  );
}

/**
 * @deprecated WASM GC structs are opaque from JavaScript.
 */
export function isZenaString(value: unknown): value is ZenaString {
  // WASM GC structs don't expose their fields to JavaScript
  // This check will always fail for actual WASM GC structs
  return false;
}

/**
 * Create a string reader that uses an exported getter function.
 *
 * This is the V8-recommended pattern for reading WASM GC arrays from JS:
 * - WASM exports a getter function $stringGetByte(externref, i32) -> i32
 * - JS receives the string as externref and iterates calling the getter
 *
 * A call per byte looks like the slow option and is the fast one. The
 * dart2wasm team measured the copy being faster driven from JS than
 * from wasm, because V8 optimizes JS calling wasm better than the
 * reverse, and dart2wasm generates this same loop
 * (https://github.com/WebAssembly/gc/issues/568#issuecomment-2469934328).
 * The optimization is V8's Wasm-into-JS inlining, and Jakob Kummerow
 * (V8) notes it triggers only for nullable `externref` parameters — not
 * `anyref`, not typed references — which is why `$stringGetByte` takes
 * `externref` and casts inside
 * (https://github.com/WebAssembly/gc/issues/568#issuecomment-2470464481).
 *
 * So keep the loop shape: a monomorphic call to `getByte` with the ref
 * and an integer, nothing else in the body. Replacing it with a bulk
 * copy export driven from wasm gives the inlining up.
 * See docs/design/host-interop.md, "Strings".
 *
 * @param exports - The WASM instance exports containing $stringGetByte
 * @returns A function that reads a string from externref + length
 */
export function createStringReader(exports: WebAssembly.Exports) {
  const getHandle = exports.$stringGetHandle as
    ((str: unknown) => string) | undefined;
  const getByte = exports.$stringGetByte as
    ((str: unknown, index: number) => number) | undefined;

  return (strRef: unknown, length?: number): string => {
    if (typeof strRef === 'string') {
      return strRef;
    }
    if (getHandle) {
      return getHandle(strRef);
    }
    if (!getByte) {
      throw new Error(
        '$stringGetByte or $stringGetHandle export not found. ' +
          'Make sure the WASM module exports the string getter function.',
      );
    }

    const len = length ?? 0;
    const bytes = new Uint8Array(len);
    for (let i = 0; i < len; i++) {
      // Handle signed i8 -> unsigned u8 conversion
      bytes[i] = getByte(strRef, i) & 0xff;
    }
    return new TextDecoder().decode(bytes);
  };
}

/**
 * Create a string writer that uses exported create/set functions.
 *
 * This is the inverse of createStringReader — it creates a Zena String
 * from a JavaScript string by:
 * 1. Encoding the JS string to UTF-8 bytes
 * 2. Calling $stringCreate(len) to allocate an empty String of that length
 * 3. Calling $stringSetByte(str, i, byte) for each byte
 *
 * @param exports - The WASM instance exports containing $stringCreate and $stringSetByte
 * @returns A function that converts a JS string to a Zena String externref
 */
export function createStringWriter(exports: WebAssembly.Exports) {
  const create = exports.$stringCreate as ((arg: any) => unknown) | undefined;
  const setByte = exports.$stringSetByte as
    ((str: unknown, index: number, value: number) => void) | undefined;

  const encoder = new TextEncoder();

  return (jsString: string): unknown => {
    if (!create) {
      throw new Error(
        '$stringCreate export not found. ' +
          'Make sure the WASM module exports the string creation functions.',
      );
    }
    if (!setByte) {
      return create(jsString);
    }

    const bytes = encoder.encode(jsString);
    const strRef = create(bytes.length);
    for (let i = 0; i < bytes.length; i++) {
      setByte(strRef, i, bytes[i]);
    }
    return strRef;
  };
}

/**
 * Create default console imports that handle Zena types.
 *
 * String logging uses the V8-recommended pattern:
 * - WASM passes the string ref (as externref) and length
 * - JS iterates calling the exported $stringGetByte function
 *
 * This is more efficient than the streaming approach because:
 * - Only 1 host call instead of N+2 (start + N bytes + end)
 * - JS engine can optimize the loop better than WASM calling into JS repeatedly
 *
 * @param getExports - Function to lazily get exports (for deferred binding)
 * @returns Console import object with log, error, warn, info, debug methods
 */
export function createConsoleImports(
  getExports?: () => WebAssembly.Exports | undefined,
): Record<string, Function> {
  // Lazy reader - will be initialized when first string is logged
  let readString: ((strRef: unknown, length: number) => string) | null = null;

  const getReader = () => {
    if (!readString && getExports) {
      const exports = getExports();
      if (exports) {
        readString = createStringReader(exports);
      }
    }
    return readString;
  };

  const logString =
    (method: 'log' | 'error' | 'warn' | 'info' | 'debug') =>
    (strRef: unknown, len?: number) => {
      if (typeof strRef === 'string') {
        console[method](strRef);
        return;
      }
      const reader = getReader();
      if (reader) {
        console[method](reader(strRef, len!));
      } else {
        // Fallback if exports not available yet
        console[method](`[String: length=${len}]`);
      }
    };

  return {
    log_i32: (arg: number) => console.log(arg),
    log_f32: (arg: number) => console.log(arg),

    // String methods using exported getter
    log_string: logString('log'),
    error_string: logString('error'),
    warn_string: logString('warn'),
    info_string: logString('info'),
    debug_string: logString('debug'),
  };
}

/** Tracks pending timer wakes for one instance, so `run()` can tell
 * when a program has finished. Keyed by the instance's exports. */
const idleWaiters = new WeakMap<object, () => Promise<void>>();

export interface TimeHost {
  imports: Record<string, unknown>;
  /** Resolves once no scheduled wake is outstanding. */
  idle(): Promise<void>;
}

/**
 * The `time` host backing `zena:time` on a non-WASI host.
 *
 * `sleep_ms` is an ordinary host-async operation: it settles the handle
 * Zena minted once the timeout elapses, through exactly the same
 * completion path `fetch` or any other import uses. Nothing blocks and
 * nothing polls, which is the only workable answer on a browser main
 * thread — and it means a timer needs no mechanism of its own.
 *
 * Time crosses as f64 milliseconds so no BigInt marshalling is involved.
 *
 * This inherits `setTimeout`'s web semantics deliberately, including the
 * >=4ms floor browsers impose once timeouts nest more than five deep.
 */
export function createTimeHost(
  getExports?: () => WebAssembly.Exports | undefined,
  work: PendingWork = createPendingWork(),
  hostAsync: HostAsync = createHostAsync(getExports, work),
): TimeHost {
  // The timers still pending, by handle: each one's way to clear itself
  // and settle at once, for `sleep_cancel`.
  const sleeping = new Map<number, () => void>();
  return {
    imports: {
      now_ms: (): number => performance.now(),
      sleep_ms: (handle: number, ms: number): void => {
        hostAsync.settle(
          handle,
          new Promise<void>((resolve) => {
            const timer = setTimeout(
              () => {
                sleeping.delete(handle);
                resolve();
              },
              ms > 0 ? ms : 0,
            );
            sleeping.set(handle, () => {
              clearTimeout(timer);
              sleeping.delete(handle);
              resolve();
            });
          }),
          'void',
        );
      },
      // A sleep whose frame was cancelled: settling it now drops it from
      // the outstanding work, so run() does not wait out its deadline. A
      // handle that fired is gone already, and handles are never reused.
      sleep_cancel: (handle: number): void => {
        sleeping.get(handle)?.();
      },
    },
    idle: work.idle,
  };
}

/**
 * Outstanding host work, shared by every source that can settle a Zena
 * future from the JS event loop.
 *
 * `run()` needs to know when a program is finished, and on a host that
 * cannot block that is not something the module can report: `main`
 * returns with work pending by design. What actually ends a program is
 * the JS side running out of things that could still call back in — so
 * the count lives here, and timers and host I/O share it. Two separate
 * counters would let `run()` resolve while the other kind was still in
 * flight.
 */
interface PendingWork {
  /** Register one outstanding operation. */
  enter(): void;
  /** Retire one, after any re-entry into the module it caused. */
  leave(): void;
  /**
   * Record a failure that happened while re-entering the module.
   *
   * Calling back into wasm from a timer or a promise handler means any
   * throw lands on a stack no caller owns — it would surface as an
   * unhandled rejection and the program would go on to fail later with
   * something less informative (a drain that never settles reports a
   * deadlock). Recording it here hands it to `run()`, which is the one
   * place a caller is waiting. First failure wins; the module is not in
   * a state where later ones say more.
   */
  fail(error: unknown): void;
  /** Resolves once nothing is outstanding, or rejects with the first
   * failure recorded above. */
  idle(): Promise<void>;
}

function createPendingWork(): PendingWork {
  let outstanding = 0;
  let failure: {error: unknown} | null = null;
  const waiters: Array<{
    resolve: () => void;
    reject: (e: unknown) => void;
  }> = [];

  const release = () => {
    for (const waiter of waiters.splice(0)) {
      if (failure) {
        waiter.reject(failure.error);
      } else {
        waiter.resolve();
      }
    }
  };

  return {
    enter: () => {
      outstanding += 1;
    },
    leave: () => {
      outstanding -= 1;
      // A drain that armed another timer or started more host work
      // bumped the count again before we got here, so zero really does
      // mean "nothing left anywhere".
      if (outstanding === 0) {
        release();
      }
    },
    fail: (error: unknown) => {
      failure ??= {error};
      release();
    },
    idle: (): Promise<void> => {
      if (failure) {
        return Promise.reject(failure.error);
      }
      if (outstanding === 0) {
        return Promise.resolve();
      }
      return new Promise<void>((resolve, reject) =>
        waiters.push({resolve, reject}),
      );
    },
  };
}

/** Ping the module's drain loop, if it has one. Modules that never
 * reach `zena:async` do not export it, and pinging them is a no-op. */
function drainModule(getExports?: () => WebAssembly.Exports | undefined) {
  const drain = getExports?.()?.['__zena_drain'] as (() => void) | undefined;
  drain?.();
}

/** The payload types a host completion can carry — the closed set of
 * things a JS host can hand to wasm, which is why Zena needs one export
 * per kind and no more. `extern` delivers a JS object by reference: the
 * value crosses uncopied into the wasm GC heap, and the engine's
 * unified garbage collector owns its lifetime from there. */
export type CompletionKind = 'void' | 'i32' | 'f64' | 'string' | 'extern';

export interface HostAsync {
  /**
   * Settle a Zena handle with the outcome of some JS work.
   *
   * The handle came from `pending<T>()` on the Zena side, which handed
   * it out with the request. `kind` says which `__zena_complete_*`
   * export to call, and must match the `T` the handle was registered
   * for — if it does not, Zena throws naming both, rather than coercing.
   *
   * A rejection settles the handle as a failed future carrying the
   * rejection's message, whatever `kind` says: failure needs no payload.
   */
  settle(
    handle: number,
    work: PromiseLike<unknown> | unknown,
    kind: CompletionKind,
  ): void;
  /**
   * Wrap a promise-returning function as a Zena host-async import.
   *
   * The wrapped function takes the handle as its first argument, which
   * is the calling convention a Zena `@external` declaration is written
   * to: `declare function fetchText(handle: i32, url: String): void`.
   */
  wrap<A extends unknown[]>(
    fn: (...args: A) => PromiseLike<unknown> | unknown,
    kind: CompletionKind,
  ): (handle: number, ...args: A) => void;
  /** Resolves once no host operation is outstanding. */
  idle(): Promise<void>;
}

/**
 * The JS half of `zena:js` (async.md §4, Level 2).
 *
 * When the work finishes, call the module's `__zena_complete_<kind>`
 * export with the handle and the value, then `__zena_drain()`. That is
 * the whole protocol — the handle the host was given already names the
 * future, so nothing has to be looked up or asked back for.
 *
 * There are no imports here. Zena calls out to start an operation
 * through whatever `@external` the binding declares; the host calls back
 * in through the completion exports. Neither side polls the other.
 */
export function createHostAsync(
  getExports?: () => WebAssembly.Exports | undefined,
  work: PendingWork = createPendingWork(),
): HostAsync {
  let writeString: ((s: string) => unknown) | null = null;
  const toZenaString = (s: string): unknown => {
    if (!writeString) {
      const exports = getExports?.();
      if (!exports) {
        throw new Error(
          'host_async: cannot build a Zena string before instantiation',
        );
      }
      writeString = createStringWriter(exports);
    }
    return writeString(s);
  };

  const completionExport = (name: string): Function => {
    const fn = getExports?.()?.[name];
    if (typeof fn !== 'function') {
      throw new Error(
        `host_async: the module does not export ${name}. ` +
          'A module only exports the completion entry points if it ' +
          "imports 'zena:js'.",
      );
    }
    return fn;
  };

  const complete = (handle: number, value: unknown, kind: CompletionKind) => {
    switch (kind) {
      case 'void':
        completionExport('__zena_complete_void')(handle);
        return;
      case 'i32':
        completionExport('__zena_complete_i32')(handle, Number(value) | 0);
        return;
      case 'f64':
        completionExport('__zena_complete_f64')(handle, Number(value));
        return;
      case 'string':
        completionExport('__zena_complete_string')(
          handle,
          toZenaString(String(value)),
        );
        return;
      case 'extern':
        completionExport('__zena_complete_extern')(handle, value);
        return;
    }
    throw new Error(`host_async: unknown completion kind '${kind}'`);
  };

  const fail = (handle: number, reason: unknown) => {
    const message = reason instanceof Error ? reason.message : String(reason);
    completionExport('__zena_complete_error')(handle, toZenaString(message));
  };

  const settle = (
    handle: number,
    value: PromiseLike<unknown> | unknown,
    kind: CompletionKind,
  ) => {
    work.enter();
    Promise.resolve(value).then(
      (v) => {
        try {
          complete(handle, v, kind);
          drainModule(getExports);
        } catch (e) {
          // The module threw while we were settling it — a mismatched
          // payload, a completion for a spent handle, or an error out of
          // the resumed code. Hand it to run(); nobody owns this stack.
          work.fail(e);
        } finally {
          work.leave();
        }
      },
      (e) => {
        try {
          fail(handle, e);
          drainModule(getExports);
        } catch (inner) {
          work.fail(inner);
        } finally {
          work.leave();
        }
      },
    );
  };

  return {
    settle,
    wrap:
      <A extends unknown[]>(
        fn: (...args: A) => PromiseLike<unknown> | unknown,
        kind: CompletionKind,
      ) =>
      (handle: number, ...args: A): void => {
        try {
          settle(handle, fn(...args), kind);
        } catch (e) {
          // A synchronous throw is the operation failing, not the host
          // failing: report it through the handle like any rejection,
          // rather than unwinding back into wasm.
          settle(handle, Promise.reject(e), kind);
        }
      },
    idle: work.idle,
  };
}

export interface PromiseHost {
  /** The `js` import module that `zena:js`'s `toPromise` calls. */
  imports: Record<string, unknown>;
}

/**
 * The JS half of `zena:js`'s `toPromise`: the promises Zena hands out.
 *
 * Zena asks for a promise under an id it chose (`promise_new`), returns
 * it to whoever wanted one, and later settles it by that id through one
 * `promise_resolve_<kind>` import, `promise_reject`, or
 * `promise_cancel`. This side only keeps each promise's `resolve` and
 * `reject` until then. It is the host-async protocol run backwards:
 * there the host settles a future Zena is holding, here Zena settles a
 * promise the host is holding.
 *
 * `promise_new` also schedules a drain for after the current call into
 * wasm returns. The future may already be settled, and a Zena waiter
 * always runs from the microtask queue, so without a drain a promise
 * made from a synchronous export would wait for whatever next happened
 * to drain the module.
 */
export function createPromiseHost(
  getExports?: () => WebAssembly.Exports | undefined,
  work: PendingWork = createPendingWork(),
): PromiseHost {
  const settlers = new Map<
    number,
    {resolve: (value: unknown) => void; reject: (reason: unknown) => void}
  >();

  let readString: ((ref: unknown, len: number) => string) | null = null;
  const fromZenaString = (ref: unknown, len: number): string => {
    if (!readString) {
      const exports = getExports?.();
      if (!exports) {
        throw new Error('js: cannot read a Zena string before instantiation');
      }
      readString = createStringReader(exports);
    }
    return readString(ref, len);
  };

  // Settling spends the id, like a host completion spends its handle: a
  // second settlement is a bug on the Zena side and says so.
  const take = (id: number) => {
    const settler = settlers.get(id);
    if (!settler) {
      throw new Error(
        `js: no promise is pending for id ${id} ` +
          '(already settled, or never created)',
      );
    }
    settlers.delete(id);
    return settler;
  };

  return {
    imports: {
      promise_new: (id: number): Promise<unknown> => {
        const promise = new Promise<unknown>((resolve, reject) => {
          settlers.set(id, {resolve, reject});
        });
        // Counted like any other callback into the module, so a throw
        // out of this drain reaches run() rather than no one.
        work.enter();
        queueMicrotask(() => {
          try {
            drainModule(getExports);
          } catch (e) {
            work.fail(e);
          } finally {
            work.leave();
          }
        });
        return promise;
      },
      promise_resolve_void: (id: number): void => {
        take(id).resolve(undefined);
      },
      promise_resolve_i32: (id: number, value: number): void => {
        take(id).resolve(value);
      },
      promise_resolve_f64: (id: number, value: number): void => {
        take(id).resolve(value);
      },
      promise_resolve_string: (id: number, ref: unknown, len: number): void => {
        take(id).resolve(fromZenaString(ref, len));
      },
      promise_resolve_extern: (id: number, value: unknown): void => {
        take(id).resolve(value);
      },
      promise_reject: (id: number, ref: unknown, len: number): void => {
        take(id).reject(new Error(fromZenaString(ref, len)));
      },
      promise_cancel: (id: number): void => {
        take(id).reject(
          new DOMException('The Zena future was cancelled', 'AbortError'),
        );
      },
    },
  };
}

/** The `js` imports alone, for callers assembling their own object. */
export function createPromiseImports(
  getExports?: () => WebAssembly.Exports | undefined,
): Record<string, unknown> {
  return createPromiseHost(getExports).imports;
}

export interface WebHostOptions {
  /**
   * Controls the `fetch` implementation:
   * - `true`: use `globalThis.fetch`
   * - `false` or `undefined` (default): fetch is disabled (opt-in)
   * - `Function`: custom or mock fetch function, e.g. `(url: string, init?: RequestInit) => Promise<Response>`
   */
  fetch?: boolean | typeof globalThis.fetch;

  /**
   * Custom overrides for specific `web.*` import functions (e.g. `response_header`, `response_status`, etc.).
   */
  overrides?: Record<string, unknown>;
}

export interface WebHost {
  imports: Record<string, unknown>;
  /** Resolves once no request is outstanding. */
  idle(): Promise<void>;
}

/**
 * The `web` host backing `zena:fetch` on a JS host.
 *
 * `fetch_start` runs the configured `fetch()` and settles the handle
 * with the `Response` object itself, as an `extern` completion — so a
 * non-2xx status is a normal completion the Zena side inspects, exactly
 * like the web, and only "no response at all" (network error, CORS
 * refusal, fetch disabled on this host) fails the future. Zena holds the
 * reference in its GC heap and passes it back to `response_status` and
 * `response_text`; the engine's unified garbage collector releases the
 * object when the Zena side drops it, so there is no registry here and
 * nothing to dispose.
 */
export function createWebHost(
  getExports?: () => WebAssembly.Exports | undefined,
  work: PendingWork = createPendingWork(),
  hostAsync: HostAsync = createHostAsync(getExports, work),
  options: WebHostOptions = {},
): WebHost {
  let readString: ((ref: unknown, len: number) => string) | null = null;
  const readZena = (ref: unknown, len: number): string => {
    if (!readString) {
      const exports = getExports?.();
      if (!exports) {
        throw new Error('web: cannot read a Zena string before instantiation');
      }
      readString = createStringReader(exports);
    }
    return readString(ref, len);
  };

  let writeString: ((s: string) => unknown) | null = null;
  const writeZena = (s: string): unknown => {
    if (!writeString) {
      const exports = getExports?.();
      if (!exports) {
        throw new Error('web: cannot write a Zena string before instantiation');
      }
      writeString = createStringWriter(exports);
    }
    return writeString(s);
  };

  const fetchFn =
    typeof options.fetch === 'function'
      ? options.fetch
      : options.fetch === true
        ? (url: string, init?: RequestInit) => {
            if (typeof globalThis.fetch !== 'function') {
              throw new Error('globalThis.fetch is not available on this host');
            }
            return init !== undefined
              ? globalThis.fetch(url, init)
              : globalThis.fetch(url);
          }
        : () => {
            throw new Error(
              'fetch is not enabled on this host: pass {fetch: true} to instantiate() to enable network access',
            );
          };

  return {
    imports: {
      fetch_start: hostAsync.wrap(
        (ref: unknown, len: number, init?: RequestInit | null) =>
          init != null
            ? fetchFn(readZena(ref, len), init)
            : fetchFn(readZena(ref, len)),
        'extern',
      ),
      request_init: (): RequestInit => ({}),
      request_method: (init: RequestInit, ref: unknown, len: number): void => {
        init.method = readZena(ref, len);
      },
      request_header: (
        init: RequestInit,
        nameRef: unknown,
        nameLen: number,
        valueRef: unknown,
        valueLen: number,
      ): void => {
        let headers = init.headers as [string, string][] | undefined;
        if (!headers) {
          headers = [];
          init.headers = headers;
        }
        headers.push([
          readZena(nameRef, nameLen),
          readZena(valueRef, valueLen),
        ]);
      },
      request_body_text: (
        init: RequestInit,
        ref: unknown,
        len: number,
      ): void => {
        init.body = readZena(ref, len);
      },
      request_body_bytes: (init: RequestInit, len: number): Uint8Array => {
        const bytes = new Uint8Array(len);
        init.body = bytes as BodyInit;
        return bytes;
      },
      bytes_set: (bytes: Uint8Array, index: number, value: number): void => {
        bytes[index] = value & 0xff;
      },
      response_status: (response: unknown): number =>
        (response as Response).status,
      response_header: (
        response: unknown,
        ref: unknown,
        len: number,
      ): unknown => {
        const name = readZena(ref, len);
        const value = (response as Response).headers.get(name);
        return value !== null ? writeZena(value) : null;
      },
      response_headers: (response: unknown): [string, string][] => {
        const entries: [string, string][] = [];
        (response as Response).headers.forEach((value, name) => {
          entries.push([name, value]);
        });
        return entries;
      },
      headers_length: (headers: [string, string][]): number => headers.length,
      headers_name: (headers: [string, string][], index: number): unknown =>
        writeZena(headers[index][0]),
      headers_value: (headers: [string, string][], index: number): unknown =>
        writeZena(headers[index][1]),
      response_text: hostAsync.wrap(
        (response: unknown) => (response as Response).text(),
        'string',
      ),
      response_bytes: hostAsync.wrap(
        async (response: unknown) =>
          new Uint8Array(await (response as Response).arrayBuffer()),
        'extern',
      ),
      bytes_length: (bytes: Uint8Array): number => bytes.length,
      bytes_get: (bytes: Uint8Array, index: number): number => bytes[index],
      ...options.overrides,
    },
    idle: work.idle,
  };
}

/** The `web` imports alone, for callers assembling their own object. */
export function createWebImports(
  getExports?: () => WebAssembly.Exports | undefined,
  options?: WebHostOptions,
): Record<string, unknown> {
  return createWebHost(getExports, undefined, undefined, options).imports;
}

/** The `time` imports alone, for callers assembling their own object. */
export function createTimeImports(
  getExports?: () => WebAssembly.Exports | undefined,
): Record<string, unknown> {
  return createTimeHost(getExports).imports;
}

/** True if the compiler emitted the split entry, i.e. `main` is async. */
export function isAsyncMain(instance: WebAssembly.Instance): boolean {
  return (
    typeof instance.exports['__zena_main_start'] === 'function' &&
    typeof instance.exports['__zena_main_result'] === 'function'
  );
}

/**
 * Run a synchronous `main` and return its value.
 *
 * Throws if `main` is async, rather than returning something that is
 * only sometimes a promise: a caller that wants a value and a caller
 * that wants a promise want different functions, and guessing which one
 * this is from the module would make every call site defensive.
 */
export function runSync(
  instance: WebAssembly.Instance,
  ...args: unknown[]
): unknown {
  if (isAsyncMain(instance)) {
    throw new Error(
      "runSync(): this module's `main` is async, so its value is not " +
        'available synchronously — use run().',
    );
  }
  const main = instance.exports['main'] as (...a: unknown[]) => unknown;
  if (typeof main !== 'function') {
    throw new Error('runSync(): the module has no `main` export');
  }
  try {
    return main(...args);
  } catch (err) {
    throw toError(err, instance.exports);
  }
}

/**
 * Run a Zena module's `main` to completion and resolve with its value.
 *
 * Always returns a promise, whether or not `main` is async — a sync
 * `main` simply resolves on the first turn.
 *
 * An async `main` needs this because on a host that cannot block — every
 * browser main thread — it returns before its timers have fired and
 * before any host I/O has come back. The compiler therefore splits it
 * into `__zena_main_start` (run the body, park the future) and
 * `__zena_main_result` (unwrap it), and this drives the pair: start the
 * program, let the event loop deliver every wake and completion, and
 * read the result once nothing is outstanding.
 *
 * `main` itself cannot be the promise-returning export: a wasm export
 * returns a wasm value, and handing back a JS promise would need JSPI,
 * which this design deliberately does not depend on.
 */
export async function run(
  instance: WebAssembly.Instance,
  ...args: unknown[]
): Promise<unknown> {
  const exports = instance.exports;
  if (!isAsyncMain(instance)) {
    return runSync(instance, ...args);
  }
  const start = exports['__zena_main_start'] as (...a: unknown[]) => void;
  const result = exports['__zena_main_result'] as () => unknown;

  try {
    start(...args);
  } catch (err) {
    throw toError(err, exports);
  }
  const idle = idleWaiters.get(exports as object);
  if (idle) {
    await idle();
  }
  try {
    return result();
  } catch (err) {
    throw toError(err, exports);
  }
}

/**
 * The options a js-target Zena module is compiled with: the JS String
 * Builtins (`wasm:js-string`) come from the engine, and the module's
 * string literals are imported as engine-interned constants from the
 * module named `_`. Pass them to `WebAssembly.compile`, or as the third
 * argument of `WebAssembly.instantiate`.
 */
export const compileOptions: WebAssembly.WebAssemblyCompileOptions = {
  builtins: ['js-string'],
  importedStringConstants: '_',
};

/**
 * The imports of a js-target Zena module, for a caller that instantiates
 * the module itself.
 */
export interface ZenaImportObject {
  /**
   * The import object: `env` (the Error stack hooks), `console`, `time`,
   * `js`, `web` and `zena:host:string`, with the caller's own merged in.
   * Spread it into the import object the module is instantiated with.
   */
  readonly imports: WebAssembly.Imports;
  /**
   * Binds the imports to the instance. Several of them read or write
   * Zena strings through the instance's exports, so call this once with
   * `instance.exports` right after instantiation.
   */
  attach(exports: WebAssembly.Exports): void;
  /** The last Error `env.captureStackTrace` made, which `toError` reports. */
  readonly lastError: Error | null;
  /** Constructors populated by `wasm:js-prototypes` `configureAll` (`env.constructors`). */
  readonly constructors: Record<string, unknown>;
}

/**
 * Builds the import object `instantiate` uses, for a caller that calls
 * `WebAssembly.instantiate` itself, to merge these imports with another
 * library's:
 *
 * ```js
 * const zena = createImports();
 * const {instance} = await WebAssembly.instantiate(
 *   bytes,
 *   {...zena.imports, ...otherImports},
 *   compileOptions,
 * );
 * zena.attach(instance.exports);
 * ```
 */
export function createImports(userImports: ZenaImports = {}): ZenaImportObject {
  // Deferred exports reference, set by `attach` after instantiation.
  let instanceExports: WebAssembly.Exports | undefined;
  let lastCapturedError: Error | null = null;

  let writeString: ((s: string) => unknown) | null = null;
  const constructors: Record<string, unknown> = {};
  const protos = new Proxy(
    {},
    {
      get: () => ({}),
    },
  );
  const envImports = {
    constructors,
    getStackTrace: () => {
      if (!writeString && instanceExports) {
        try {
          writeString = createStringWriter(instanceExports);
        } catch (e) {
          // If we can't write strings (e.g. exports missing), return null
          return null;
        }
      }
      if (!writeString) {
        return null;
      }

      const stack = new Error().stack || 'Stack trace unavailable';
      return writeString(stack);
    },
    captureStackTrace: (msgRef?: unknown, msgLen?: number) => {
      let msg = 'Zena runtime exception';
      if (msgRef != null && typeof msgLen === 'number' && instanceExports) {
        try {
          msg = createStringReader(instanceExports)(msgRef, msgLen);
        } catch {}
      }
      const err = new Error(msg);
      lastCapturedError = err;
      return err;
    },
    formatStackTrace: (err: unknown) => {
      if (err == null) {
        return null;
      }
      if (!(err instanceof Error)) {
        throw new Error(
          `formatStackTrace: expected Error instance, got ${typeof err}`,
        );
      }
      if (!writeString && instanceExports) {
        writeString = createStringWriter(instanceExports);
      }
      if (!writeString) {
        throw new Error(
          'formatStackTrace: writeString is not available (missing $stringCreate / $stringSetByte)',
        );
      }
      const stack = err.stack || 'Stack trace unavailable';
      return writeString(stack);
    },
  };

  // One tracker for both: `run()` must not resolve while either a timer
  // or a host operation could still call back into the module.
  const pending = createPendingWork();
  const hostAsync = createHostAsync(() => instanceExports, pending);
  const timeHost = createTimeHost(() => instanceExports, pending, hostAsync);
  const webOverrides =
    typeof userImports.web === 'object' && userImports.web !== null
      ? (userImports.web as Record<string, unknown>)
      : undefined;
  const webHost = createWebHost(() => instanceExports, pending, hostAsync, {
    fetch: userImports.fetch,
    overrides: webOverrides,
  });
  const fsEntries = Object.entries(userImports.files ?? {});
  const fsImports = {
    count: () => fsEntries.length,
    path: (index: number) => fsEntries[index]?.[0] ?? '',
    content: (index: number) => fsEntries[index]?.[1] ?? '',
  };
  const promiseHost = createPromiseHost(() => instanceExports, pending);
  const defaultImports: Record<string, Record<string, unknown>> = {
    env: envImports,
    protos,
    console: createConsoleImports(() => instanceExports),
    time: timeHost.imports,
    js: promiseHost.imports,
    web: webHost.imports,
    'zena:host:string': stringImports,
    'zena:host:number': numberImports,
    'zena:host:url': urlImports,
    'zena:host:time': hostTimeImports,
    'zena:host:random': randomImports,
    'zena:host:fs': fsImports,
  };
  if (userImports.web !== false) {
    defaultImports.web = webHost.imports;
  }

  const {
    asyncImports,
    fetch: _fetch,
    files: _files,
    web: _web,
    // Read by `instantiate` when it compiles; not an import module.
    importedStringConstants: _importedStringConstants,
    jsPrototypes: _jsPrototypes,
    ...plainUserImports
  } = userImports;
  const imports: Record<string, Record<string, unknown>> = {
    ...defaultImports,
    ...plainUserImports,
    env: {...defaultImports.env, ...userImports.env},
    console: {...defaultImports.console, ...userImports.console},
    time: {...defaultImports.time, ...userImports.time},
    js: {...defaultImports.js, ...userImports.js},
    web: {
      ...defaultImports.web,
      ...(typeof userImports.web === 'object' && userImports.web !== null
        ? userImports.web
        : {}),
    },
    'zena:host:string': {
      ...defaultImports['zena:host:string'],
      ...userImports['zena:host:string'],
    },
    'zena:host:number': {
      ...defaultImports['zena:host:number'],
      ...userImports['zena:host:number'],
    },
    'zena:host:url': {
      ...defaultImports['zena:host:url'],
      ...userImports['zena:host:url'],
    },
    'zena:host:time': {
      ...defaultImports['zena:host:time'],
      ...userImports['zena:host:time'],
    },
    'zena:host:random': {
      ...defaultImports['zena:host:random'],
      ...userImports['zena:host:random'],
    },
    'zena:host:fs': {
      ...defaultImports['zena:host:fs'],
      ...userImports['zena:host:fs'],
    },
  };
  if (userImports.web !== false) {
    imports.web = {...defaultImports.web, ...webOverrides};
  } else {
    delete imports.web;
  }

  // Promise-returning imports become handle-taking void imports, sharing
  // the tracker above so `run()` waits for them.
  for (const [module, fns] of Object.entries(asyncImports ?? {})) {
    const wrapped: Record<string, unknown> = {...imports[module]};
    for (const [name, spec] of Object.entries(fns)) {
      wrapped[name] = hostAsync.wrap(spec.fn, spec.kind);
    }
    imports[module] = wrapped;
  }

  // `time.sleep_ms` may be a WebAssembly.Suspending, which TypeScript's
  // ImportValue union does not yet describe.
  const importObject = imports as unknown as WebAssembly.Imports;

  return {
    imports: importObject,
    attach: (exports) => {
      instanceExports = exports;
      idleWaiters.set(exports, pending.idle);
    },
    get lastError() {
      return lastCapturedError;
    },
    constructors,
  };
}

/**
 * Instantiate a WebAssembly module with Zena default and user-provided
 * imports.
 *
 * The instance's exports are wrapped: a JS string argument becomes a Zena
 * string, a Zena string result becomes a JS string, and a trap becomes an
 * `Error` carrying the module's stack. A caller that wants the raw
 * exports, or has imports of its own to merge, uses `createImports` and
 * `WebAssembly.instantiate` directly.
 */
/**
 * Wrap raw WebAssembly exports for ergonomic JS consumption:
 * - Converts JS string arguments to Zena strings and Zena string results to JS strings.
 * - Converts Wasm traps/exceptions to JS `Error`s with stack traces.
 * - Defines JS getter/setter properties (`Object.defineProperty`) for every
 *   `get:<name>` / `set:<name>` module variable or top-level accessor export,
 *   while keeping the raw `get:<name>` and `set:<name>` functions accessible.
 */
export function wrapExports(
  rawExports: WebAssembly.Exports,
  getLastError?: () => Error | null,
  constructors?: Record<string, unknown>,
): WebAssembly.Exports {
  const wrapped: Record<string, unknown> = {};
  let writer: ((s: string) => unknown) | null = null;
  const getWriter = () => {
    if (!writer && (rawExports.$stringCreate || rawExports.$stringSetByte)) {
      try {
        writer = createStringWriter(rawExports);
      } catch {}
    }
    return writer;
  };

  const accessors = new Map<
    string,
    {get?: () => unknown; set?: (v: unknown) => void}
  >();

  for (const [key, value] of Object.entries(rawExports)) {
    if (typeof value === 'function') {
      if (key.startsWith('$string')) {
        wrapped[key] = value;
        continue;
      }
      const wrappedFn = (...args: unknown[]) => {
        try {
          const w = getWriter();
          const convertedArgs = w
            ? args.map((arg) => (typeof arg === 'string' ? w(arg) : arg))
            : args;
          const result = (value as Function)(...convertedArgs);
          if (
            result != null &&
            typeof result === 'object' &&
            rawExports.$stringGetHandle
          ) {
            try {
              return (rawExports.$stringGetHandle as Function)(result);
            } catch {
              return result;
            }
          }
          return result;
        } catch (err) {
          throw toError(err, rawExports, getLastError?.());
        }
      };
      wrapped[key] = wrappedFn;

      if (key.startsWith('get:') && key.length > 4) {
        const prop = key.slice(4);
        const entry = accessors.get(prop) ?? {};
        entry.get = () => wrappedFn();
        accessors.set(prop, entry);
      } else if (key.startsWith('set:') && key.length > 4) {
        const prop = key.slice(4);
        const entry = accessors.get(prop) ?? {};
        entry.set = (v: unknown) => {
          wrappedFn(v);
        };
        accessors.set(prop, entry);
      }
    } else {
      wrapped[key] = value;
    }
  }

  for (const [prop, {get, set}] of accessors) {
    if (!(prop in wrapped)) {
      Object.defineProperty(wrapped, prop, {
        get,
        set,
        enumerable: true,
        configurable: true,
      });
    }
  }

  if (constructors) {
    for (const [key, value] of Object.entries(constructors)) {
      if (!(key in wrapped)) {
        wrapped[key] = value;
      }
    }
  }
  return wrapped as WebAssembly.Exports;
}

export async function instantiate(
  wasm: BufferSource | WebAssembly.Module,
  userImports: ZenaImports = {},
): Promise<WebAssembly.WebAssemblyInstantiatedSource | WebAssembly.Instance> {
  const zena = createImports(userImports);

  const attach = (instance: WebAssembly.Instance): void => {
    const exports = wrapExports(
      instance.exports,
      () => zena.lastError,
      zena.constructors,
    );
    zena.attach(exports);
    Object.defineProperty(instance, 'exports', {
      value: exports,
      writable: true,
      configurable: true,
    });
  };

  if (wasm instanceof WebAssembly.Module) {
    const instance = await WebAssembly.instantiate(wasm, zena.imports);
    attach(instance);
    return instance;
  }

  // V8 14.6 / Node 26 implements the `js-prototypes` builtin name for
  // `wasm:js-prototypes` (the proposal recently renamed this to
  // `js/prototypes` / `wasm:js/prototypes`). Update alongside `js-prototypes.zena`
  // once V8/Node catches up.
  const builtins = userImports.jsPrototypes
    ? ['js-string', 'js-prototypes']
    : ['js-string'];
  const module = await WebAssembly.compile(wasm, {
    ...compileOptions,
    builtins,
    importedStringConstants: userImports.importedStringConstants ?? '_',
  });
  const instance = await WebAssembly.instantiate(module, zena.imports);
  attach(instance);
  return {module, instance};
}
