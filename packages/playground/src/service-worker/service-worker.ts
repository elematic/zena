/**
 * Preview Service Worker for `<zena-preview>`.
 *
 * Intercepts requests under `{scope}{sessionId}/{filePath}`, serves project
 * files from the main window via Supertalk `FileAPI`, serves virtual
 * `node_modules/` packages via `CdnModuleRegistry`, and rewrites bare module
 * specifiers in both project and CDN `.js` files with `BareModuleTransformer`.
 */

import {expose} from 'supertalk';
import type {
  FileAPI,
  ServiceWorkerAPI,
  ServiceWorkerMessage,
} from '../preview-shared/service-worker-api.js';
import {INIT, MISSING_FILE_API} from '../preview-shared/service-worker-api.js';
import {serviceWorkerHash} from '../preview-shared/versions.js';
import {BareModuleTransformer} from './bare-module-transformer.js';
import {CdnModuleRegistry} from './cdn-module-registry.js';
import {
  injectPreviewBridge,
  parseScopedRequestUrl,
  rewriteRootRelativeHtml,
  rewriteRootRelativeLocation,
} from './port-routing.js';
import {parseNpmStyleSpecifier} from './util.js';

interface ServiceWorkerClient {
  readonly url: string;
  postMessage(message: unknown): void;
}

interface ServiceWorkerClients {
  matchAll(options?: {
    includeUncontrolled?: boolean;
  }): Promise<ReadonlyArray<ServiceWorkerClient>>;
  claim(): Promise<void>;
}

interface ExtendableEvent extends Event {
  waitUntil(f: Promise<unknown>): void;
}

interface FetchEvent extends ExtendableEvent {
  readonly request: Request;
  respondWith(r: Response | Promise<Response>): void;
}

interface ExtendableMessageEvent extends ExtendableEvent {
  readonly data: ServiceWorkerMessage;
}

declare const self: {
  readonly registration: {readonly scope: string};
  readonly clients: ServiceWorkerClients;
  skipWaiting(): Promise<void>;
  addEventListener(type: 'fetch', listener: (e: FetchEvent) => void): void;
  addEventListener(
    type: 'activate' | 'install',
    listener: (e: ExtendableEvent) => void,
  ): void;
  addEventListener(
    type: 'message',
    listener: (e: ExtendableMessageEvent) => void,
  ): void;
};

type SessionID = string;

const fileAPIs = new Map<SessionID, PromiseWithResolvers<FileAPI>>();

let registry: CdnModuleRegistry | undefined;
let bareModuleTransformer: BareModuleTransformer | undefined;

const getTransformer = (): {
  registry: CdnModuleRegistry;
  transformer: BareModuleTransformer;
} => {
  if (!registry || !bareModuleTransformer) {
    const scope = self.registration.scope;
    registry = new CdnModuleRegistry('https://cdn.jsdelivr.net/npm/', {
      localPackages: {
        '@zena-lang/runtime': {
          packageJson: {
            name: '@zena-lang/runtime',
            version: '0.0.1',
            type: 'module',
            exports: {
              '.': './index.js',
            },
          },
          files: {
            'index.js': new URL('vendor/zena-runtime.js', scope).href,
          },
        },
        '@zena-lang/wasm-web-ui': {
          packageJson: {
            name: '@zena-lang/wasm-web-ui',
            version: '0.0.1',
            type: 'module',
            exports: {
              '.': './index.js',
            },
            dependencies: {
              'lit-html': '^3.3.0',
            },
          },
          files: {
            'index.js': new URL('vendor/wasm-web-ui.js', scope).href,
          },
        },
        'lit-html': {
          packageJson: {
            name: 'lit-html',
            version: '3.3.0',
            type: 'module',
            exports: {
              '.': './index.js',
              './lit-html.js': './index.js',
            },
          },
          files: {
            'index.js': new URL('vendor/lit-html.js', scope).href,
          },
        },
      },
    });
    bareModuleTransformer = new BareModuleTransformer(registry);
  }
  return {registry, transformer: bareModuleTransformer};
};

const workerAPI: ServiceWorkerAPI = {
  async setFileAPI(fileAPI: FileAPI, sessionID: SessionID) {
    let deferred = fileAPIs.get(sessionID);
    if (deferred === undefined) {
      deferred = Promise.withResolvers();
      fileAPIs.set(sessionID, deferred);
    }
    deferred.resolve(fileAPI);
  },
  async getHash() {
    return serviceWorkerHash;
  },
};

const findSessionProxyClient = async (
  sessionId: string,
): Promise<ServiceWorkerClient | undefined> => {
  for (const client of await self.clients.matchAll({
    includeUncontrolled: true,
  })) {
    const hash = new URL(client.url).hash;
    const hashParams = new URLSearchParams(hash.slice(1));
    if (hashParams.get('session-id') === sessionId) {
      return client;
    }
  }
  return undefined;
};

const getFileApi = async (sessionId: string): Promise<FileAPI | undefined> => {
  let deferred = fileAPIs.get(sessionId);
  if (deferred !== undefined) {
    return deferred.promise;
  }
  const client = await findSessionProxyClient(sessionId);
  if (client === undefined) {
    return undefined;
  }
  deferred = Promise.withResolvers();
  fileAPIs.set(sessionId, deferred);
  const missingMessage: ServiceWorkerMessage = {type: MISSING_FILE_API};
  client.postMessage(missingMessage);
  return deferred.promise;
};

const makeHeaders = (contentType?: string): Headers => {
  const headers = new Headers();
  headers.set('Origin-Agent-Cluster', '?1');
  // Match cross-origin-isolated host pages (`COEP: credentialless`) so preview
  // iframes synthesized by the Service Worker are not blocked by COEP.
  headers.set('Cross-Origin-Embedder-Policy', 'credentialless');
  headers.set('Cross-Origin-Resource-Policy', 'cross-origin');
  if (contentType) {
    headers.set('Content-Type', contentType);
  }
  return headers;
};

const serveNodeModule = async (path: string): Promise<Response> => {
  const npmPath = path.slice('node_modules/'.length);
  const location = parseNpmStyleSpecifier(npmPath);
  if (location === undefined) {
    return new Response('Not Found', {
      status: 404,
      headers: makeHeaders('text/plain; charset=utf-8'),
    });
  }
  try {
    const {registry, transformer} = getTransformer();
    const [cdnFile, pkgJson] = await Promise.all([
      registry.fetch(location),
      registry.fetchPackageJson(location),
    ]);
    const transformed = await transformer.transformModule(
      {
        name: path,
        content: cdnFile.content,
        contentType: cdnFile.contentType,
      },
      pkgJson,
    );
    return new Response(transformed.content, {
      headers: makeHeaders(
        transformed.contentType ?? 'application/javascript; charset=utf-8',
      ),
    });
  } catch (e) {
    return new Response(
      `Failed to load module ${npmPath}: ${
        e instanceof Error ? e.message : String(e)
      }`,
      {status: 500, headers: makeHeaders('text/plain; charset=utf-8')},
    );
  }
};

const handleVirtualPortRequest = async (
  e: FetchEvent,
  sessionId: SessionID,
  port: number,
  pathWithQuery: string,
): Promise<Response> => {
  const fileAPI = await getFileApi(sessionId);
  if (fileAPI === undefined || !fileAPI.handleHttpRequest) {
    return new Response(`No HTTP server handler registered for port ${port}`, {
      status: 503,
      headers: makeHeaders('text/plain; charset=utf-8'),
    });
  }

  const req = e.request;
  const reqHeaders: Array<[string, string]> = [];
  req.headers.forEach((value, key) => {
    reqHeaders.push([key, value]);
  });
  let body: Uint8Array | null = null;
  if (req.method !== 'GET' && req.method !== 'HEAD') {
    const buf = await req.arrayBuffer();
    if (buf.byteLength > 0) {
      body = new Uint8Array(buf);
    }
  }

  const res = await fileAPI.handleHttpRequest(port, {
    method: req.method,
    pathWithQuery,
    scheme: 'http',
    authority: `localhost:${port}`,
    headers: reqHeaders,
    body,
  });

  const scopePathname = new URL(self.registration.scope).pathname;
  const portPrefix = `${scopePathname}${sessionId}--${port}`;
  const outHeaders = new Headers();
  outHeaders.set('Origin-Agent-Cluster', '?1');
  let contentType = '';
  for (const [key, value] of res.headers) {
    const lower = key.toLowerCase();
    if (lower === 'content-length') continue;
    if (lower === 'content-type') {
      contentType = value;
    }
    if (lower === 'location') {
      outHeaders.set(key, rewriteRootRelativeLocation(value, portPrefix));
    } else {
      outHeaders.append(key, value);
    }
  }
  if (!outHeaders.has('cross-origin-embedder-policy')) {
    outHeaders.set('Cross-Origin-Embedder-Policy', 'credentialless');
  }
  if (!outHeaders.has('cross-origin-resource-policy')) {
    outHeaders.set('Cross-Origin-Resource-Policy', 'cross-origin');
  }

  const status = res.status >= 100 && res.status <= 599 ? res.status : 200;
  if (status === 204 || status === 304) {
    return new Response(null, {status, headers: outHeaders});
  }

  const rawBody =
    res.body instanceof Uint8Array ? res.body : new Uint8Array(res.body ?? 0);
  if (contentType.toLowerCase().includes('text/html')) {
    let html = new TextDecoder().decode(rawBody);
    html = rewriteRootRelativeHtml(html, portPrefix);
    html = injectPreviewBridge(html, sessionId, port, portPrefix);
    return new Response(html, {status, headers: outHeaders});
  }

  const bodyCopy = new Uint8Array(rawBody.byteLength);
  bodyCopy.set(rawBody);
  return new Response(bodyCopy, {status, headers: outHeaders});
};

const getFile = async (
  _e: FetchEvent,
  path: string,
  sessionId: SessionID,
): Promise<Response> => {
  if (path.startsWith('node_modules/')) {
    return serveNodeModule(path);
  }

  const fileAPI = await getFileApi(sessionId);
  if (fileAPI === undefined) {
    return new Response('No file API', {
      status: /* Service Unavailable */ 503,
      headers: makeHeaders('text/plain; charset=utf-8'),
    });
  }

  const fileOrError = await fileAPI.getFile(path);
  if ('status' in fileOrError) {
    const {body, status} = fileOrError;
    return new Response(body, {
      status,
      headers: makeHeaders('text/plain; charset=utf-8'),
    });
  }

  let {content, contentType} = fileOrError;
  if (
    typeof content === 'string' &&
    (path.endsWith('.js') || path.endsWith('.mjs'))
  ) {
    const {transformer} = getTransformer();
    const transformed = await transformer.transformModule(
      {
        name: path,
        content,
        contentType,
      },
      {},
    );
    content = transformed.content;
    contentType =
      transformed.contentType ?? 'application/javascript; charset=utf-8';
  } else if (
    typeof content === 'string' &&
    (path.endsWith('.html') || contentType?.startsWith('text/html'))
  ) {
    const scopePathname = new URL(self.registration.scope).pathname;
    content = injectPreviewBridge(
      content,
      sessionId,
      undefined,
      `${scopePathname}${sessionId}`,
    );
  }

  return new Response(content, {headers: makeHeaders(contentType)});
};

const onFetch = (e: FetchEvent) => {
  const url = e.request.url;
  try {
    if (url.startsWith(self.registration.scope)) {
      const {filePath, pathWithQuery, port, sessionId} = parseScopedRequestUrl(
        url,
        self.registration.scope,
      );
      if (sessionId !== undefined && port !== undefined) {
        e.respondWith(
          handleVirtualPortRequest(e, sessionId, port, pathWithQuery ?? '/'),
        );
      } else if (sessionId !== undefined && filePath !== undefined) {
        e.respondWith(getFile(e, filePath, sessionId));
      }
    }
  } catch (err) {
    console.error(err);
  }
};

const onInstall = () => {
  void self.skipWaiting();
};

const onActivate = (event: ExtendableEvent) => {
  event.waitUntil(self.clients.claim());
};

const onMessage = (e: ExtendableMessageEvent) => {
  if (e.data?.type === INIT) {
    expose(workerAPI, e.data.port, {nestedProxies: true});
    e.data.port.start();
  }
};

self.addEventListener('fetch', onFetch);
self.addEventListener('activate', onActivate);
self.addEventListener('install', onInstall);
self.addEventListener('message', onMessage);
