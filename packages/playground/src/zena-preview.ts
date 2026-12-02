import {html, css, nothing, type PropertyValues} from 'lit';
import {customElement, property, query, state} from 'lit/decorators.js';
import {wrap, type Remote} from 'supertalk';
import {PlaygroundConnectedElement} from './connected-element.js';
import type {ZenaProject} from './zena-project.js';
import {
  CONFIGURE_PROXY,
  CONNECT_PROJECT_TO_SW,
  UPDATE_SERVICE_WORKER,
  type ProxyMessage,
} from './preview-shared/proxy-api.js';
import {
  type HttpError,
  type SerializedHttpRequest,
  type SerializedHttpResponse,
  type ServiceWorkerAPI,
  type VirtualFile,
} from './preview-shared/service-worker-api.js';
import {serviceWorkerHash} from './preview-shared/versions.js';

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

/**
 * Sandboxed preview iframe element for Zena web and HTTP server projects.
 *
 * Connects to a `<zena-project>` and serves its files (`.html`, `.js`, `.css`,
 * and on-demand compiled `.wasm` from `.zena` files) as well as virtual HTTP
 * server ports (`{sessionId}--{port}/...`) through a Service Worker.
 */
@customElement('zena-preview')
export class ZenaPreview extends PlaygroundConnectedElement {
  static override styles = css`
    :host {
      position: relative;
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      box-sizing: border-box;
      background: #ffffff;
    }

    #proxy {
      display: none !important;
    }

    .url-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 8px;
      background: var(--rad-surface-chrome, #1e293b);
      border-bottom: 1px solid
        var(--rad-neutral-stroke-faint, rgba(255, 255, 255, 0.1));
      color: var(--rad-neutral-text-normal, #e2e8f0);
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.78rem;
      box-sizing: border-box;
    }

    .nav-btn {
      appearance: none;
      width: 24px;
      height: 24px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      border-radius: 5px;
      border: 1px solid transparent;
      background: transparent;
      color: var(--rad-neutral-text-muted, #94a3b8);
      font-size: 0.85rem;
      line-height: 1;
      cursor: pointer;
      padding: 0;
    }

    .nav-btn:hover:not(:disabled) {
      background: var(--rad-surface-raised, rgba(255, 255, 255, 0.08));
      color: var(--rad-neutral-text-normal, #f8fafc);
    }

    .nav-btn:disabled {
      opacity: 0.35;
      cursor: default;
    }

    .address-form {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 4px;
      background: var(--rad-surface-sunken, rgba(0, 0, 0, 0.25));
      border: 1px solid
        var(--rad-neutral-stroke-subtle, rgba(255, 255, 255, 0.12));
      border-radius: 6px;
      padding: 2px 6px;
    }

    .address-form:focus-within {
      border-color: var(--zena-c-brand-1, #38bdf8);
    }

    .port-badge,
    .port-select {
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        Consolas,
        monospace
      );
      font-size: 0.73rem;
      color: var(--zena-c-brand-1, #38bdf8);
      background: rgba(56, 189, 248, 0.12);
      border: none;
      border-radius: 4px;
      padding: 2px 5px;
      flex-shrink: 0;
    }

    .port-select {
      cursor: pointer;
    }

    .address-input {
      flex: 1;
      min-width: 0;
      border: none;
      outline: none;
      background: transparent;
      color: var(--rad-neutral-text-normal, #f8fafc);
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        Consolas,
        monospace
      );
      font-size: 0.78rem;
      padding: 2px 4px;
    }

    .iframe-wrap {
      position: relative;
      flex: 1;
      min-height: 0;
      display: flex;
    }

    #preview {
      flex: 1;
      width: 100%;
      height: 100%;
      border: none;
      background: #ffffff;
    }

    .waiting-overlay {
      position: absolute;
      inset: 0;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 16px;
      text-align: center;
      background: var(--rad-surface-sunken, #0f172a);
      color: var(--rad-neutral-text-muted, #94a3b8);
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.85rem;
    }
  `;

  /**
   * Base URL for the preview sandbox origin and service worker files.
   * Defaults to `/sandbox/`.
   */
  @property({type: String, attribute: 'sandbox-base-url'})
  sandboxBaseUrl = '/sandbox/';

  /**
   * Optional explicit entry HTML filename. If omitted, uses the project's
   * single `.html` file or `index.html`.
   */
  @property({type: String, attribute: 'html-file'})
  htmlFile?: string;

  /** Whether to show the browser-style URL bar (auto-shown for servers). */
  @property({type: Boolean, attribute: 'url-bar'})
  urlBar = false;

  /** Whether this preview is serving a live virtual HTTP server. */
  @property({type: Boolean})
  server = false;

  @query('#proxy')
  private proxyIframe!: HTMLIFrameElement;

  @query('#preview')
  private previewIframe!: HTMLIFrameElement;

  @state()
  private activePorts: number[] = [];

  @state()
  private selectedPort?: number;

  @state()
  private addressValue = '/';

  @state()
  private historyEntries: Array<{port: number | undefined; path: string}> = [];

  @state()
  private historyIndex = -1;

  #sessionId = `${Math.floor(Math.random() * 2 ** 52)}-${Date.now()}`;
  #serviceWorkerAPI?: Remote<ServiceWorkerAPI>;
  #proxyPort?: MessagePort;
  #swReady = false;
  #initialLoadDone = false;
  #navigatingFromHistory = false;

  #boundOnReloadPreview = () => {
    this.reload();
  };

  #boundOnPortsChanged = (e: Event) => {
    const ports = (e as CustomEvent<{ports: number[]}>).detail?.ports ?? [];
    const prevPort = this.selectedPort;
    this.activePorts = [...ports];
    if (ports.length > 0) {
      if (
        this.selectedPort === undefined ||
        !ports.includes(this.selectedPort)
      ) {
        this.selectedPort = ports[0];
      }
      if (this.#swReady && (prevPort !== this.selectedPort || this.server)) {
        this.navigate(this.addressValue || '/', this.selectedPort);
      }
    } else if (this.server) {
      this.selectedPort = undefined;
    }
  };

  #boundOnWindowMessage = (e: MessageEvent) => {
    const data = e.data;
    if (!data || data.sessionId !== this.#sessionId) return;

    if (
      data.type === 'zena-preview-console' &&
      typeof data.message === 'string'
    ) {
      const level =
        data.level === 'warn' || data.level === 'error' || data.level === 'info'
          ? data.level
          : 'log';
      this.projectElement?.addConsoleLog(level, data.message);
    } else if (
      data.type === 'zena-preview-navigate' &&
      typeof data.path === 'string'
    ) {
      const reportedPort =
        typeof data.port === 'number' ? data.port : undefined;
      const reportedPath = data.path || '/';
      this.addressValue = reportedPath;
      if (reportedPort !== undefined) {
        this.selectedPort = reportedPort;
      }
      if (this.#navigatingFromHistory) {
        this.#navigatingFromHistory = false;
        return;
      }
      const current = this.historyEntries[this.historyIndex];
      if (
        !current ||
        current.path !== reportedPath ||
        current.port !== reportedPort
      ) {
        const nextEntries = this.historyEntries.slice(0, this.historyIndex + 1);
        nextEntries.push({port: reportedPort, path: reportedPath});
        this.historyEntries = nextEntries;
        this.historyIndex = nextEntries.length - 1;
      }
    }
  };

  override connectedCallback() {
    super.connectedCallback();
    if (typeof window !== 'undefined') {
      window.addEventListener('message', this.#boundOnWindowMessage);
    }
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    if (typeof window !== 'undefined') {
      window.removeEventListener('message', this.#boundOnWindowMessage);
    }
  }

  get #normalizedSandboxUrl(): URL {
    const base =
      typeof window !== 'undefined'
        ? window.location.href
        : 'http://localhost/';
    const url = new URL(this.sandboxBaseUrl, base);
    if (!url.pathname.endsWith('/')) {
      url.pathname += '/';
    }
    return url;
  }

  get #effectiveHtmlFile(): string {
    return (
      this.htmlFile ?? this.projectElement?.getPreviewHtmlFile() ?? 'index.html'
    );
  }

  protected override onProjectConnected(project: ZenaProject) {
    project.addEventListener('reload-preview', this.#boundOnReloadPreview);
    project.addEventListener('ports-changed', this.#boundOnPortsChanged);
    if (project.activePorts.length > 0) {
      this.activePorts = [...project.activePorts];
      this.selectedPort ??= project.activePorts[0];
    }
  }

  protected override onProjectDisconnected(project: ZenaProject) {
    project.removeEventListener('reload-preview', this.#boundOnReloadPreview);
    project.removeEventListener('ports-changed', this.#boundOnPortsChanged);
  }

  protected override onProjectUpdate() {
    super.onProjectUpdate();
    this.#maybeInitialLoad();
  }

  override updated(changedProperties: PropertyValues) {
    super.updated(changedProperties);
    if (changedProperties.has('htmlFile')) {
      if (this.#swReady && !this.server) {
        this.reload();
      }
    }
  }

  #maybeInitialLoad() {
    if (this.#initialLoadDone || !this.#swReady) return;
    const project = this.projectElement;
    if (!project) return;
    if (this.server) {
      if (this.selectedPort !== undefined) {
        this.#initialLoadDone = true;
        this.navigate(this.addressValue || '/', this.selectedPort);
      }
      return;
    }
    if (project.status === 'ready' || project.status === 'error') {
      this.#initialLoadDone = true;
      this.reload();
    }
  }

  #buildTargetUrl(path: string, port?: number): string {
    const cleanPath = path.startsWith('/') ? path.slice(1) : path;
    if (port !== undefined) {
      return new URL(
        `${this.#sessionId}--${port}/${cleanPath}`,
        this.#normalizedSandboxUrl,
      ).href;
    }
    return new URL(
      `${this.#sessionId}/${cleanPath}`,
      this.#normalizedSandboxUrl,
    ).href;
  }

  /** Navigates the preview iframe to `path` (on `port` if set). */
  navigate(path: string, port = this.selectedPort) {
    if (!this.previewIframe || !this.#swReady) return;
    const normalizedPath = path.startsWith('/') ? path : `/${path}`;
    this.addressValue = normalizedPath;
    if (port !== undefined) {
      this.selectedPort = port;
    }
    this.previewIframe.src = this.#buildTargetUrl(normalizedPath, port);
  }

  /**
   * Reloads the preview iframe from the active server port or entry HTML file.
   */
  reload() {
    if (!this.previewIframe || !this.#swReady) return;
    if (this.selectedPort !== undefined) {
      this.navigate(this.addressValue || '/', this.selectedPort);
      return;
    }
    if (this.server) {
      return;
    }
    const targetUrl = this.#buildTargetUrl(this.#effectiveHtmlFile, undefined);
    this.addressValue = `/${this.#effectiveHtmlFile}`;
    this.previewIframe.src = targetUrl;
  }

  #goBack() {
    if (this.historyIndex <= 0) return;
    this.historyIndex -= 1;
    const entry = this.historyEntries[this.historyIndex];
    this.#navigatingFromHistory = true;
    this.navigate(entry.path, entry.port);
  }

  #goForward() {
    if (this.historyIndex >= this.historyEntries.length - 1) return;
    this.historyIndex += 1;
    const entry = this.historyEntries[this.historyIndex];
    this.#navigatingFromHistory = true;
    this.navigate(entry.path, entry.port);
  }

  #onAddressSubmit(e: Event) {
    e.preventDefault();
    const {port, path} = parsePreviewAddress(
      this.addressValue,
      this.selectedPort,
      this.activePorts,
    );
    this.navigate(path, port);
  }

  #onPortSelect(e: Event) {
    const val = (e.target as HTMLSelectElement).value;
    if (val === 'static') {
      this.selectedPort = undefined;
      this.reload();
    } else {
      const port = Number(val);
      if (Number.isInteger(port)) {
        this.navigate('/', port);
      }
    }
  }

  #postMessageToProxyIframe(message: ProxyMessage, transfer?: Transferable[]) {
    const proxyWindow = this.proxyIframe?.contentWindow;
    if (!proxyWindow) {
      throw new Error(
        'Unexpected internal error: proxy iframe has no contentWindow',
      );
    }
    proxyWindow.postMessage(message, '*', transfer);
  }

  #onServiceWorkerProxyIframeLoad() {
    const channel = new MessageChannel();
    this.#proxyPort = channel.port1;
    this.#proxyPort.addEventListener(
      'message',
      (e: MessageEvent<ProxyMessage>) => {
        if (e.data.type === CONNECT_PROJECT_TO_SW) {
          void this.#onNewServiceWorkerPort(e.data.port);
        }
      },
    );
    this.#proxyPort.start();
    this.#postMessageToProxyIframe(
      {
        type: CONFIGURE_PROXY,
        scope: this.#normalizedSandboxUrl.pathname,
        port: channel.port2,
      },
      [channel.port2],
    );
  }

  async #onNewServiceWorkerPort(port: MessagePort) {
    port.start();
    this.#serviceWorkerAPI = await wrap<ServiceWorkerAPI>(port, {
      nestedProxies: true,
    });

    const remoteHash = await this.#serviceWorkerAPI.getHash();
    if (remoteHash !== serviceWorkerHash) {
      this.#postMessageToProxyIframe({type: UPDATE_SERVICE_WORKER});
      return;
    }

    await this.#serviceWorkerAPI.setFileAPI(
      {
        getFile: (name: string) => this.#getFile(name),
        handleHttpRequest: (targetPort: number, req: SerializedHttpRequest) =>
          this.#handleHttpRequest(targetPort, req),
      },
      this.#sessionId,
    );
    this.#swReady = true;
    this.#maybeInitialLoad();
    if (!this.#initialLoadDone && !this.server) {
      this.#initialLoadDone = true;
      this.reload();
    }
  }

  async #getFile(name: string): Promise<VirtualFile | HttpError> {
    const project = this.projectElement;
    if (!project) {
      return {
        status: 404,
        body: `No project connected for ${name}`,
      };
    }
    return project.getFile(name);
  }

  async #handleHttpRequest(
    port: number,
    req: SerializedHttpRequest,
  ): Promise<SerializedHttpResponse> {
    const project = this.projectElement;
    if (!project) {
      return {
        status: 503,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: new TextEncoder().encode('No project connected\n'),
      };
    }
    return project.handleHttpRequest(port, req);
  }

  override render() {
    const proxySrc = new URL(
      `service-worker-proxy.html#session-id=${this.#sessionId}`,
      this.#normalizedSandboxUrl,
    ).href;
    const showUrlBar =
      this.urlBar || this.server || this.activePorts.length > 0;
    const waitingForServer = this.server && this.selectedPort === undefined;
    const hasStaticHtml = Boolean(this.projectElement?.getPreviewHtmlFile());

    return html`
      <iframe
        id="proxy"
        src=${proxySrc}
        @load=${this.#onServiceWorkerProxyIframeLoad}
      ></iframe>
      ${
        showUrlBar
          ? html`
              <div class="url-bar">
                <button
                  type="button"
                  class="nav-btn"
                  title="Back"
                  aria-label="Back"
                  ?disabled=${this.historyIndex <= 0}
                  @click=${this.#goBack}
                >
                  ←
                </button>
                <button
                  type="button"
                  class="nav-btn"
                  title="Forward"
                  aria-label="Forward"
                  ?disabled=${this.historyIndex >= this.historyEntries.length - 1}
                  @click=${this.#goForward}
                >
                  →
                </button>
                <button
                  type="button"
                  class="nav-btn"
                  title="Reload"
                  aria-label="Reload"
                  ?disabled=${waitingForServer}
                  @click=${() => this.reload()}
                >
                  ↻
                </button>
                <form class="address-form" @submit=${this.#onAddressSubmit}>
                  ${
                    this.activePorts.length > 1 ||
                    (this.activePorts.length === 1 && hasStaticHtml)
                      ? html`
                          <select
                            class="port-select"
                            aria-label="Active server port"
                            .value=${
                              this.selectedPort !== undefined
                                ? String(this.selectedPort)
                                : 'static'
                            }
                            @change=${this.#onPortSelect}
                          >
                            ${this.activePorts.map(
                              (p) =>
                                html`<option value=${String(p)}>:${p}</option>`,
                            )}
                            ${
                              hasStaticHtml
                                ? html`<option value="static">static</option>`
                                : nothing
                            }
                          </select>
                        `
                      : this.selectedPort !== undefined
                        ? html`<span class="port-badge"
                            >:${this.selectedPort}</span
                          >`
                        : nothing
                  }
                  <input
                    type="text"
                    class="address-input"
                    aria-label="Preview URL path"
                    .value=${this.addressValue}
                    @input=${(e: Event) => {
                      this.addressValue = (e.target as HTMLInputElement).value;
                    }}
                    placeholder="/"
                  />
                </form>
              </div>
            `
          : nothing
      }
      <div class="iframe-wrap">
        <iframe
          id="preview"
          title="Zena Web Preview"
          sandbox="allow-scripts allow-same-origin allow-forms"
        ></iframe>
        ${
          waitingForServer
            ? html`
                <div class="waiting-overlay">Starting Zena HTTP server…</div>
              `
            : nothing
        }
      </div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'zena-preview': ZenaPreview;
  }
}
