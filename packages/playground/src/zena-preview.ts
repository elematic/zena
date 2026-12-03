import {html, css, nothing, type PropertyValues} from 'lit';
import {customElement, property, query, state} from 'lit/decorators.js';
import {wrap, type Remote} from 'supertalk';
import '@radica/ui/components/icon-button/icon-button.js';
import '@radica/ui/components/text-input/text-input.js';
import type {TextInput as RadTextInput} from '@radica/ui/components/text-input/text-input.js';
import '@radica/ui/components/select/select.js';
import type {Select as RadSelect} from '@radica/ui/components/select/select.js';
import '@radica/ui/components/option/option.js';
import '@radica/ui/components/chip/chip.js';
import '@radica/ui/components/spinner/spinner.js';
import '@radica/bootstrap-icons/icons/arrow-left.svg.js';
import '@radica/bootstrap-icons/icons/arrow-right.svg.js';
import '@radica/bootstrap-icons/icons/arrow-clockwise.svg.js';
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
import {
  parsePreviewAddress,
  parseScopedRequestUrl,
} from './service-worker/port-routing.js';

export {parsePreviewAddress};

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
      gap: 4px;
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

    .url-bar rad-icon-button {
      color: var(--rad-neutral-text-muted, #94a3b8);
      flex-shrink: 0;
    }

    .url-bar rad-icon-button:hover:not([disabled]),
    .url-bar rad-icon-button:focus-visible:not([disabled]) {
      color: var(--rad-neutral-text-normal, #f8fafc);
    }

    .address-form {
      flex: 1;
      min-width: 0;
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .port-select {
      flex-shrink: 0;
      width: auto;
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        Consolas,
        monospace
      );
    }

    .port-chip {
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        Consolas,
        monospace
      );
      flex-shrink: 0;
    }

    .address-input {
      flex: 1;
      min-width: 0;
    }

    .address-input::part(input) {
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        Consolas,
        monospace
      );
      font-size: 0.78rem;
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
      color-scheme: light;
    }

    .waiting-overlay {
      position: absolute;
      inset: 0;
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 10px;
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
      this.#recordNavigation(data.path || '/', reportedPort);
    }
  };

  #recordNavigation(reportedPath: string, reportedPort: number | undefined) {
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

  #onPreviewIframeLoad() {
    try {
      const href = this.previewIframe?.contentWindow?.location?.href;
      if (!href || href === 'about:blank') return;
      const parsed = parseScopedRequestUrl(
        href,
        this.#normalizedSandboxUrl.href,
      );
      if (parsed.sessionId === this.#sessionId && parsed.pathWithQuery) {
        this.#recordNavigation(parsed.pathWithQuery, parsed.port);
      }
    } catch {
      // Cross-origin sandbox: relies on `zena-preview-navigate` postMessage.
    }
  }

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
    if (changedProperties.has('server')) {
      this.#initialLoadDone = false;
      this.historyEntries = [];
      this.historyIndex = -1;
      this.addressValue = '/';
      if (!this.server) {
        this.selectedPort = undefined;
        this.activePorts = [];
        if (this.#swReady) {
          this.#maybeInitialLoad();
        }
      } else if (this.activePorts.length > 0) {
        this.selectedPort = this.activePorts[0];
        if (this.#swReady) {
          this.#maybeInitialLoad();
        }
      }
    } else if (changedProperties.has('htmlFile')) {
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
    const val = (e.target as RadSelect).value;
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
                <rad-icon-button
                  icon-name="arrow-left"
                  size="small"
                  variant="text"
                  title="Back"
                  aria-label="Back"
                  ?disabled=${this.historyIndex <= 0}
                  @click=${this.#goBack}
                ></rad-icon-button>
                <rad-icon-button
                  icon-name="arrow-right"
                  size="small"
                  variant="text"
                  title="Forward"
                  aria-label="Forward"
                  ?disabled=${this.historyIndex >= this.historyEntries.length - 1}
                  @click=${this.#goForward}
                ></rad-icon-button>
                <rad-icon-button
                  icon-name="arrow-clockwise"
                  size="small"
                  variant="text"
                  title="Reload"
                  aria-label="Reload"
                  ?disabled=${waitingForServer}
                  @click=${() => this.reload()}
                ></rad-icon-button>
                <form class="address-form" @submit=${this.#onAddressSubmit}>
                  ${
                    this.activePorts.length > 1 ||
                    (this.activePorts.length === 1 && hasStaticHtml)
                      ? html`
                          <rad-select
                            class="port-select"
                            size="small"
                            aria-label="Active server port"
                            .value=${
                              this.selectedPort !== undefined
                                ? String(this.selectedPort)
                                : 'static'
                            }
                            @rad-change=${this.#onPortSelect}
                          >
                            ${this.activePorts.map(
                              (p) =>
                                html`<rad-option value=${String(p)}
                                  >:${p}</rad-option
                                >`,
                            )}
                            ${
                              hasStaticHtml
                                ? html`<rad-option value="static"
                                    >static</rad-option
                                  >`
                                : nothing
                            }
                          </rad-select>
                        `
                      : nothing
                  }
                  <rad-text-input
                    class="address-input"
                    size="small"
                    filled
                    aria-label="Preview URL path"
                    placeholder="/"
                    .value=${this.addressValue}
                    @input=${(e: Event) => {
                      this.addressValue = (e.target as RadTextInput).value;
                    }}
                  >
                    ${
                      !(
                        this.activePorts.length > 1 ||
                        (this.activePorts.length === 1 && hasStaticHtml)
                      ) && this.selectedPort !== undefined
                        ? html`<rad-chip
                            slot="prefix"
                            class="port-chip"
                            size="small"
                            color="light-blue"
                            .pill=${false}
                            >:${this.selectedPort}</rad-chip
                          >`
                        : nothing
                    }
                  </rad-text-input>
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
          @load=${this.#onPreviewIframeLoad}
        ></iframe>
        ${
          waitingForServer
            ? html`
                <div class="waiting-overlay">
                  <rad-spinner></rad-spinner>
                  <span>Starting Zena HTTP server…</span>
                </div>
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
