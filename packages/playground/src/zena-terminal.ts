import {html, css, nothing, type PropertyValues} from 'lit';
import {customElement, property, state} from 'lit/decorators.js';
import {PlaygroundConnectedElement} from './connected-element.js';
import type {ZenaProject} from './zena-project.js';
import STDLIB_FILES from './stdlib-data.json' with {type: 'json'};

interface ZenaFxEngineInstance {
  registerFont(bytes: Uint8Array): void;
  registerMonospaceFont(bytes: Uint8Array): void;
  dispose(): void;
}

interface ZenaFxEngineModule {
  instantiate(): Promise<ZenaFxEngineInstance>;
}

interface MemoryFsInstance {
  writeFile(path: string, data: Uint8Array | string): void;
  readFile(path: string): Uint8Array;
  unlink(path: string): void;
  listFileEntries(): Array<{path: string; size: number}>;
  onChange(listener: () => void): () => void;
}

interface ZenaFxSurfaceInstance {
  loadComponent(
    bytes: Uint8Array,
    options?: Record<string, unknown>,
  ): Promise<void>;
  dispose(): void;
}

interface ZenaFxShellRuntime {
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
  MemoryFileSystem: new (
    initial?: Record<string, string | Uint8Array>,
  ) => MemoryFsInstance;
  encodeLazyWasmStub(name: string): Uint8Array;
}

interface ShellAssetBundle {
  runtime: ZenaFxShellRuntime;
  engineModule: ZenaFxEngineModule;
  fontBytes: Uint8Array;
  monoFontBytes: Uint8Array;
  shellBytes: Uint8Array;
}

const shellAssetCache = new Map<string, Promise<ShellAssetBundle>>();
const lazyBinCache = new Map<string, Promise<Uint8Array>>();
const textDecoder = new TextDecoder('utf-8', {fatal: true});

const LAZY_BIN_TOOLS = ['prompts', 'changes', 'zenadoc', 'zebra'] as const;

/**
 * Syncs project editor files into `/work/` on a `MemoryFileSystem`, returning
 * whether any file changed.
 */
export function syncProjectFilesToWorkFs(
  files: Record<string, string>,
  workFs: Pick<MemoryFsInstance, 'writeFile' | 'readFile' | 'listFileEntries'>,
): boolean {
  let changed = false;
  const encoder = new TextEncoder();
  for (const [name, content] of Object.entries(files)) {
    const clean = name.replace(/^\.?\//, '');
    if (!clean) continue;
    const guestPath = `/work/${clean}`;
    const nextBytes = encoder.encode(content);
    let same = false;
    try {
      const existing = workFs.readFile(guestPath);
      if (existing.byteLength === nextBytes.byteLength) {
        same = true;
        for (let i = 0; i < existing.byteLength; i++) {
          if (existing[i] !== nextBytes[i]) {
            same = false;
            break;
          }
        }
      }
    } catch {
      same = false;
    }
    if (!same) {
      workFs.writeFile(guestPath, nextBytes);
      changed = true;
    }
  }
  return changed;
}

/**
 * Computes text file updates from `/work/` back to `<zena-project>`, skipping
 * binary artifacts (such as compiled `.wasm` files).
 */
export function collectWorkFsTextChanges(
  workFs: Pick<MemoryFsInstance, 'readFile' | 'listFileEntries'>,
  currentProjectFiles: Record<string, string>,
): Array<{name: string; content: string}> {
  const updates: Array<{name: string; content: string}> = [];
  for (const entry of workFs.listFileEntries()) {
    if (!entry.path.startsWith('/work/')) continue;
    const rel = entry.path.slice('/work/'.length);
    if (!rel || rel.endsWith('.wasm') || rel.includes('/.')) continue;
    if (entry.size > 512 * 1024) continue;
    try {
      const bytes = workFs.readFile(entry.path);
      const text = textDecoder.decode(bytes);
      if (currentProjectFiles[rel] !== text) {
        updates.push({name: rel, content: text});
      }
    } catch {
      // Skip non-UTF-8 binary files.
    }
  }
  return updates;
}

async function loadShellAssets(
  zenafxBase: URL,
  shellBase: URL,
): Promise<ShellAssetBundle> {
  const key = `${zenafxBase.href}::${shellBase.href}`;
  const cached = shellAssetCache.get(key);
  if (cached) return cached;

  const promise = (async () => {
    const runtimeUrl = new URL('runtime.js', zenafxBase).href;
    const [runtime, engineRes, platformRes, fontRes, monoFontRes, shellRes] =
      await Promise.all([
        import(/* @vite-ignore */ runtimeUrl) as Promise<ZenaFxShellRuntime>,
        fetch(new URL('zenafx_web_engine.wasm', zenafxBase)),
        fetch(new URL('platform.wasm', zenafxBase)),
        fetch(new URL('font.ttf', zenafxBase)),
        fetch(new URL('font-mono.ttf', zenafxBase)),
        fetch(new URL('shell.wasm', shellBase)),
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
    if (!shellRes.ok) {
      throw new Error(`Failed to fetch shell.wasm (${shellRes.status})`);
    }
    const [engineBuf, platformBuf, fontBuf, monoFontBuf, shellBuf] =
      await Promise.all([
        engineRes.arrayBuffer(),
        platformRes.arrayBuffer(),
        fontRes.arrayBuffer(),
        monoFontRes.arrayBuffer(),
        shellRes.arrayBuffer(),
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
      shellBytes: new Uint8Array(shellBuf),
    };
  })();

  promise.catch(() => {
    shellAssetCache.delete(key);
  });
  shellAssetCache.set(key, promise);
  return promise;
}

function fetchLazyBin(shellBase: URL, name: string): Promise<Uint8Array> {
  const url = new URL(`bin/${name}.wasm`, shellBase).href;
  const cached = lazyBinCache.get(url);
  if (cached) return cached;
  const promise = fetch(url).then(async (res) => {
    if (!res.ok) {
      throw new Error(`Failed to fetch ${name}.wasm (${res.status})`);
    }
    return new Uint8Array(await res.arrayBuffer());
  });
  promise.catch(() => {
    lazyBinCache.delete(url);
  });
  lazyBinCache.set(url, promise);
  return promise;
}

/**
 * Lazy-loaded interactive ZenaFX shell element for `<zena-playground terminal>`.
 *
 * Mounts `<zena-project>`'s files live at `/work`, reuses bundled `STDLIB_FILES`
 * at `/stdlib`, lazily fetches `/bin/*.wasm` tools on first invocation, and
 * shares `HttpServerRegistry` with `<zena-preview>`.
 */
@customElement('zena-terminal')
export class ZenaTerminal extends PlaygroundConnectedElement {
  static override styles = css`
    :host {
      position: relative;
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      box-sizing: border-box;
      background: #0e1017;
      overflow: hidden;
    }

    .stage {
      position: relative;
      flex: 1;
      width: 100%;
      min-height: 0;
      overflow: hidden;
      background: #0e1017;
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
      background: rgba(14, 16, 23, 0.85);
      color: #e2e8f0;
      font-family: var(
        --rad-font-family-sans,
        system-ui,
        -apple-system,
        sans-serif
      );
      font-size: 0.85rem;
      pointer-events: none;
    }

    .overlay.error {
      background: rgba(69, 10, 10, 0.88);
      color: #fecaca;
    }
  `;

  /** Base URL for ZenaFX runtime assets (`runtime.js`, engine Wasm, fonts). */
  @property({type: String, attribute: 'zenafx-base-url'})
  zenafxBaseUrl = '/demos/zenafx/';

  /** Base URL for `shell.wasm` and lazy `/bin/*.wasm` tools. */
  @property({type: String, attribute: 'shell-base-url'})
  shellBaseUrl = '/demos/shell/';

  /**
   * When false, `<zena-terminal>` defers fetching and booting `shell.wasm`
   * until activated (for example when the user selects the Terminal tab).
   */
  @property({type: Boolean})
  active = false;

  @state()
  private statusText: string | null = 'Loading ZenaFX shell…';

  @state()
  private isError = false;

  #booted = false;
  #bootSeq = 0;
  #surface: ZenaFxSurfaceInstance | null = null;
  #engine: ZenaFxEngineInstance | null = null;
  #workFs: MemoryFsInstance | null = null;
  #workFsUnsub?: () => void;
  #syncingFromProject = false;
  #syncingFromShell = false;

  #boundOnFilesChanged = () => {
    if (this.#syncingFromShell || !this.#workFs || !this.projectElement) return;
    this.#syncingFromProject = true;
    try {
      syncProjectFilesToWorkFs(this.projectElement.getAllFiles(), this.#workFs);
    } finally {
      this.#syncingFromProject = false;
    }
  };

  get #normalizedZenafxBase(): URL {
    const base =
      typeof window !== 'undefined'
        ? window.location.href
        : 'http://localhost/';
    const url = new URL(this.zenafxBaseUrl, base);
    if (!url.pathname.endsWith('/')) url.pathname += '/';
    return url;
  }

  get #normalizedShellBase(): URL {
    const base =
      typeof window !== 'undefined'
        ? window.location.href
        : 'http://localhost/';
    const url = new URL(this.shellBaseUrl, base);
    if (!url.pathname.endsWith('/')) url.pathname += '/';
    return url;
  }

  protected override onProjectConnected(project: ZenaProject) {
    project.addEventListener('files-changed', this.#boundOnFilesChanged);
  }

  protected override onProjectDisconnected(project: ZenaProject) {
    project.removeEventListener('files-changed', this.#boundOnFilesChanged);
  }

  override updated(changedProperties: PropertyValues) {
    super.updated(changedProperties);
    if (this.active && !this.#booted && this.isConnected) {
      void this.#boot();
    }
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.#bootSeq++;
    this.#dispose();
  }

  #dispose() {
    this.#workFsUnsub?.();
    this.#workFsUnsub = undefined;
    this.#workFs = null;
    this.#surface?.dispose();
    this.#surface = null;
    this.#engine?.dispose();
    this.#engine = null;
    this.#booted = false;
  }

  async #boot(): Promise<void> {
    if (this.#booted) return;
    this.#booted = true;
    const seq = ++this.#bootSeq;
    this.isError = false;
    this.statusText = 'Loading ZenaFX shell…';

    try {
      const zenafxBase = this.#normalizedZenafxBase;
      const shellBase = this.#normalizedShellBase;
      const assets = await loadShellAssets(zenafxBase, shellBase);
      if (seq !== this.#bootSeq || !this.isConnected) return;

      const stage = this.shadowRoot?.querySelector('.stage');
      if (!stage) return;
      const existing = stage.querySelector('canvas');
      const canvas = document.createElement('canvas');
      if (existing) {
        existing.replaceWith(canvas);
      } else {
        stage.prepend(canvas);
      }

      const engine = await assets.engineModule.instantiate();
      if (seq !== this.#bootSeq || !this.isConnected) {
        engine.dispose();
        return;
      }
      engine.registerFont(assets.fontBytes);
      engine.registerMonospaceFont(assets.monoFontBytes);

      const surface = await assets.runtime.ZenaFxCanvasSurface.create(
        canvas,
        engine,
        {backend: 'canvas2d'},
      );
      if (seq !== this.#bootSeq || !this.isConnected) {
        surface.dispose();
        engine.dispose();
        return;
      }

      const project = this.projectElement;
      const initialWork: Record<string, string> = {};
      if (project) {
        for (const [name, content] of Object.entries(project.getAllFiles())) {
          const clean = name.replace(/^\.?\//, '');
          if (clean) initialWork[`/work/${clean}`] = content;
        }
      }
      const workFs = new assets.runtime.MemoryFileSystem(initialWork);
      this.#workFs = workFs;
      this.#workFsUnsub = workFs.onChange(() => {
        if (this.#syncingFromProject || !this.projectElement) return;
        const updates = collectWorkFsTextChanges(
          workFs,
          this.projectElement.getAllFiles(),
        );
        if (updates.length === 0) return;
        this.#syncingFromShell = true;
        try {
          for (const u of updates) {
            this.projectElement.setFileContent(u.name, u.content);
          }
        } finally {
          this.#syncingFromShell = false;
        }
      });

      const hostBinFiles: Record<string, Uint8Array> = {};
      for (const tool of LAZY_BIN_TOOLS) {
        hostBinFiles[`/host-bin/${tool}.wasm`] =
          assets.runtime.encodeLazyWasmStub(tool);
      }
      const hostBinFs = new assets.runtime.MemoryFileSystem(hostBinFiles);
      const hostCliFs = new assets.runtime.MemoryFileSystem({
        '/host-cli/zena.wasm': assets.runtime.encodeLazyWasmStub('zena'),
      });
      const stdlibFs = new assets.runtime.MemoryFileSystem(
        STDLIB_FILES as Record<string, string>,
      );

      const httpRegistry = project
        ? await project.ensureHttpRegistry()
        : undefined;
      if (seq !== this.#bootSeq || !this.isConnected) {
        surface.dispose();
        engine.dispose();
        return;
      }

      this.#engine = engine;
      this.#surface = surface;

      const workerUrl = new URL('cli-worker.js', zenafxBase).href;

      await surface.loadComponent(assets.shellBytes, {
        allowWasm: true,
        httpRegistry,
        lazyBinaryLoader: (name: string) => fetchLazyBin(shellBase, name),
        workerFactory: () => new Worker(workerUrl, {type: 'module'}),
        mounts: [
          {
            guestPath: '/work',
            rootPath: '/work',
            backend: workFs,
            readOnly: false,
          },
          {
            guestPath: '/host-bin',
            rootPath: '/host-bin',
            backend: hostBinFs,
            readOnly: true,
          },
          {
            guestPath: '/host-cli',
            rootPath: '/host-cli',
            backend: hostCliFs,
            readOnly: true,
          },
          {
            guestPath: '/stdlib',
            rootPath: '/stdlib',
            backend: stdlibFs,
            readOnly: true,
          },
        ],
      });
      if (seq !== this.#bootSeq || !this.isConnected) return;

      this.isError = false;
      this.statusText = null;
    } catch (err) {
      if (seq !== this.#bootSeq) return;
      this.#booted = false;
      const msg = err instanceof Error ? err.message : String(err);
      this.isError = true;
      this.statusText = `Shell error: ${msg}`;
      this.projectElement?.addConsoleLog('error', `Shell error: ${msg}`);
    }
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
      </div>
    `;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'zena-terminal': ZenaTerminal;
  }
}
