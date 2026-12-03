/**
 * Pure URL routing, root-relative rewriting, and preview bridge script helpers
 * shared between the preview Service Worker and unit tests.
 */

/**
 * Parses a user-typed virtual URL bar input (such as `/users?page=2`,
 * `about`, or `http://localhost:8080/api/health`) into a target port and
 * normalized leading-`/` path+query.
 */
export function parsePreviewAddress(
  rawInput: string,
  currentPort: number | undefined,
  availablePorts: readonly number[],
): {port: number | undefined; path: string} {
  const trimmed = rawInput.trim();
  if (!trimmed) {
    return {port: currentPort ?? availablePorts[0], path: '/'};
  }
  const hostMatch =
    /^(?:https?:\/\/)?(?:localhost|127\.0\.0\.1):(\d+)(\/.*)?$/i.exec(trimmed);
  if (hostMatch) {
    const port = Number(hostMatch[1]);
    const path = hostMatch[2] || '/';
    return {port, path};
  }
  const portOnlyMatch = /^:(\d+)(\/.*)?$/.exec(trimmed);
  if (portOnlyMatch) {
    return {
      port: Number(portOnlyMatch[1]),
      path: portOnlyMatch[2] || '/',
    };
  }
  const path = trimmed.startsWith('/') ? trimmed : `/${trimmed}`;
  return {port: currentPort ?? availablePorts[0], path};
}

export interface ParsedScopedUrl {
  sessionId: string | undefined;
  port: number | undefined;
  filePath: string | undefined;
  pathWithQuery: string | undefined;
}

/**
 * Parses a URL inside the Service Worker's `scope`.
 *
 * - Static project files: `{scope}{sessionId}/{filePath}`
 * - Virtual HTTP server ports: `{scope}{sessionId}--{port}/{path}?{query}`
 */
export const parseScopedRequestUrl = (
  url: string,
  scope: string,
): ParsedScopedUrl => {
  if (!url.startsWith(scope)) {
    return {
      sessionId: undefined,
      port: undefined,
      filePath: undefined,
      pathWithQuery: undefined,
    };
  }
  const withoutHash = url.substring(scope.length).split('#')[0];
  const qIndex = withoutHash.indexOf('?');
  const pathOnly = qIndex === -1 ? withoutHash : withoutHash.slice(0, qIndex);
  const query = qIndex === -1 ? '' : withoutHash.slice(qIndex);

  const slashIndex = pathOnly.indexOf('/');
  const sessionPart =
    slashIndex === -1 ? pathOnly : pathOnly.slice(0, slashIndex);
  const filePath = slashIndex === -1 ? '' : pathOnly.slice(slashIndex + 1);

  if (!sessionPart) {
    return {
      sessionId: undefined,
      port: undefined,
      filePath: undefined,
      pathWithQuery: undefined,
    };
  }

  const portMatch = /^(.+)--(\d+)$/.exec(sessionPart);
  if (portMatch) {
    const portNum = Number(portMatch[2]);
    if (Number.isInteger(portNum) && portNum > 0 && portNum <= 65535) {
      return {
        sessionId: portMatch[1],
        port: portNum,
        filePath,
        pathWithQuery: `/${filePath}${query}`,
      };
    }
  }

  if (slashIndex === -1) {
    return {
      sessionId: undefined,
      port: undefined,
      filePath: undefined,
      pathWithQuery: undefined,
    };
  }

  return {
    sessionId: sessionPart,
    port: undefined,
    filePath,
    pathWithQuery: `/${filePath}${query}`,
  };
};

/**
 * Rewrites a root-relative `Location` header (`/login`) so redirects stay
 * within the virtual port prefix (`/sandbox/{sessionId}--{port}/login`).
 */
export const rewriteRootRelativeLocation = (
  location: string,
  prefix: string,
): string => {
  if (
    location.startsWith('/') &&
    !location.startsWith('//') &&
    !location.startsWith(`${prefix}/`) &&
    location !== prefix
  ) {
    return `${prefix}${location}`;
  }
  return location;
};

/**
 * Rewrites root-relative `href="/..."`, `src="/..."`, and `action="/..."`
 * attributes in HTML served from a virtual port so links, scripts, stylesheets,
 * and forms stay inside the Service Worker's virtual port prefix.
 */
export const rewriteRootRelativeHtml = (
  html: string,
  prefix: string,
): string => {
  return html.replace(
    /\b(href|src|action)\s*=\s*(["'])(\/(?!\/)[^"']*)\2/gi,
    (full, attr: string, quote: string, path: string) => {
      if (path === prefix || path.startsWith(`${prefix}/`)) {
        return full;
      }
      return `${attr}=${quote}${prefix}${path}${quote}`;
    },
  );
};

/**
 * Injects the console forwarding, navigation tracking, and (for virtual ports)
 * root-relative `fetch`/`XMLHttpRequest`/`history` rewriting bridge into an
 * HTML response.
 */
export const injectPreviewBridge = (
  html: string,
  sessionId: string,
  port?: number,
  prefix?: string,
): string => {
  const script = `<script>(() => {
  const sessionId = ${JSON.stringify(sessionId)};
  const port = ${port !== undefined ? JSON.stringify(port) : 'undefined'};
  const prefix = ${prefix ? JSON.stringify(prefix) : '""'};
  const rewriteUrl = (u) => {
    if (!prefix || typeof u !== 'string') return u;
    if (u.startsWith('/') && !u.startsWith('//') && u !== prefix && !u.startsWith(prefix + '/')) {
      return prefix + u;
    }
    return u;
  };
  const virtualPath = () => {
    let p = location.pathname + location.search + location.hash;
    if (prefix && p.startsWith(prefix)) {
      p = p.slice(prefix.length) || '/';
    }
    return p;
  };
  const postNav = () => {
    try {
      window.parent.postMessage({
        type: 'zena-preview-navigate',
        sessionId,
        port,
        path: virtualPath(),
      }, '*');
    } catch {}
  };
  if (prefix) {
    const origFetch = window.fetch.bind(window);
    window.fetch = (input, init) => {
      if (typeof input === 'string') {
        return origFetch(rewriteUrl(input), init);
      }
      if (input instanceof URL) {
        return origFetch(input, init);
      }
      return origFetch(input, init);
    };
    const origOpen = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function(method, url, ...rest) {
      return origOpen.call(this, method, typeof url === 'string' ? rewriteUrl(url) : url, ...rest);
    };
    const origPush = history.pushState.bind(history);
    history.pushState = (state, unused, url) => {
      origPush(state, unused, typeof url === 'string' ? rewriteUrl(url) : url);
      postNav();
    };
    const origReplace = history.replaceState.bind(history);
    history.replaceState = (state, unused, url) => {
      origReplace(state, unused, typeof url === 'string' ? rewriteUrl(url) : url);
      postNav();
    };
  }
  window.addEventListener('popstate', postNav);
  window.addEventListener('hashchange', postNav);
  window.addEventListener('DOMContentLoaded', postNav);
  postNav();
  const formatArg = (a) => {
    if (typeof a === 'string') return a;
    if (a instanceof Error) return a.stack || a.message || String(a);
    try { return JSON.stringify(a); } catch { return String(a); }
  };
  const send = (level, args) => {
    try {
      window.parent.postMessage({
        type: 'zena-preview-console',
        sessionId,
        level,
        message: args.map(formatArg).join(' '),
      }, '*');
    } catch {}
  };
  for (const level of ['log', 'info', 'warn', 'error']) {
    const orig = console[level].bind(console);
    console[level] = (...args) => {
      orig(...args);
      send(level, args);
    };
  }
  window.addEventListener('error', (e) => {
    send('error', [e.error || e.message || 'Uncaught error']);
  });
  window.addEventListener('unhandledrejection', (e) => {
    send('error', ['Unhandled promise rejection:', e.reason]);
  });
})();</script>`;

  const headMatch = /<head\b[^>]*>/i.exec(html);
  if (headMatch) {
    const idx = headMatch.index + headMatch[0].length;
    return html.slice(0, idx) + script + html.slice(idx);
  }
  const bodyMatch = /<body\b[^>]*>/i.exec(html);
  if (bodyMatch) {
    const idx = bodyMatch.index + bodyMatch[0].length;
    return html.slice(0, idx) + script + html.slice(idx);
  }
  return script + html;
};
