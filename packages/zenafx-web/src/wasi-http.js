/**
 * Browser-compatible `wasi:http/types@0.3.0`, `wasi:http/client@0.3.0`, and
 * `zena:host/http-server@1.0.0` host implementation for `WasiCliRunner`.
 *
 * Pure ES module with zero `node:` imports so it runs identically in browsers,
 * Web Workers, and Node.js.
 */

const textEncoder = new TextEncoder();
const textDecoder = new TextDecoder();

/**
 * @typedef {{
 *   method: string,
 *   pathWithQuery: string,
 *   scheme?: string,
 *   authority?: string,
 *   headers?: Array<[string, string]>,
 *   body?: Uint8Array | null,
 * }} SerializedHttpRequest
 */

/**
 * @typedef {{
 *   status: number,
 *   headers: Array<[string, string]>,
 *   body: Uint8Array,
 * }} SerializedHttpResponse
 */

const METHOD_TO_TAG = new Map([
  ['GET', 0],
  ['HEAD', 1],
  ['POST', 2],
  ['PUT', 3],
  ['DELETE', 4],
  ['CONNECT', 5],
  ['OPTIONS', 6],
  ['TRACE', 7],
  ['PATCH', 8],
]);

const TAG_TO_METHOD = [
  'GET',
  'HEAD',
  'POST',
  'PUT',
  'DELETE',
  'CONNECT',
  'OPTIONS',
  'TRACE',
  'PATCH',
];

const toBytes = (value) => {
  if (value instanceof Uint8Array) return value;
  if (typeof value === 'string') return textEncoder.encode(value);
  return new Uint8Array(0);
};

const isValidHeaderName = (name) =>
  name.length > 0 && /^[!#$%&'*+\-.^_`|~0-9A-Za-z]+$/.test(name);

/**
 * In-memory registry of virtual HTTP ports bound by Zena server components
 * within a single browser session (shared across `<zena-preview>`, server
 * workers, and `<zena-terminal>`).
 */
export class HttpServerRegistry {
  /** @type {Map<number, {handleRequest: (req: SerializedHttpRequest) => Promise<SerializedHttpResponse>, close?: () => void}>} */
  #servers = new Map();
  /** @type {Set<(ports: number[]) => void>} */
  #listeners = new Set();

  /**
   * Allocates and binds `requestedPort` (or an ephemeral port starting at 3000
   * when `requestedPort === 0`). Returns the bound port number.
   *
   * @param {number} requestedPort
   * @param {{handleRequest: (req: SerializedHttpRequest) => Promise<SerializedHttpResponse>, close?: () => void}} handler
   * @returns {number}
   */
  bind(requestedPort, handler) {
    let port = requestedPort | 0;
    if (port < 0 || port > 65535) {
      throw new Error(`Invalid port: ${port}`);
    }
    if (port === 0) {
      port = 3000;
      while (this.#servers.has(port) && port < 65535) {
        port += 1;
      }
      if (this.#servers.has(port)) {
        throw new Error('No ephemeral ports available');
      }
    } else if (this.#servers.has(port)) {
      throw new Error(`Address already in use: port ${port}`);
    }
    this.#servers.set(port, handler);
    this.#notify();
    return port;
  }

  /**
   * Unregisters `port` if it is currently bound to `handler` (or unconditionally
   * when `handler` is omitted).
   *
   * @param {number} port
   * @param {object} [handler]
   */
  unbind(port, handler) {
    const existing = this.#servers.get(port);
    if (!existing) return;
    if (handler !== undefined && existing !== handler) return;
    this.#servers.delete(port);
    this.#notify();
  }

  /** @returns {number[]} */
  ports() {
    return [...this.#servers.keys()].sort((a, b) => a - b);
  }

  /** @param {number} port */
  has(port) {
    return this.#servers.has(port);
  }

  /**
   * Subscribes to port binding/unbinding changes. Returns an unsubscribe fn.
   * @param {(ports: number[]) => void} listener
   * @returns {() => void}
   */
  onChange(listener) {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  }

  /**
   * Dispatches a serialized HTTP request to the server bound on `port`.
   *
   * @param {number} port
   * @param {SerializedHttpRequest} request
   * @returns {Promise<SerializedHttpResponse>}
   */
  async dispatch(port, request) {
    const server = this.#servers.get(port);
    if (!server) {
      return {
        status: 502,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: textEncoder.encode(`No server listening on port ${port}\n`),
      };
    }
    try {
      return await server.handleRequest({
        method: (request.method || 'GET').toUpperCase(),
        pathWithQuery: request.pathWithQuery || '/',
        scheme: request.scheme || 'http',
        authority: request.authority || `localhost:${port}`,
        headers: request.headers ?? [],
        body: request.body ?? null,
      });
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      return {
        status: 500,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: textEncoder.encode(`Server error: ${msg}\n`),
      };
    }
  }

  /** Closes and unregisters every bound server. */
  closeAll() {
    const entries = [...this.#servers.entries()];
    this.#servers.clear();
    for (const [, handler] of entries) {
      try {
        handler.close?.();
      } catch {
        // Ignore cleanup errors.
      }
    }
    if (entries.length > 0) {
      this.#notify();
    }
  }

  #notify() {
    const list = this.ports();
    for (const listener of this.#listeners) {
      try {
        listener(list);
      } catch {
        // Ignore listener errors.
      }
    }
  }
}

/**
 * Parses `localhost:<port>` or `127.0.0.1:<port>` authorities for loopback
 * `wasi:http/client` routing.
 *
 * @param {string | null | undefined} authority
 * @param {string} scheme
 * @returns {number | null}
 */
export function parseLoopbackPort(authority, scheme = 'http') {
  if (!authority) return null;
  const trimmed = authority.trim().toLowerCase();
  const match = /^(localhost|127\.0\.0\.1)(?::(\d+))?$/.exec(trimmed);
  if (!match) return null;
  if (match[2] !== undefined) {
    const p = Number(match[2]);
    return Number.isInteger(p) && p > 0 && p <= 65535 ? p : null;
  }
  return scheme === 'https' ? 443 : 80;
}

/**
 * Parse an HTTP authority or allowlist entry (`host`, `host:port`, `[::1]`, or
 * `[::1]:port`) into `{host, port}` where `host` is lowercased and unbracketed.
 * Rejects empty strings, wildcards, schemes, paths, and userinfo.
 *
 * @param {string} raw
 * @returns {{host: string, port: number | null} | null}
 */
function parseHostAuthority(raw) {
  if (typeof raw !== 'string') return null;
  const trimmed = raw.trim();
  if (trimmed.length === 0 || /[*/?#@\s]/.test(trimmed)) {
    return null;
  }
  let host = '';
  let portStr = null;
  if (trimmed.startsWith('[')) {
    const close = trimmed.indexOf(']');
    if (close <= 1) return null;
    host = trimmed.slice(1, close).toLowerCase();
    const rest = trimmed.slice(close + 1);
    if (rest.length > 0) {
      if (!rest.startsWith(':')) return null;
      portStr = rest.slice(1);
    }
  } else {
    const firstColon = trimmed.indexOf(':');
    const lastColon = trimmed.lastIndexOf(':');
    if (firstColon !== lastColon) {
      // Bare IPv6 address without brackets (e.g. `::1`).
      host = trimmed.toLowerCase();
    } else if (firstColon !== -1) {
      host = trimmed.slice(0, firstColon).toLowerCase();
      portStr = trimmed.slice(firstColon + 1);
    } else {
      host = trimmed.toLowerCase();
    }
  }
  if (host.length === 0) return null;
  let port = null;
  if (portStr !== null) {
    if (!/^\d+$/.test(portStr)) return null;
    const n = Number(portStr);
    if (!Number.isInteger(n) || n <= 0 || n > 65535) return null;
    port = n;
  }
  return {host, port};
}

/**
 * Fail-closed allowlist check for `wasi:http/client@0.3.0`.
 *
 * Returns `true` only when `allowedHosts` is non-empty and contains an exact
 * host match (case-insensitive) for `authority`. Entries without a port match
 * any port on that host; entries with `:port` require the exact effective port.
 *
 * @param {string} authority
 * @param {string} [scheme]
 * @param {string[] | null | undefined} [allowedHosts]
 * @returns {boolean}
 */
export function isHttpHostAllowed(
  authority,
  scheme = 'http',
  allowedHosts = [],
) {
  if (!Array.isArray(allowedHosts) || allowedHosts.length === 0) {
    return false;
  }
  const req = parseHostAuthority(authority);
  if (!req) return false;
  const normalizedScheme = String(scheme ?? '').toLowerCase();
  const effectivePort =
    req.port ??
    (normalizedScheme === 'https'
      ? 443
      : normalizedScheme === 'http'
        ? 80
        : null);
  for (const rawEntry of allowedHosts) {
    const entry = parseHostAuthority(rawEntry);
    if (!entry) continue;
    if (entry.host !== req.host) continue;
    if (entry.port === null || entry.port === effectivePort) {
      return true;
    }
  }
  return false;
}

class HttpRequestDeniedError extends Error {
  constructor(authority) {
    super(`HTTP request denied for non-allowlisted host '${authority}'`);
    this.httpDenied = true;
  }
}

/**
 * Host implementation of `wasi:http/types@0.3.0`, `wasi:http/client@0.3.0`,
 * and `zena:host/http-server@1.0.0` attached to one `CmAsyncRuntime`.
 */
export class WasiHttpHost {
  /** @type {import('./cm-async.js').CmAsyncRuntime} */
  #cm;
  /** @type {HttpServerRegistry | null} */
  #registry;
  /** @type {((port: number, server: any) => number) | null} */
  #bindBridge;
  /** @type {((port: number) => void) | null} */
  #unbindBridge;
  /** @type {((req: SerializedHttpRequest & {port?: number}) => Promise<SerializedHttpResponse>) | null} */
  #clientBridge;
  /** @type {boolean} */
  #allowExternalFetch;
  /** @type {string[] | null} */
  #allowedHosts;
  /** @type {Set<any>} */
  #ownedServers = new Set();

  /**
   * @param {import('./cm-async.js').CmAsyncRuntime} cm
   * @param {{
   *   registry?: HttpServerRegistry | null,
   *   bindPort?: ((requestedPort: number, handler: {handleRequest: (req: SerializedHttpRequest) => Promise<SerializedHttpResponse>, close: () => void}) => number) | null,
   *   unbindPort?: ((port: number) => void) | null,
   *   clientSend?: ((req: SerializedHttpRequest) => Promise<SerializedHttpResponse>) | null,
   *   allowExternalFetch?: boolean,
   *   allowedHosts?: string[] | null,
   * }} [options]
   */
  constructor(cm, options = {}) {
    this.#cm = cm;
    this.#registry = options.registry ?? null;
    this.#bindBridge = options.bindPort ?? null;
    this.#unbindBridge = options.unbindPort ?? null;
    this.#clientBridge = options.clientSend ?? null;
    this.#allowExternalFetch = Boolean(options.allowExternalFetch);
    this.#allowedHosts =
      options.allowedHosts === undefined || options.allowedHosts === null
        ? null
        : options.allowedHosts.map(String);
  }

  /**
   * Disposes all servers opened by this component instance so their virtual
   * ports are immediately released when the component exits or is cancelled.
   */
  dispose() {
    for (const srv of [...this.#ownedServers]) {
      this.#closeServerState(srv);
    }
    this.#ownedServers.clear();
  }

  /**
   * Hook for `CmAsyncRuntime`'s `onResourceDrop`.
   * @param {string} name
   * @param {number} handle
   */
  onResourceDrop(name, handle) {
    if (name === 'resource.drop#zena:host/http-server@1.0.0#server') {
      const srv = this.#cm.getResource(handle, 'http-server');
      if (srv) {
        this.#closeServerState(srv);
      }
    } else if (
      name === 'resource.drop#zena:host/http-server@1.0.0#response-writer'
    ) {
      const writer = this.#cm.getResource(handle, 'http-response-writer');
      if (writer && !writer.settled) {
        writer.settled = true;
        writer.resolve({
          status: 500,
          headers: [['content-type', 'text/plain; charset=utf-8']],
          body: textEncoder.encode(
            'Response writer dropped without response\n',
          ),
        });
      }
    }
  }

  // --------------------------------------------------------------------------
  // `wasi:http/types@0.3.0`
  // --------------------------------------------------------------------------

  typesImports() {
    const cm = this.#cm;

    const createFields = (entries = [], immutable = false) =>
      cm.registerResource('http-fields', {
        entries: entries.map(([k, v]) => [String(k), toBytes(v)]),
        immutable,
      });

    const getFields = (handle) => cm.getResource(handle, 'http-fields');

    const writeHeaderError = (retptr, code) => {
      // result<_, header-error>: tag=1 (err), header-error tag at p+4
      // 0=invalid-syntax, 1=forbidden, 2=immutable, 3=size-exceeded
      const view = new DataView(cm.memory.buffer);
      const p = retptr >>> 0;
      view.setUint8(p, 1);
      view.setUint8(p + 4, code);
    };

    const writeHeaderOk = (retptr) => {
      new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
    };

    const writeByteListArray = (values, retptr) => {
      if (values.length === 0) {
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, 0, true);
        view.setUint32((retptr >>> 0) + 4, 0, true);
        return;
      }
      const listPtr = cm.allocBytes(values.length * 8, 4);
      const written = values.map((v) => cm.writeBytes(v));
      const view = new DataView(cm.memory.buffer);
      for (let i = 0; i < written.length; i++) {
        view.setUint32(listPtr + i * 8, written[i].ptr, true);
        view.setUint32(listPtr + i * 8 + 4, written[i].len, true);
      }
      view.setUint32(retptr >>> 0, listPtr, true);
      view.setUint32((retptr >>> 0) + 4, values.length >>> 0, true);
    };

    const getRequest = (handle) => cm.getResource(handle, 'http-request');

    const getResponse = (handle) => cm.getResource(handle, 'http-response');

    return {
      // ---- fields ----
      '[constructor]fields': () => createFields([], false),

      '[static]fields.from-list': (entriesPtr, entriesLen, retptr) => {
        const count = entriesLen >>> 0;
        /** @type {Array<[string, Uint8Array]>} */
        const entries = [];
        for (let i = 0; i < count; i++) {
          const view = new DataView(cm.memory.buffer);
          const base = (entriesPtr >>> 0) + i * 16;
          const name = cm.readString(
            view.getUint32(base, true),
            view.getUint32(base + 4, true),
          );
          if (!isValidHeaderName(name)) {
            writeHeaderError(retptr, 0);
            return;
          }
          const val = cm.readBytes(
            view.getUint32(base + 8, true),
            view.getUint32(base + 12, true),
          );
          entries.push([name, val]);
        }
        const handle = createFields(entries, false);
        const view = new DataView(cm.memory.buffer);
        view.setUint8(retptr >>> 0, 0);
        view.setUint32((retptr >>> 0) + 4, handle >>> 0, true);
      },

      '[method]fields.get': (self, namePtr, nameLen, retptr) => {
        const f = getFields(self);
        if (!f) {
          writeByteListArray([], retptr);
          return;
        }
        const target = cm.readString(namePtr, nameLen).toLowerCase();
        const matches = f.entries
          .filter(([k]) => k.toLowerCase() === target)
          .map(([, v]) => v);
        writeByteListArray(matches, retptr);
      },

      '[method]fields.has': (self, namePtr, nameLen) => {
        const f = getFields(self);
        if (!f) return 0;
        const target = cm.readString(namePtr, nameLen).toLowerCase();
        return f.entries.some(([k]) => k.toLowerCase() === target) ? 1 : 0;
      },

      '[method]fields.set': (
        self,
        namePtr,
        nameLen,
        valsPtr,
        valsLen,
        retptr,
      ) => {
        const f = getFields(self);
        if (!f || f.immutable) {
          writeHeaderError(retptr, 2);
          return;
        }
        const name = cm.readString(namePtr, nameLen);
        if (!isValidHeaderName(name)) {
          writeHeaderError(retptr, 0);
          return;
        }
        const target = name.toLowerCase();
        f.entries = f.entries.filter(([k]) => k.toLowerCase() !== target);
        const count = valsLen >>> 0;
        for (let i = 0; i < count; i++) {
          const view = new DataView(cm.memory.buffer);
          const base = (valsPtr >>> 0) + i * 8;
          const val = cm.readBytes(
            view.getUint32(base, true),
            view.getUint32(base + 4, true),
          );
          f.entries.push([name, val]);
        }
        writeHeaderOk(retptr);
      },

      '[method]fields.delete': (self, namePtr, nameLen, retptr) => {
        const f = getFields(self);
        if (!f || f.immutable) {
          writeHeaderError(retptr, 2);
          return;
        }
        const target = cm.readString(namePtr, nameLen).toLowerCase();
        f.entries = f.entries.filter(([k]) => k.toLowerCase() !== target);
        writeHeaderOk(retptr);
      },

      '[method]fields.get-and-delete': (self, namePtr, nameLen, retptr) => {
        const f = getFields(self);
        if (!f || f.immutable) {
          writeHeaderError(retptr, 2);
          return;
        }
        const target = cm.readString(namePtr, nameLen).toLowerCase();
        const removed = [];
        const kept = [];
        for (const entry of f.entries) {
          if (entry[0].toLowerCase() === target) {
            removed.push(entry[1]);
          } else {
            kept.push(entry);
          }
        }
        f.entries = kept;
        const p = retptr >>> 0;
        new DataView(cm.memory.buffer).setUint8(p, 0);
        writeByteListArray(removed, p + 4);
      },

      '[method]fields.append': (
        self,
        namePtr,
        nameLen,
        valPtr,
        valLen,
        retptr,
      ) => {
        const f = getFields(self);
        if (!f || f.immutable) {
          writeHeaderError(retptr, 2);
          return;
        }
        const name = cm.readString(namePtr, nameLen);
        if (!isValidHeaderName(name)) {
          writeHeaderError(retptr, 0);
          return;
        }
        const val = cm.readBytes(valPtr, valLen);
        f.entries.push([name, val]);
        writeHeaderOk(retptr);
      },

      '[method]fields.copy-all': (self, retptr) => {
        const f = getFields(self);
        const entries = f?.entries ?? [];
        if (entries.length === 0) {
          const view = new DataView(cm.memory.buffer);
          view.setUint32(retptr >>> 0, 0, true);
          view.setUint32((retptr >>> 0) + 4, 0, true);
          return;
        }
        const listPtr = cm.allocBytes(entries.length * 16, 4);
        const encoded = entries.map(([k, v]) => ({
          k: cm.writeString(k),
          v: cm.writeBytes(v),
        }));
        const view = new DataView(cm.memory.buffer);
        for (let i = 0; i < encoded.length; i++) {
          const base = listPtr + i * 16;
          view.setUint32(base, encoded[i].k.ptr, true);
          view.setUint32(base + 4, encoded[i].k.len, true);
          view.setUint32(base + 8, encoded[i].v.ptr, true);
          view.setUint32(base + 12, encoded[i].v.len, true);
        }
        view.setUint32(retptr >>> 0, listPtr, true);
        view.setUint32((retptr >>> 0) + 4, entries.length >>> 0, true);
      },

      '[method]fields.clone': (self) => {
        const f = getFields(self);
        return createFields(f?.entries ?? [], false);
      },

      // ---- request-options ----
      '[constructor]request-options': () =>
        cm.registerResource('http-request-options', {
          connectTimeout: null,
          firstByteTimeout: null,
          betweenBytesTimeout: null,
          immutable: false,
        }),
      '[method]request-options.get-connect-timeout': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request-options.set-connect-timeout': (
        _self,
        _tag,
        _dur,
        retptr,
      ) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request-options.get-first-byte-timeout': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request-options.set-first-byte-timeout': (
        _self,
        _tag,
        _dur,
        retptr,
      ) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request-options.get-between-bytes-timeout': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request-options.set-between-bytes-timeout': (
        _self,
        _tag,
        _dur,
        retptr,
      ) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },
      '[method]request-options.clone': () =>
        cm.registerResource('http-request-options', {
          connectTimeout: null,
          firstByteTimeout: null,
          betweenBytesTimeout: null,
          immutable: false,
        }),

      // ---- request ----
      '[static]request.new': (
        headersHandle,
        contentsTag,
        contentsStream,
        _trailersFuture,
        _optionsTag,
        _optionsHandle,
        retptr,
      ) => {
        const headers = getFields(headersHandle)?.entries ?? [];
        const bodyChunks = [];
        let bodyDoneResolve = () => {};
        const bodyDone = new Promise((resolve) => {
          bodyDoneResolve = resolve;
        });
        if ((contentsTag | 0) === 1 && contentsStream) {
          cm.attachGuestByteStreamConsumer(
            contentsStream >>> 0,
            (chunk) => bodyChunks.push(chunk.slice()),
            () => bodyDoneResolve(),
          );
        } else {
          bodyDoneResolve();
        }
        const reqHandle = cm.registerResource('http-request', {
          method: 'GET',
          pathWithQuery: null,
          scheme: null,
          authority: null,
          headers: headers.map(([k, v]) => [k, v]),
          bodyBytes: null,
          bodyChunks,
          bodyDone,
        });
        const fut = cm.createHostFuture((mem, _r, ptr) => {
          new DataView(mem.buffer).setUint8(ptr >>> 0, 0);
        });
        cm.resolveHostFuture(fut, null);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, reqHandle >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, fut >>> 0, true);
      },

      '[method]request.get-method': (self, retptr) => {
        const req = getRequest(self);
        const method = (req?.method ?? 'GET').toUpperCase();
        const tag = METHOD_TO_TAG.get(method);
        const p = retptr >>> 0;
        if (tag !== undefined) {
          new DataView(cm.memory.buffer).setUint8(p, tag);
        } else {
          const {ptr, len} = cm.writeString(method);
          const view = new DataView(cm.memory.buffer);
          view.setUint8(p, 9);
          view.setUint32(p + 4, ptr, true);
          view.setUint32(p + 8, len, true);
        }
      },

      '[method]request.set-method': (self, tag, otherPtr, otherLen) => {
        const req = getRequest(self);
        if (!req) return 1;
        const t = tag | 0;
        if (t >= 0 && t < TAG_TO_METHOD.length) {
          req.method = TAG_TO_METHOD[t];
          return 0;
        }
        if (t === 9) {
          req.method = cm.readString(otherPtr, otherLen);
          return 0;
        }
        return 1;
      },

      '[method]request.get-path-with-query': (self, retptr) => {
        const req = getRequest(self);
        const p = retptr >>> 0;
        if (!req || req.pathWithQuery == null) {
          new DataView(cm.memory.buffer).setUint8(p, 0);
          return;
        }
        const {ptr, len} = cm.writeString(req.pathWithQuery);
        const view = new DataView(cm.memory.buffer);
        view.setUint8(p, 1);
        view.setUint32(p + 4, ptr, true);
        view.setUint32(p + 8, len, true);
      },

      '[method]request.set-path-with-query': (self, optTag, ptr, len) => {
        const req = getRequest(self);
        if (!req) return 1;
        req.pathWithQuery = (optTag | 0) === 1 ? cm.readString(ptr, len) : null;
        return 0;
      },

      '[method]request.get-scheme': (self, retptr) => {
        const req = getRequest(self);
        const p = retptr >>> 0;
        if (!req || req.scheme == null) {
          new DataView(cm.memory.buffer).setUint8(p, 0);
          return;
        }
        const lower = req.scheme.toLowerCase();
        if (lower === 'http' || lower === 'https') {
          const view = new DataView(cm.memory.buffer);
          view.setUint8(p, 1);
          view.setUint8(p + 4, lower === 'http' ? 0 : 1);
          return;
        }
        const {ptr, len} = cm.writeString(req.scheme);
        const view = new DataView(cm.memory.buffer);
        view.setUint8(p, 1);
        view.setUint8(p + 4, 2);
        view.setUint32(p + 8, ptr, true);
        view.setUint32(p + 12, len, true);
      },

      '[method]request.set-scheme': (self, optTag, schemeTag, ptr, len) => {
        const req = getRequest(self);
        if (!req) return 1;
        if ((optTag | 0) === 0) {
          req.scheme = null;
          return 0;
        }
        const st = schemeTag | 0;
        req.scheme =
          st === 0 ? 'http' : st === 1 ? 'https' : cm.readString(ptr, len);
        return 0;
      },

      '[method]request.get-authority': (self, retptr) => {
        const req = getRequest(self);
        const p = retptr >>> 0;
        if (!req || req.authority == null) {
          new DataView(cm.memory.buffer).setUint8(p, 0);
          return;
        }
        const {ptr, len} = cm.writeString(req.authority);
        const view = new DataView(cm.memory.buffer);
        view.setUint8(p, 1);
        view.setUint32(p + 4, ptr, true);
        view.setUint32(p + 8, len, true);
      },

      '[method]request.set-authority': (self, optTag, ptr, len) => {
        const req = getRequest(self);
        if (!req) return 1;
        req.authority = (optTag | 0) === 1 ? cm.readString(ptr, len) : null;
        return 0;
      },

      '[method]request.get-options': (_self, retptr) => {
        new DataView(cm.memory.buffer).setUint8(retptr >>> 0, 0);
      },

      '[method]request.get-headers': (self) => {
        const req = getRequest(self);
        return createFields(req?.headers ?? [], true);
      },

      '[static]request.consume-body': (self, _resFuture, retptr) => {
        const req = getRequest(self);
        const stream = cm.createHostByteReadableStream();
        if (req?.bodyBytes && req.bodyBytes.byteLength > 0) {
          cm.pushHostByteStream(stream, req.bodyBytes);
        }
        cm.closeHostByteStream(stream);
        const trailersFut = cm.createHostFuture((mem, _r, ptr) => {
          // result<option<trailers>, error-code>: align 8, ok(none) => tag 0 at +0, opt 0 at +8
          const v = new DataView(mem.buffer);
          v.setUint8(ptr >>> 0, 0);
          v.setUint8((ptr >>> 0) + 8, 0);
        });
        cm.resolveHostFuture(trailersFut, null);
        cm.dropResource(self >>> 0);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, stream >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, trailersFut >>> 0, true);
      },

      // ---- response ----
      '[static]response.new': (
        headersHandle,
        contentsTag,
        contentsStream,
        _trailersFuture,
        retptr,
      ) => {
        const headers = getFields(headersHandle)?.entries ?? [];
        const bodyChunks = [];
        let bodyDoneResolve = () => {};
        const bodyDone = new Promise((resolve) => {
          bodyDoneResolve = resolve;
        });
        if ((contentsTag | 0) === 1 && contentsStream) {
          cm.attachGuestByteStreamConsumer(
            contentsStream >>> 0,
            (chunk) => bodyChunks.push(chunk.slice()),
            () => bodyDoneResolve(),
          );
        } else {
          bodyDoneResolve();
        }
        const resHandle = cm.registerResource('http-response', {
          status: 200,
          headers: headers.map(([k, v]) => [k, v]),
          bodyBytes: null,
          bodyChunks,
          bodyDone,
        });
        const fut = cm.createHostFuture((mem, _r, ptr) => {
          new DataView(mem.buffer).setUint8(ptr >>> 0, 0);
        });
        cm.resolveHostFuture(fut, null);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, resHandle >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, fut >>> 0, true);
      },

      '[method]response.get-status-code': (self) => {
        const res = getResponse(self);
        return (res?.status ?? 200) & 0xffff;
      },

      '[method]response.set-status-code': (self, code) => {
        const res = getResponse(self);
        const status = code & 0xffff;
        if (!res || status < 100 || status > 599) return 1;
        res.status = status;
        return 0;
      },

      '[method]response.get-headers': (self) => {
        const res = getResponse(self);
        return createFields(res?.headers ?? [], true);
      },

      '[static]response.consume-body': (self, _resFuture, retptr) => {
        const res = getResponse(self);
        const stream = cm.createHostByteReadableStream();
        if (res?.bodyBytes && res.bodyBytes.byteLength > 0) {
          cm.pushHostByteStream(stream, res.bodyBytes);
        }
        cm.closeHostByteStream(stream);
        const trailersFut = cm.createHostFuture((mem, _r, ptr) => {
          // result<option<trailers>, error-code>: align 8, ok(none) => tag 0 at +0, opt 0 at +8
          const v = new DataView(mem.buffer);
          v.setUint8(ptr >>> 0, 0);
          v.setUint8((ptr >>> 0) + 8, 0);
        });
        cm.resolveHostFuture(trailersFut, null);
        cm.dropResource(self >>> 0);
        const view = new DataView(cm.memory.buffer);
        view.setUint32(retptr >>> 0, stream >>> 0, true);
        view.setUint32((retptr >>> 0) + 4, trailersFut >>> 0, true);
      },
    };
  }

  // --------------------------------------------------------------------------
  // `zena:host/http-server@1.0.0`
  // --------------------------------------------------------------------------

  serverImports() {
    const cm = this.#cm;

    const getServer = (handle) => cm.getResource(handle, 'http-server');

    const getWriter = (handle) =>
      cm.getResource(handle, 'http-response-writer');

    return {
      '[static]server.create': (portArg, retptr) => {
        const requestedPort = portArg & 0xffff;
        if (!this.#registry && !this.#bindBridge) {
          const {ptr, len} = cm.writeString(
            'http-server is not enabled in this runner',
          );
          const view = new DataView(cm.memory.buffer);
          view.setUint8(retptr >>> 0, 1);
          view.setUint32((retptr >>> 0) + 4, ptr, true);
          view.setUint32((retptr >>> 0) + 8, len, true);
          return;
        }

        const state = {
          port: requestedPort,
          closed: false,
          /** @type {number | null} */
          streamHandle: null,
          /** @type {Array<{req: SerializedHttpRequest, resolve: (res: SerializedHttpResponse) => void}>} */
          queued: [],
          /** @type {any} */
          registryHandler: null,
        };

        const handler = {
          handleRequest: (req) => this.#enqueueIncomingRequest(state, req),
          close: () => this.#closeServerState(state),
        };
        state.registryHandler = handler;

        try {
          if (this.#bindBridge) {
            state.port = this.#bindBridge(requestedPort, handler);
          } else {
            state.port = this.#registry.bind(requestedPort, handler);
          }
        } catch (err) {
          const msg = err instanceof Error ? err.message : String(err);
          const {ptr, len} = cm.writeString(msg);
          const view = new DataView(cm.memory.buffer);
          view.setUint8(retptr >>> 0, 1);
          view.setUint32((retptr >>> 0) + 4, ptr, true);
          view.setUint32((retptr >>> 0) + 8, len, true);
          return;
        }

        this.#ownedServers.add(state);
        const serverHandle = cm.registerResource('http-server', state);
        const view = new DataView(cm.memory.buffer);
        view.setUint8(retptr >>> 0, 0);
        view.setUint32((retptr >>> 0) + 4, serverHandle >>> 0, true);
      },

      '[method]server.port': (self) => {
        const srv = getServer(self);
        return (srv?.port ?? 0) & 0xffff;
      },

      '[method]server.listen': (self) => {
        const srv = getServer(self);
        // Element is tuple<request, response-writer> = 8 bytes (two u32 handles).
        const streamHandle = cm.createHostTypedReadableStream(
          8,
          (mem, _realloc, ptr, item) => {
            const dv = new DataView(mem.buffer);
            dv.setUint32(ptr >>> 0, item.reqHandle >>> 0, true);
            dv.setUint32((ptr >>> 0) + 4, item.writerHandle >>> 0, true);
          },
          () => {
            if (srv) {
              srv.streamHandle = null;
            }
          },
        );
        if (!srv || srv.closed) {
          cm.closeHostTypedStream(streamHandle);
          return streamHandle;
        }
        srv.streamHandle = streamHandle;
        while (srv.queued.length > 0) {
          const next = srv.queued.shift();
          this.#pushRequestPairToStream(srv, next.req, next.resolve);
        }
        return streamHandle;
      },

      '[method]server.close': (self) => {
        const srv = getServer(self);
        if (srv) {
          this.#closeServerState(srv);
        }
      },

      '[static]response-writer.complete-text': (
        writerHandle,
        statusArg,
        ctPtr,
        ctLen,
        headersPtr,
        headersLen,
        bodyPtr,
        bodyLen,
      ) => {
        const writer = getWriter(writerHandle);
        if (!writer || writer.settled) {
          cm.dropResource(writerHandle >>> 0);
          return;
        }
        writer.settled = true;

        const status = statusArg & 0xffff;
        if (status < 100 || status > 599) {
          cm.dropResource(writerHandle >>> 0);
          writer.resolve({
            status: 500,
            headers: [['content-type', 'text/plain; charset=utf-8']],
            body: textEncoder.encode('Internal Server Error\n'),
          });
          return;
        }

        const ct = cm.readString(ctPtr, ctLen);
        const count = headersLen >>> 0;
        /** @type {Array<[string, string]>} */
        const headers = [];
        let hasCt = false;
        let hasCl = false;
        for (let i = 0; i < count; i++) {
          const view = new DataView(cm.memory.buffer);
          const base = (headersPtr >>> 0) + i * 16;
          const name = cm.readString(
            view.getUint32(base, true),
            view.getUint32(base + 4, true),
          );
          const val = cm.readString(
            view.getUint32(base + 8, true),
            view.getUint32(base + 12, true),
          );
          const lower = name.toLowerCase();
          if (lower === 'content-type') hasCt = true;
          if (lower === 'content-length') hasCl = true;
          headers.push([name, val]);
        }
        if (ct.length > 0 && !hasCt) {
          headers.unshift(['content-type', ct]);
        }
        const body = cm.readBytes(bodyPtr, bodyLen);
        if (!hasCl && status >= 200 && status !== 204 && status !== 304) {
          headers.push(['content-length', String(body.byteLength)]);
        }

        cm.dropResource(writerHandle >>> 0);
        writer.resolve({status, headers, body});
      },

      '[static]response-writer.respond': (writerHandle, responseHandle) => {
        const writer = getWriter(writerHandle);
        const res = cm.getResource(responseHandle, 'http-response');
        cm.dropResource(writerHandle >>> 0);
        cm.dropResource(responseHandle >>> 0);

        if (!writer || writer.settled) return;
        writer.settled = true;

        if (!res) {
          writer.resolve({
            status: 500,
            headers: [['content-type', 'text/plain; charset=utf-8']],
            body: textEncoder.encode('Internal Server Error\n'),
          });
          return;
        }

        const headers = (res.headers ?? []).map(([k, v]) => [
          k,
          textDecoder.decode(toBytes(v)),
        ]);
        const status =
          res.status >= 100 && res.status <= 599 ? res.status : 200;

        Promise.resolve(res.bodyDone)
          .then(() => {
            const chunks = res.bodyChunks ?? [];
            let total = 0;
            for (const c of chunks) total += c.byteLength;
            const body = new Uint8Array(total);
            let offset = 0;
            for (const c of chunks) {
              body.set(c, offset);
              offset += c.byteLength;
            }
            writer.resolve({status, headers, body});
          })
          .catch(() => {
            writer.resolve({
              status: 500,
              headers: [['content-type', 'text/plain; charset=utf-8']],
              body: textEncoder.encode('Internal Server Error\n'),
            });
          });
      },
    };
  }

  // --------------------------------------------------------------------------
  // `wasi:http/client@0.3.0`
  // --------------------------------------------------------------------------

  clientImports() {
    const cm = this.#cm;
    const writeDenied = (resultsPtr) => {
      const view = new DataView(cm.memory.buffer);
      const p = resultsPtr >>> 0;
      // result<response, error-code> (align 8):
      // +0: result tag=1 (err)
      // +8: error-code tag=15 (HTTP-request-denied, no payload)
      view.setUint8(p, 1);
      view.setUint8(p + 8, 15);
    };

    const writeErr = (resultsPtr, message) => {
      const {ptr, len} = cm.writeString(message);
      const view = new DataView(cm.memory.buffer);
      const p = resultsPtr >>> 0;
      // result<response, error-code> (align 8):
      // +0: result tag=1 (err)
      // +8: error-code tag=36 (internal-error)
      // +16: option<string> tag=1 (some), +20: ptr, +24: len
      view.setUint8(p, 1);
      view.setUint8(p + 8, 36);
      view.setUint8(p + 16, 1);
      view.setUint32(p + 20, ptr, true);
      view.setUint32(p + 24, len, true);
    };

    return {
      send: (reqHandle, resultsPtr) => {
        const req = cm.getResource(reqHandle, 'http-request');
        cm.dropResource(reqHandle >>> 0);

        const promise = (async () => {
          if (!req) {
            throw new Error('Invalid HTTP request handle');
          }
          await req.bodyDone;
          const chunks = req.bodyChunks ?? [];
          let total = 0;
          for (const c of chunks) total += c.byteLength;
          let body = null;
          if (total > 0) {
            body = new Uint8Array(total);
            let off = 0;
            for (const c of chunks) {
              body.set(c, off);
              off += c.byteLength;
            }
          }
          const scheme = req.scheme ?? 'http';
          const authority = req.authority ?? '';
          const pathWithQuery = req.pathWithQuery ?? '/';
          const headers = (req.headers ?? []).map(([k, v]) => [
            k,
            textDecoder.decode(toBytes(v)),
          ]);
          const serialized = {
            method: req.method || 'GET',
            scheme,
            authority,
            pathWithQuery,
            headers,
            body,
          };

          if (
            this.#allowedHosts !== null &&
            !isHttpHostAllowed(authority, scheme, this.#allowedHosts)
          ) {
            throw new HttpRequestDeniedError(authority);
          }

          const loopbackPort = parseLoopbackPort(authority, scheme);
          if (loopbackPort !== null && this.#registry?.has(loopbackPort)) {
            return await this.#registry.dispatch(loopbackPort, serialized);
          }
          if (this.#clientBridge) {
            return await this.#clientBridge(serialized);
          }
          if (
            this.#allowExternalFetch &&
            typeof globalThis.fetch === 'function'
          ) {
            const url = `${scheme}://${authority}${pathWithQuery.startsWith('/') ? pathWithQuery : '/' + pathWithQuery}`;
            const fetchHeaders = new Headers();
            for (const [k, v] of headers) {
              fetchHeaders.append(k, v);
            }
            const res = await globalThis.fetch(url, {
              method: serialized.method,
              headers: fetchHeaders,
              body:
                serialized.method === 'GET' || serialized.method === 'HEAD'
                  ? undefined
                  : body,
            });
            const outHeaders = [];
            res.headers.forEach((v, k) => outHeaders.push([k, v]));
            return {
              status: res.status,
              headers: outHeaders,
              body: new Uint8Array(await res.arrayBuffer()),
            };
          }
          throw new Error(
            loopbackPort !== null
              ? `Connection refused: no server listening on port ${loopbackPort}`
              : 'wasi:http/client is not enabled for external URLs in this runner',
          );
        })();

        return cm.startSubtask(promise, (ok, val) => {
          if (!ok) {
            if (val && typeof val === 'object' && val.httpDenied) {
              writeDenied(resultsPtr);
              return;
            }
            const msg = val instanceof Error ? val.message : String(val);
            writeErr(resultsPtr, msg);
            return;
          }
          const res = val;
          const resHandle = cm.registerResource('http-response', {
            status: res.status,
            headers: (res.headers ?? []).map(([k, v]) => [k, toBytes(v)]),
            bodyBytes: toBytes(res.body),
            bodyChunks: [],
            bodyDone: Promise.resolve(),
          });
          const view = new DataView(cm.memory.buffer);
          // result<response, error-code> (align 8): tag=0 at +0, handle at +8
          view.setUint8(resultsPtr >>> 0, 0);
          view.setUint32((resultsPtr >>> 0) + 8, resHandle >>> 0, true);
        });
      },
    };
  }

  // --------------------------------------------------------------------------
  // Internal server queue helpers
  // --------------------------------------------------------------------------

  #enqueueIncomingRequest(srv, req) {
    if (srv.closed) {
      return Promise.resolve({
        status: 502,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: textEncoder.encode(`Server on port ${srv.port} is closed\n`),
      });
    }
    return new Promise((resolve) => {
      if (srv.streamHandle !== null) {
        this.#pushRequestPairToStream(srv, req, resolve);
      } else {
        srv.queued.push({req, resolve});
      }
    });
  }

  #pushRequestPairToStream(srv, req, resolve) {
    const cm = this.#cm;
    const reqHandle = cm.registerResource('http-request', {
      method: (req.method || 'GET').toUpperCase(),
      pathWithQuery: req.pathWithQuery || '/',
      scheme: req.scheme || 'http',
      authority: req.authority || `localhost:${srv.port}`,
      headers: (req.headers ?? []).map(([k, v]) => [String(k), toBytes(v)]),
      bodyBytes: req.body ? toBytes(req.body) : null,
      bodyChunks: [],
      bodyDone: Promise.resolve(),
    });
    const writerHandle = cm.registerResource('http-response-writer', {
      settled: false,
      resolve,
    });
    cm.pushHostTypedStream(srv.streamHandle, {reqHandle, writerHandle});
  }

  #closeServerState(srv) {
    if (srv.closed) return;
    srv.closed = true;
    this.#ownedServers.delete(srv);
    if (this.#unbindBridge) {
      this.#unbindBridge(srv.port);
    } else if (this.#registry) {
      this.#registry.unbind(srv.port, srv.registryHandler);
    }
    if (srv.streamHandle !== null) {
      const h = srv.streamHandle;
      srv.streamHandle = null;
      this.#cm.closeHostTypedStream(h);
    }
    while (srv.queued.length > 0) {
      const pending = srv.queued.shift();
      pending.resolve({
        status: 502,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: textEncoder.encode(`Server on port ${srv.port} closed\n`),
      });
    }
  }
}

/**
 * Bridges HTTP server port bindings and loopback client requests between a
 * `cli-worker.js` worker (`Worker` / `worker_threads` `Worker` / `MessagePort`)
 * and a main-thread `HttpServerRegistry`.
 *
 * Returns a `{handleMessage(msg), dispose()}` controller so callers that already
 * attach a `message` listener to the worker can forward messages cleanly.
 *
 * @param {{postMessage: (msg: any) => void}} worker
 * @param {HttpServerRegistry} registry
 */
export function createWorkerHttpBridge(worker, registry) {
  let nextReqId = 1;
  /** @type {Map<number, {resolve: (res: SerializedHttpResponse) => void}>} */
  const pendingReqs = new Map();
  /** @type {Map<number, {handleRequest: (req: SerializedHttpRequest) => Promise<SerializedHttpResponse>, close: () => void}>} */
  const boundHandlers = new Map();

  const handleMessage = (msg) => {
    if (!msg || typeof msg !== 'object') return false;

    if (msg.type === 'http-bind') {
      const port = msg.port | 0;
      const handler = {
        handleRequest: (request) =>
          new Promise((resolve) => {
            const reqId = nextReqId++;
            pendingReqs.set(reqId, {resolve});
            worker.postMessage({type: 'http-req', reqId, port, request});
          }),
        close: () => {
          boundHandlers.delete(port);
        },
      };
      boundHandlers.set(port, handler);
      try {
        registry.bind(port, handler);
      } catch {
        // Port may already be bound in registry if worker re-announced it.
      }
      return true;
    }

    if (msg.type === 'http-unbind') {
      const port = msg.port | 0;
      const handler = boundHandlers.get(port);
      boundHandlers.delete(port);
      registry.unbind(port, handler);
      return true;
    }

    if (msg.type === 'http-res') {
      const pending = pendingReqs.get(msg.reqId);
      if (pending) {
        pendingReqs.delete(msg.reqId);
        pending.resolve(msg.response);
      }
      return true;
    }

    if (msg.type === 'http-client-req') {
      const req = msg.request;
      const port = parseLoopbackPort(req?.authority, req?.scheme);
      if (port !== null && registry.has(port)) {
        registry
          .dispatch(port, req)
          .then((response) => {
            worker.postMessage({
              type: 'http-client-res',
              reqId: msg.reqId,
              ok: true,
              response,
            });
          })
          .catch((err) => {
            worker.postMessage({
              type: 'http-client-res',
              reqId: msg.reqId,
              ok: false,
              message: err instanceof Error ? err.message : String(err),
            });
          });
      } else {
        worker.postMessage({
          type: 'http-client-res',
          reqId: msg.reqId,
          ok: false,
          message:
            port !== null
              ? `Connection refused: no server listening on port ${port}`
              : 'wasi:http/client external requests are disabled',
        });
      }
      return true;
    }

    return false;
  };

  const dispose = () => {
    for (const [port, handler] of boundHandlers) {
      registry.unbind(port, handler);
    }
    boundHandlers.clear();
    for (const [, pending] of pendingReqs) {
      pending.resolve({
        status: 502,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: textEncoder.encode('Server worker stopped\n'),
      });
    }
    pendingReqs.clear();
  };

  return {handleMessage, dispose};
}
