import {html, css, nothing, type PropertyValues} from 'lit';
import {customElement, property, state} from 'lit/decorators.js';
import {PlaygroundConnectedElement} from './connected-element.js';
import type {ZenaProject} from './zena-project.js';

interface ZenaFxEngineInstance {
  registerFont(bytes: Uint8Array): void;
  registerMonospaceFont(bytes: Uint8Array): void;
  dispose(): void;
}

interface ZenaFxEngineModule {
  instantiate(): Promise<ZenaFxEngineInstance>;
}

interface ZenaFxSurfaceInstance {
  readonly backend: 'canvas2d' | 'webgpu';
  loadComponent(
    bytes: Uint8Array,
    options?: {
      onStdout?: (chunk: Uint8Array) => void;
      onStderr?: (chunk: Uint8Array) => void;
      onTrap?: (err: Error) => void;
    },
  ): Promise<void>;
  dispose(): void;
}

interface ZenaFxWebRuntime {
  RenderEngineModule: {
    compile(
      engineBytes: ArrayBuffer | Uint8Array,
      platformBytes: ArrayBuffer | Uint8Array,
    ): Promise<ZenaFxEngineModule>;
  };
  ZenaFxCanvasSurface: {
    create(
      canvas: HTMLCanvasElement,
      engine: ZenaFxEngineInstance,
      options?: {backend?: 'canvas2d' | 'webgpu'},
    ): Promise<ZenaFxSurfaceInstance>;
  };
}

interface ZenaFxAssetBundle {
  runtime: ZenaFxWebRuntime;
  engineModule: ZenaFxEngineModule;
  fontBytes: Uint8Array;
  monoFontBytes: Uint8Array;
}

const assetCache = new Map<string, Promise<ZenaFxAssetBundle>>();

async function loadZenaFxAssets(baseUrl: URL): Promise<ZenaFxAssetBundle> {
  const key = baseUrl.href;
  const cached = assetCache.get(key);
  if (cached) {
    return cached;
  }
  const promise = (async () => {
    const runtimeUrl = new URL('runtime.js', baseUrl).href;
    const [runtime, engineRes, platformRes, fontRes, monoFontRes] =
      await Promise.all([
        import(/* @vite-ignore */ runtimeUrl) as Promise<ZenaFxWebRuntime>,
        fetch(new URL('zenafx_web_engine.wasm', baseUrl)),
        fetch(new URL('platform.wasm', baseUrl)),
        fetch(new URL('font.ttf', baseUrl)),
        fetch(new URL('font-mono.ttf', baseUrl)),
      ]);
    if (!engineRes.ok) {
      throw new Error(
        `Failed to fetch zenafx_web_engine.wasm (${engineRes.status})`,
      );
    }
    if (!platformRes.ok) {
      throw new Error(`Failed to fetch platform.wasm (${platformRes.status})`);
    }
    if (!fontRes.ok) {
      throw new Error(`Failed to fetch font.ttf (${fontRes.status})`);
    }
    if (!monoFontRes.ok) {
      throw new Error(`Failed to fetch font-mono.ttf (${monoFontRes.status})`);
    }
    const [engineBuf, platformBuf, fontBuf, monoFontBuf] = await Promise.all([
      engineRes.arrayBuffer(),
      platformRes.arrayBuffer(),
      fontRes.arrayBuffer(),
      monoFontRes.arrayBuffer(),
    ]);
    const engineModule = await runtime.RenderEngineModule.compile(
      engineBuf,
      platformBuf,
    );
    return {
      runtime,
      engineModule,
      fontBytes: new Uint8Array(fontBuf),
      monoFontBytes: new Uint8Array(monoFontBuf),
    };
  })();

  promise.catch(() => {
    assetCache.delete(key);
  });
  assetCache.set(key, promise);
  return promise;
}

/**
 * Lazy-loaded ZenaFX canvas preview element for `<zena-playground zenafx>`.
 *
 * Dynamically imports `{zenafxBaseUrl}runtime.js`, fetches and caches the
 * ZenaFX render engine and fonts, compiles the connected `<zena-project>` as a
 * WebAssembly component, and renders it on an HTML `<canvas>`.
 */
@customElement('zena-fx-preview')
export class ZenaFxPreview extends PlaygroundConnectedElement {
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
      overflow: hidden;
    }

    .stage {
      position: relative;
      flex: 1;
      width: 100%;
      min-height: 0;
      overflow: hidden;
      background: #ffffff;
    }

    .stage canvas {
      display: block;
      width: 100%;
      height: 100%;
      touch-action: none;
    }

    .overlay {
      position: absolute;
      inset: 0;
      display: flex;
      align-items: center;
      justify-content: center;
      padding: 16px;
      text-align: center;
      background: rgba(15, 17, 23, 0.78);
      color: #f8fafc;
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.85rem;
      line-height: 1.4;
      pointer-events: none;
    }

    .overlay.error {
      background: rgba(69, 10, 10, 0.88);
      color: #fecaca;
    }

    .backend-toggle {
      position: absolute;
      right: 8px;
      bottom: 8px;
      z-index: 5;
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.7rem;
      padding: 3px 7px;
      border-radius: 5px;
      border: 1px solid rgba(148, 163, 184, 0.35);
      background: rgba(15, 23, 42, 0.72);
      color: #e2e8f0;
      backdrop-filter: blur(6px);
      cursor: pointer;
    }
  `;

  /**
   * Base URL for ZenaFX runtime assets (`runtime.js`, `zenafx_web_engine.wasm`,
   * `platform.wasm`, `font.ttf`, `font-mono.ttf`). Defaults to `/demos/zenafx/`.
   */
  @property({type: String, attribute: 'zenafx-base-url'})
  zenafxBaseUrl = '/demos/zenafx/';

  @state()
  private statusText: string | null = 'Loading ZenaFX runtime…';

  @state()
  private isError = false;

  @state()
  private backend: 'canvas2d' | 'webgpu' = 'canvas2d';

  #surface: ZenaFxSurfaceInstance | null = null;
  #engine: ZenaFxEngineInstance | null = null;
  #mountSeq = 0;
  #initialLoadDone = false;
  #hasWebGpu = typeof navigator !== 'undefined' && 'gpu' in navigator;

  #boundOnReload = () => {
    void this.reload();
  };

  get #normalizedBaseUrl(): URL {
    const base =
      typeof window !== 'undefined'
        ? window.location.href
        : 'http://localhost/';
    const url = new URL(this.zenafxBaseUrl, base);
    if (!url.pathname.endsWith('/')) {
      url.pathname += '/';
    }
    return url;
  }

  protected override onProjectConnected(project: ZenaProject) {
    project.addEventListener('reload-zenafx', this.#boundOnReload);
  }

  protected override onProjectDisconnected(project: ZenaProject) {
    project.removeEventListener('reload-zenafx', this.#boundOnReload);
  }

  protected override onProjectUpdate() {
    super.onProjectUpdate();
    this.#maybeInitialLoad();
  }

  override firstUpdated(changedProperties: PropertyValues) {
    super.firstUpdated(changedProperties);
    this.#maybeInitialLoad();
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.#mountSeq++;
    this.#disposeActive();
  }

  #disposeActive() {
    this.#surface?.dispose();
    this.#surface = null;
    this.#engine?.dispose();
    this.#engine = null;
  }

  #maybeInitialLoad() {
    if (this.#initialLoadDone || !this.isConnected) return;
    const project = this.projectElement;
    if (!project) return;
    if (project.status === 'ready' || project.status === 'error') {
      this.#initialLoadDone = true;
      void this.reload();
    }
  }

  #replaceCanvas(): HTMLCanvasElement | null {
    const stage = this.shadowRoot?.querySelector('.stage');
    if (!stage) return null;
    const existing = stage.querySelector('canvas');
    const fresh = document.createElement('canvas');
    if (existing) {
      existing.replaceWith(fresh);
    } else {
      stage.prepend(fresh);
    }
    return fresh;
  }

  /**
   * Compiles the project's entry ZenaFX source to a component and mounts it
   * on the preview canvas.
   */
  async reload(): Promise<void> {
    const project = this.projectElement;
    if (!project) return;
    const seq = ++this.#mountSeq;

    this.isError = false;
    this.statusText = 'Loading ZenaFX runtime…';

    try {
      const assetsPromise = loadZenaFxAssets(this.#normalizedBaseUrl);
      const compilePromise = project.compileComponent();
      const [assets, wasmBytes] = await Promise.all([
        assetsPromise,
        compilePromise,
      ]);
      if (seq !== this.#mountSeq || !this.isConnected) return;

      if (!wasmBytes) {
        const errors = project
          .getEffectiveDiagnostics()
          .filter((d) => d.severity === 'error');
        this.isError = true;
        this.statusText =
          errors.length > 0
            ? `Compile error: ${errors[0].message}`
            : 'Compilation failed — see Console for diagnostics.';
        return;
      }

      this.#disposeActive();
      const canvas = this.#replaceCanvas();
      if (!canvas) return;

      const engine = await assets.engineModule.instantiate();
      if (seq !== this.#mountSeq || !this.isConnected) {
        engine.dispose();
        return;
      }
      engine.registerFont(assets.fontBytes);
      engine.registerMonospaceFont(assets.monoFontBytes);

      const surface = await assets.runtime.ZenaFxCanvasSurface.create(
        canvas,
        engine,
        {backend: this.backend},
      );
      if (seq !== this.#mountSeq || !this.isConnected) {
        surface.dispose();
        engine.dispose();
        return;
      }

      this.#engine = engine;
      this.#surface = surface;
      this.backend = surface.backend;

      const stdoutDecoder = new TextDecoder();
      const stderrDecoder = new TextDecoder();

      await surface.loadComponent(wasmBytes, {
        onStdout: (chunk) => {
          const text = stdoutDecoder.decode(chunk, {stream: true});
          for (const line of text.split('\n')) {
            if (line.length > 0) {
              project.addConsoleLog('log', line);
            }
          }
        },
        onStderr: (chunk) => {
          const text = stderrDecoder.decode(chunk, {stream: true});
          for (const line of text.split('\n')) {
            if (line.length > 0) {
              project.addConsoleLog('error', line);
            }
          }
        },
        onTrap: (err) => {
          project.addConsoleLog(
            'error',
            `ZenaFX runtime error: ${err.message}`,
          );
        },
      });
      if (seq !== this.#mountSeq || !this.isConnected) return;

      this.isError = false;
      this.statusText = null;
    } catch (err) {
      if (seq !== this.#mountSeq) return;
      const message = err instanceof Error ? err.message : String(err);
      this.isError = true;
      this.statusText = `ZenaFX error: ${message}`;
      project.addConsoleLog('error', `ZenaFX error: ${message}`);
    }
  }

  #onBackendChange(e: Event) {
    const select = e.target as HTMLSelectElement;
    this.backend = select.value === 'webgpu' ? 'webgpu' : 'canvas2d';
    void this.reload();
  }

  override render() {
    return html`
      <div class="stage">
        <canvas></canvas>
        ${
          this.statusText
            ? html`
                <div class="overlay ${this.isError ? 'error' : ''}">
                  ${this.statusText}
                </div>
              `
            : nothing
        }
        ${
          this.#hasWebGpu
            ? html`
                <select
                  class="backend-toggle"
                  aria-label="ZenaFX renderer backend"
                  .value=${this.backend}
                  @change=${this.#onBackendChange}
                >
                  <option value="canvas2d">Canvas 2D</option>
                  <option value="webgpu">WebGPU</option>
                </select>
              `
            : nothing
        }
      </div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'zena-fx-preview': ZenaFxPreview;
  }
}
