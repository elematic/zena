import {html, css, nothing, type PropertyValues} from 'lit';
import {customElement, property, state} from 'lit/decorators.js';
import '@radica/ui/components/button/button.js';
import '@radica/ui/components/dropdown/dropdown.js';
import '@radica/ui/components/icon-button/icon-button.js';
import '@radica/ui/components/menu/menu.js';
import '@radica/ui/components/menu-item/menu-item.js';
import '@radica/ui/components/tab-group/tab-group.js';
import '@radica/ui/components/tab/tab.js';
import '@radica/ui/components/tab-panel/tab-panel.js';
import '@radica/bootstrap-icons/icons/gear.svg.js';
import {PlaygroundConnectedElement} from './connected-element.js';
import type {OptLevel} from './types.js';
import {formatByteSize, formatCompileTime} from './util.js';

export const OPT_LEVEL_OPTIONS: ReadonlyArray<{
  value: OptLevel;
  label: string;
}> = [
  {value: 0, label: '-O0 (None)'},
  {value: 1, label: '-O1 (Default)'},
  {value: 2, label: '-O2 (Full)'},
];
import './zena-console.js';
import './zena-preview.js';
import './zena-fx-preview.js';
import './zena-terminal.js';

/**
 * An output console pane element with integrated status indicator and Run/Clear controls.
 *
 * Connects to a `<zena-project>` (via ancestor DOM, shadow DOM, or `project="id"` attribute)
 * and composes `<zena-console>` for log output streaming.
 *
 * ```html
 * <zena-output project="my-project"></zena-output>
 * ```
 */
@customElement('zena-output')
export class ZenaOutput extends PlaygroundConnectedElement {
  static override styles = css`
    :host {
      display: grid;
      grid-template-rows: min-content 1fr min-content;
      min-width: 280px;
      min-height: 120px;
      height: 100%;
      background: var(--rad-surface-sunken);
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        'Fira Code',
        Consolas,
        monospace
      );
      font-size: 0.85rem;
      border-radius: var(--rad-border-radius-medium, 8px);
      border: 1px solid var(--rad-neutral-stroke-faint);
      overflow: hidden;
      color: var(--rad-neutral-text-normal);
    }

    .output-header {
      grid-row: 1;
      padding: 0 12px;
      background: var(--rad-surface-chrome);
      border-bottom: 1px solid var(--rad-neutral-stroke-faint);
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 12px;
      height: 40px;
      min-height: 40px;
      max-height: 40px;
      box-sizing: border-box;
    }

    .output-title {
      display: flex;
      align-items: center;
      gap: 8px;
      height: 100%;
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.75rem;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.05em;
      color: var(--rad-neutral-text-muted);
    }

    rad-tab-group.mode-tabs {
      height: 40px;
      --track-color: transparent;
      --indicator-color: var(--zena-c-brand-1, var(--rad-primary-fill-solid));
      --track-width: 2px;
    }

    rad-tab-group.mode-tabs::part(tab-bar),
    rad-tab-group.mode-tabs::part(tabs) {
      height: 40px;
      box-sizing: border-box;
    }

    rad-tab-group.mode-tabs::part(body),
    rad-tab-group.mode-tabs rad-tab-panel {
      display: none !important;
    }

    rad-tab-group.mode-tabs rad-tab {
      height: 40px;
      box-sizing: border-box;
      padding: 0 10px;
      display: inline-flex;
      align-items: center;
      justify-content: center;
      font-size: 12px;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.04em;
      color: var(--rad-neutral-text-muted);
      border-radius: 0;
    }

    rad-tab-group.mode-tabs rad-tab:hover:not([disabled]) {
      color: var(--rad-neutral-text-normal);
    }

    rad-tab-group.mode-tabs rad-tab[active] {
      color: var(--zena-c-brand-1, var(--rad-primary-fill-solid));
    }

    .diag-badge {
      font-size: 0.72rem;
      font-weight: 500;
      padding: 1px 6px;
      border-radius: var(--rad-border-radius-small, 4px);
    }

    .diag-badge-error {
      background: var(--rad-danger-fill-ghost, rgba(239, 68, 68, 0.15));
      color: var(--rad-danger-text-normal, #f87171);
      border: 1px solid var(--rad-danger-stroke-subtle, rgba(239, 68, 68, 0.3));
    }

    .diag-badge-warning {
      background: var(--rad-warning-fill-ghost, rgba(245, 158, 11, 0.15));
      color: var(--rad-warning-text-normal, #fbbf24);
      border: 1px solid
        var(--rad-warning-stroke-subtle, rgba(245, 158, 11, 0.3));
    }

    .header-controls {
      display: flex;
      align-items: center;
      gap: 8px;
    }

    rad-dropdown.settings-dropdown {
      display: inline-flex;
    }

    rad-dropdown.settings-dropdown rad-icon-button {
      color: var(--rad-neutral-text-muted, #94a3b8);
      transition: color 0.15s ease;
    }

    rad-dropdown.settings-dropdown rad-icon-button:hover,
    rad-dropdown.settings-dropdown rad-icon-button:focus-visible {
      color: var(--rad-neutral-text-normal, #f8fafc);
    }

    .menu-section-label {
      padding: 4px 12px;
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.7rem;
      font-weight: 600;
      text-transform: uppercase;
      letter-spacing: 0.05em;
      color: var(--rad-neutral-text-muted, #94a3b8);
      user-select: none;
    }

    .status-indicator {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.72rem;
      color: var(--rad-neutral-text-muted, #94a3b8);
    }

    .output-footer {
      grid-row: 3;
      padding: 0 12px;
      height: 24px;
      min-height: 24px;
      background: var(--rad-surface-chrome);
      border-top: 1px solid var(--rad-neutral-stroke-faint);
      display: flex;
      justify-content: space-between;
      align-items: center;
      gap: 12px;
      box-sizing: border-box;
      font-family: var(
        --rad-font-family-mono,
        'JetBrains Mono',
        'Fira Code',
        Consolas,
        monospace
      );
      font-size: 0.72rem;
      color: var(--rad-neutral-text-muted, #94a3b8);
    }

    .build-stats {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      white-space: nowrap;
      overflow: hidden;
      text-overflow: ellipsis;
    }

    .build-stats-sep {
      opacity: 0.5;
    }

    .dot {
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: #e2e8f0;
    }

    .dot-ready {
      background: var(--rad-success-fill-solid, #10b981);
      box-shadow: 0 0 6px var(--rad-success-fill-solid, #10b981);
    }

    .dot-checking {
      background: var(--rad-warning-text-normal, #f59e0b);
      animation: pulse 1.5s infinite;
    }

    .dot-error {
      background: var(--rad-danger-text-normal, #ef4444);
      box-shadow: 0 0 6px var(--rad-danger-text-normal, #ef4444);
    }

    @keyframes pulse {
      0%,
      100% {
        opacity: 1;
      }
      50% {
        opacity: 0.4;
      }
    }

    .run-icon {
      width: 12px;
      height: 12px;
      fill: currentColor;
      display: inline-block;
      vertical-align: -1px;
    }

    .key-shortcut {
      font-size: 0.68rem;
      opacity: 0.85;
      margin-left: 3px;
      font-family: inherit;
    }

    .output-body {
      grid-row: 2;
      min-height: 0;
      height: 100%;
      overflow: hidden;
      display: flex;
      flex-direction: column;
      box-sizing: border-box;
    }

    .output-body zena-console,
    .output-body zena-preview,
    .output-body zena-fx-preview,
    .output-body zena-terminal {
      flex: 1;
      height: 100%;
      min-height: 0;
      border: none;
      background: transparent;
    }

    .output-body.split zena-preview,
    .output-body.split zena-fx-preview {
      flex: 3 1 0;
    }

    .output-body.split zena-console {
      flex: 1.5 1 0;
      border-top: 1px solid
        var(--rad-neutral-stroke-faint, rgba(255, 255, 255, 0.12));
    }

    .output-body [hidden] {
      display: none !important;
    }
  `;

  /** If true, hides the top controls header bar. */
  @property({type: Boolean, attribute: 'hide-header'})
  hideHeader = false;

  /** If true, shows the live web preview iframe with a Preview/Console toggle. */
  @property({type: Boolean, reflect: true})
  preview = false;

  /** If true, shows the live ZenaFX canvas preview with a Preview/Console toggle. */
  @property({type: Boolean, reflect: true})
  zenafx = false;

  /** If true, runs a virtual HTTP server and shows Preview + Console with URL bar. */
  @property({type: Boolean, reflect: true})
  server = false;

  /** If true, enables an interactive ZenaFX shell tab (`<zena-terminal>`). */
  @property({type: Boolean, reflect: true})
  terminal = false;

  /** Whether to show the URL bar on `<zena-preview>`. */
  @property({type: Boolean, attribute: 'url-bar'})
  urlBar = false;

  /** Base URL for the preview sandbox origin and service worker files. */
  @property({type: String, attribute: 'sandbox-base-url'})
  sandboxBaseUrl = '/sandbox/';

  /** Base URL for ZenaFX runtime assets (`runtime.js`, engine Wasm, fonts). */
  @property({type: String, attribute: 'zenafx-base-url'})
  zenafxBaseUrl = '/demos/zenafx/';

  /** Base URL for `shell.wasm` and lazy `/bin/*.wasm` tools. */
  @property({type: String, attribute: 'shell-base-url'})
  shellBaseUrl = '/demos/shell/';

  @state()
  private activeTab: 'preview' | 'console' | 'split' | 'terminal' = 'preview';

  #initializedTab = false;

  override willUpdate(changedProperties: PropertyValues) {
    if (!this.#initializedTab) {
      if (this.server) {
        this.#initializedTab = true;
        this.activeTab = 'split';
      } else if (this.terminal && !this.preview && !this.zenafx) {
        this.#initializedTab = true;
        this.activeTab = 'terminal';
      } else if (this.preview || this.zenafx) {
        this.#initializedTab = true;
        this.activeTab = 'preview';
      }
      return;
    }

    if (changedProperties.has('server')) {
      if (this.server) {
        this.activeTab = 'split';
      } else if (this.activeTab === 'split') {
        this.activeTab =
          this.preview || this.zenafx
            ? 'preview'
            : this.terminal
              ? 'terminal'
              : 'console';
      }
    } else if (
      (changedProperties.has('preview') || changedProperties.has('zenafx')) &&
      (this.preview || this.zenafx) &&
      !this.server
    ) {
      this.activeTab = 'preview';
    } else if (
      changedProperties.has('terminal') &&
      this.terminal &&
      !this.preview &&
      !this.zenafx &&
      !this.server
    ) {
      this.activeTab = 'terminal';
    } else if (
      (changedProperties.has('preview') ||
        changedProperties.has('zenafx') ||
        changedProperties.has('terminal')) &&
      !this.preview &&
      !this.zenafx &&
      !this.server &&
      !this.terminal
    ) {
      this.activeTab = 'console';
    }
  }

  override firstUpdated() {
    requestAnimationFrame(() => {
      const tabGroup = this.shadowRoot?.querySelector(
        'rad-tab-group.mode-tabs',
      ) as {show?: (name: string) => void} | null;
      if (tabGroup && typeof tabGroup.show === 'function') {
        tabGroup.show(this.activeTab);
      }
    });
  }

  override updated(changedProperties: PropertyValues) {
    super.updated(changedProperties);
    const tabGroup = this.shadowRoot?.querySelector(
      'rad-tab-group.mode-tabs',
    ) as {show?: (name: string) => void} | null;
    if (tabGroup && typeof tabGroup.show === 'function') {
      tabGroup.show(this.activeTab);
    }
  }

  #onModeTabClick = (e: MouseEvent) => {
    const tab = (e.target as HTMLElement).closest('rad-tab');
    const panel = tab?.panel;
    if (
      panel === 'preview' ||
      panel === 'split' ||
      panel === 'terminal' ||
      panel === 'console'
    ) {
      this.activeTab = panel;
    }
  };

  private get isMac(): boolean {
    return (
      typeof navigator !== 'undefined' &&
      /Mac|iPod|iPhone|iPad/.test(
        navigator.userAgent || navigator.platform || '',
      )
    );
  }

  private runProgram() {
    this.projectElement?.run();
  }

  private clearConsole() {
    this.projectElement?.clearConsole();
  }

  private selectOptLevel(level: OptLevel) {
    const project = this.projectElement;
    if (project) {
      project.optLevel = level;
    }
    this.dispatchEvent(
      new CustomEvent('opt-level-change', {
        detail: {optLevel: level},
        bubbles: true,
        composed: true,
      }),
    );
    if (project && (this.preview || this.zenafx || this.server)) {
      project.run();
    }
  }

  override render() {
    const project = this.projectElement;
    const diagnostics =
      project?.getEffectiveDiagnostics?.() ?? project?.diagnostics ?? [];
    const errorCount = diagnostics.filter((d) => d.severity === 'error').length;
    const warningCount = diagnostics.filter(
      (d) => d.severity === 'warning',
    ).length;
    const status = project?.status ?? 'loading';
    const optLevel: OptLevel = project?.optLevel ?? 1;
    const stats = project?.lastCompileStats;
    const shortcutLabel = this.isMac ? '⌘↵' : 'Ctrl+Enter';
    const hasPreview = this.preview || this.zenafx || this.server;
    const hasModeTabs = hasPreview || this.terminal;
    const showPreviewPane =
      hasPreview &&
      (this.activeTab === 'preview' || this.activeTab === 'split');
    const showConsolePane =
      !hasModeTabs ||
      this.activeTab === 'console' ||
      this.activeTab === 'split';
    const showTerminalPane = this.terminal && this.activeTab === 'terminal';

    return html`
      ${
        !this.hideHeader
          ? html`
              <div class="output-header">
                <div class="output-title">
                  ${
                    hasModeTabs
                      ? html`
                          <rad-tab-group
                            class="mode-tabs"
                            @click=${this.#onModeTabClick}
                          >
                            ${
                              hasPreview
                                ? html`
                                    <rad-tab
                                      slot="tabs"
                                      panel="preview"
                                      ?active=${this.activeTab === 'preview'}
                                    >
                                      Preview
                                    </rad-tab>
                                  `
                                : nothing
                            }
                            ${
                              this.server
                                ? html`
                                    <rad-tab
                                      slot="tabs"
                                      panel="split"
                                      ?active=${this.activeTab === 'split'}
                                    >
                                      Split
                                    </rad-tab>
                                  `
                                : nothing
                            }
                            ${
                              this.terminal
                                ? html`
                                    <rad-tab
                                      slot="tabs"
                                      panel="terminal"
                                      ?active=${this.activeTab === 'terminal'}
                                    >
                                      Terminal
                                    </rad-tab>
                                  `
                                : nothing
                            }
                            <rad-tab
                              slot="tabs"
                              panel="console"
                              ?active=${this.activeTab === 'console'}
                            >
                              Console
                            </rad-tab>
                            ${
                              hasPreview
                                ? html`<rad-tab-panel
                                    name="preview"
                                  ></rad-tab-panel>`
                                : nothing
                            }
                            ${
                              this.server
                                ? html`<rad-tab-panel
                                    name="split"
                                  ></rad-tab-panel>`
                                : nothing
                            }
                            ${
                              this.terminal
                                ? html`<rad-tab-panel
                                    name="terminal"
                                  ></rad-tab-panel>`
                                : nothing
                            }
                            <rad-tab-panel name="console"></rad-tab-panel>
                          </rad-tab-group>
                        `
                      : html`<span>Output</span>`
                  }
                  ${
                    errorCount > 0
                      ? html`
                          <span class="diag-badge diag-badge-error">
                            ${errorCount} Error${errorCount === 1 ? '' : 's'}
                          </span>
                        `
                      : warningCount > 0
                        ? html`
                            <span class="diag-badge diag-badge-warning">
                              ${warningCount}
                              Warning${warningCount === 1 ? '' : 's'}
                            </span>
                          `
                        : ''
                  }
                </div>

                <div class="header-controls">
                  <rad-button
                    size="small"
                    variant="success"
                    @click=${() => this.runProgram()}
                    title="${
                      hasPreview ? 'Reload Preview' : 'Run Program'
                    } (${shortcutLabel})"
                  >
                    <svg slot="prefix" class="run-icon" viewBox="0 0 24 24">
                      <path d="M8 5v14l11-7z" />
                    </svg>
                    Run
                    <span class="key-shortcut" slot="suffix"
                      >${shortcutLabel}</span
                    >
                  </rad-button>

                  <rad-dropdown class="settings-dropdown">
                    <rad-icon-button
                      slot="trigger"
                      icon-name="gear"
                      size="small"
                      variant="text"
                      title=${`Compiler Settings (Optimization: -O${optLevel})`}
                      aria-label="Compiler Settings"
                    ></rad-icon-button>
                    <rad-menu>
                      <div class="menu-section-label">Optimization</div>
                      ${OPT_LEVEL_OPTIONS.map(
                        (opt) => html`
                          <rad-menu-item
                            value=${String(opt.value)}
                            ?checked=${optLevel === opt.value}
                            checkable
                            @click=${() => this.selectOptLevel(opt.value)}
                          >
                            ${opt.label}
                          </rad-menu-item>
                        `,
                      )}
                    </rad-menu>
                  </rad-dropdown>

                  ${
                    !hasPreview || showConsolePane
                      ? html`
                          <rad-button
                            size="small"
                            variant="neutral"
                            outline
                            @click=${() => this.clearConsole()}
                          >
                            Clear
                          </rad-button>
                        `
                      : nothing
                  }

                  <slot name="actions"></slot>
                </div>
              </div>
            `
          : ''
      }

      <div class="output-body ${this.activeTab === 'split' ? 'split' : ''}">
        ${
          this.zenafx
            ? html`
                <zena-fx-preview
                  .project=${project}
                  .zenafxBaseUrl=${this.zenafxBaseUrl}
                  ?hidden=${!showPreviewPane}
                ></zena-fx-preview>
              `
            : this.preview || this.server
              ? html`
                  <zena-preview
                    .project=${project}
                    .sandboxBaseUrl=${this.sandboxBaseUrl}
                    ?server=${this.server}
                    ?url-bar=${this.urlBar}
                    ?hidden=${!showPreviewPane}
                  ></zena-preview>
                `
              : nothing
        }
        ${
          this.terminal
            ? html`
                <zena-terminal
                  .project=${project}
                  .zenafxBaseUrl=${this.zenafxBaseUrl}
                  .shellBaseUrl=${this.shellBaseUrl}
                  ?active=${showTerminalPane}
                  ?hidden=${!showTerminalPane}
                ></zena-terminal>
              `
            : nothing
        }
        <zena-console
          .project=${project}
          ?hidden=${!showConsolePane}
        ></zena-console>
      </div>

      ${
        !this.hideHeader
          ? html`
              <div class="output-footer">
                <div class="status-indicator">
                  <span
                    class="dot ${
                      status === 'ready'
                        ? 'dot-ready'
                        : status === 'checking'
                          ? 'dot-checking'
                          : 'dot-error'
                    }"
                  ></span>
                  <span>
                    ${
                      status === 'loading'
                        ? 'Loading...'
                        : status === 'checking'
                          ? 'Checking...'
                          : status === 'error'
                            ? 'Error'
                            : 'Ready'
                    }
                  </span>
                </div>

                <div class="build-stats">
                  <span title="Compiler optimization level"
                    >-O${stats?.optLevel ?? optLevel}</span
                  >
                  ${
                    stats
                      ? html`
                          <span class="build-stats-sep">·</span>
                          <span title="Time to compile to WebAssembly"
                            >Compiled in
                            ${formatCompileTime(stats.compileTimeMs)}</span
                          >
                          <span class="build-stats-sep">·</span>
                          <span title="Compiled WebAssembly module size"
                            >${formatByteSize(stats.wasmBytes)}</span
                          >
                        `
                      : nothing
                  }
                </div>
              </div>
            `
          : nothing
      }
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'zena-output': ZenaOutput;
  }
}
