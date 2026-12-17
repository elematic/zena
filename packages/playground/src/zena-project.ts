import {LitElement, html, css, type PropertyValues} from 'lit';
import {customElement, property, state} from 'lit/decorators.js';
import {compilerWasmUrl} from '@zena-lang/compiler';
import type {
  CompileStats,
  CompletionItem,
  ConsoleEntry,
  ConsoleLevel,
  Diagnostic,
  HoverInfo,
  OptLevel,
  PlaygroundStatus,
  ProjectManifest,
  SampleFile,
  WorkerRequest,
  WorkerResponse,
} from './types.js';
import type {
  HttpError,
  SerializedHttpRequest,
  SerializedHttpResponse,
  VirtualFile,
} from './preview-shared/service-worker-api.js';
import {unindent} from './util.js';

const CHECK_DEBOUNCE_MS = 250;

/**
 * Default WIT world used when compiling a ZenaFX playground that does not
 * provide its own `.wit` file.
 */
export const DEFAULT_ZENAFX_WIT = `package zenafx:playground@0.1.0;

world app {
  import zenafx:host/scene@0.1.0;
  import zenafx:host/style@0.1.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:cli/stdout@0.3.0;
  import wasi:cli/stderr@0.3.0;

  export zenafx:host/app@0.1.0;
}
`;

const extensionToMimeType = (filename: string): string | undefined => {
  const dotIndex = filename.lastIndexOf('.');
  const ext =
    dotIndex === -1 ? undefined : filename.slice(dotIndex + 1).toLowerCase();
  switch (ext) {
    case 'html':
      return 'text/html; charset=utf-8';
    case 'js':
    case 'mjs':
      return 'application/javascript; charset=utf-8';
    case 'css':
      return 'text/css; charset=utf-8';
    case 'json':
      return 'application/json; charset=utf-8';
    case 'wasm':
      return 'application/wasm';
    case 'svg':
      return 'image/svg+xml';
    case 'png':
      return 'image/png';
    case 'jpg':
    case 'jpeg':
      return 'image/jpeg';
    case 'gif':
      return 'image/gif';
    case 'webp':
      return 'image/webp';
    case 'ico':
      return 'image/vnd.microsoft.icon';
    case 'txt':
    case 'zena':
    case 'wit':
      return 'text/plain; charset=utf-8';
    default:
      return undefined;
  }
};

/**
 * Coordinates project files, compilation worker lifecycle, diagnostics, and
 * console execution output for Zena playground components.
 *
 * Can receive files via slotted `<script type="sample/zena">` tags, a
 * `project-src` URL, a `config` object, or a `files` object.
 *
 * ```html
 * <zena-project id="project">
 *   <script type="sample/zena" filename="main.zena">
 *     export let main = () => {
 *       console.log('Hello world!');
 *     };
 *   </script>
 * </zena-project>
 * ```
 */
@customElement('zena-project')
export class ZenaProject extends LitElement {
  static override styles = css`
    :host {
      display: none !important;
    }
    slot {
      display: none !important;
    }
  `;

  /** A document-relative URL to a project manifest JSON file. */
  @property({attribute: 'project-src'})
  get projectSrc(): string | undefined {
    return this._projectSrc;
  }
  set projectSrc(url: string | undefined) {
    this._projectSrc = url;
    if (url) {
      void this.#loadProjectFromSrc(url);
    }
  }
  private _projectSrc?: string;

  /** Project configuration / manifest. */
  @property({attribute: false})
  get config(): ProjectManifest | undefined {
    return {
      files: Object.fromEntries(
        this._files.map((file) => [
          file.name,
          {
            content: file.content,
            contentType: file.contentType,
            label: file.label,
            hidden: file.hidden,
            selected: file.selected,
          },
        ]),
      ),
    };
  }
  set config(cfg: ProjectManifest | undefined) {
    if (cfg?.files) {
      const sampleFiles: SampleFile[] = Object.entries(cfg.files).map(
        ([name, data]) => ({
          name,
          content: data.content ?? '',
          contentType: data.contentType,
          label: data.label,
          hidden: data.hidden,
          selected: data.selected,
        }),
      );
      this.setFiles(sampleFiles);
    }
  }

  /** Project files mapping or array. */
  @property({attribute: false})
  get files(): SampleFile[] {
    return this._files;
  }
  set files(val: SampleFile[] | Record<string, string> | undefined) {
    if (!val) {
      this.setFiles([]);
      return;
    }
    if (Array.isArray(val)) {
      this.setFiles(val);
    } else {
      const sampleFiles: SampleFile[] = Object.entries(val).map(
        ([name, content]) => ({
          name,
          content,
        }),
      );
      this.setFiles(sampleFiles);
    }
  }

  /** Where to load the compiler from. Defaults to `compiler.wasm`. */
  @property({type: String, attribute: 'wasm-url'})
  wasmUrl = compilerWasmUrl;

  /** Optimization level for compiling and running Zena code (`0`, `1`, or `2`). */
  @property({type: Number, attribute: 'opt-level'})
  optLevel: OptLevel = 1;

  /** Whether to suppress unused variable / never-mutated variable warnings. */
  @property({type: Boolean, attribute: 'allow-unused-variables'})
  allowUnusedVariables = false;

  /** Whether this project uses a web preview iframe instead of running `main()`. */
  @property({type: Boolean})
  preview = false;

  /** Whether preview `.wasm` builds compile as WebAssembly components (`target: 'component'`). */
  @property({type: Boolean})
  component = false;

  /** Optional WIT world name when the project's `.wit` file declares multiple worlds. */
  @property({type: String, attribute: 'world-name'})
  worldName = '';

  /** Whether this project compiles and renders a ZenaFX UI component. */
  @property({type: Boolean})
  zenafx = false;

  /** Whether this project compiles and runs a `zena:http` server component. */
  @property({type: Boolean})
  server = false;

  /** Base URL for ZenaFX runtime assets (`runtime.js`, engine Wasm, fonts, `zenafx-ui.json`). */
  @property({type: String, attribute: 'zenafx-base-url'})
  zenafxBaseUrl = '/demos/zenafx/';

  /** Current execution / compilation status. */
  @state()
  status: PlaygroundStatus = 'loading';

  /** Currently selected/active filename. */
  @state()
  activeFile = 'main.zena';

  /** Latest diagnostics from compiler. */
  @state()
  diagnostics: Diagnostic[] = [];

  /** Compile time and output size from the most recent successful compile. */
  @state()
  lastCompileStats?: CompileStats;

  /** Console log entries accumulated from runs. */
  @state()
  consoleLogs: ConsoleEntry[] = [];

  /** Active virtual HTTP server ports bound by this project's server/shell. */
  @state()
  activePorts: number[] = [];

  private _files: SampleFile[] = [];
  private _fileMap: Record<string, string> = {};
  private _isUserProvidedFiles = false;

  private worker?: Worker;
  private serverWorker?: Worker;
  private serverWorkFs?: {
    writeFileSync(p: string, b: Uint8Array | string): void;
    unlink(p: string): Promise<void>;
    rename(a: string, b: string): Promise<void>;
  };
  private serverHttpBridge?: {
    handleMessage(msg: unknown): boolean;
    dispose(): void;
  };
  private serverRunSeq = 0;
  private httpRegistry?: {
    ports(): number[];
    onChange(cb: (ports: number[]) => void): () => void;
    dispatch(
      port: number,
      req: SerializedHttpRequest,
    ): Promise<SerializedHttpResponse>;
    closeAll(): void;
  };
  private httpRegistryUnsub?: () => void;
  private httpRegistryPromise?: Promise<
    NonNullable<ZenaProject['httpRegistry']>
  >;
  private checkDebounceTimer?: ReturnType<typeof setTimeout>;
  private nextRequestId = 1;
  private mutationObserver?: MutationObserver;

  private pendingHovers = new Map<number, (hover: HoverInfo | null) => void>();
  private pendingCompletions = new Map<
    number,
    (items: CompletionItem[]) => void
  >();
  private pendingCompiles = new Map<
    number,
    (wasm: Uint8Array<ArrayBuffer> | null) => void
  >();
  private pendingFormats = new Map<number, (formatted: string) => void>();
  private compiledWasmCache = new Map<
    string,
    Promise<Uint8Array<ArrayBuffer> | null>
  >();
  private workerReadyDeferred = Promise.withResolvers<void>();
  private workerInitialized = false;
  #firstUpdateDone = false;
  #serverAutoStarted = false;
  #connected = false;

  override connectedCallback() {
    super.connectedCallback();
    this.#connected = true;
    this.#initMutationObserver();
  }

  override disconnectedCallback() {
    super.disconnectedCallback();
    this.#connected = false;
    this.mutationObserver?.disconnect();
    if (this.checkDebounceTimer) {
      clearTimeout(this.checkDebounceTimer);
    }
    this.stopServer();
    this.httpRegistryUnsub?.();
    this.httpRegistryUnsub = undefined;
    this.httpRegistry?.closeAll();
    this.worker?.terminate();
    this.worker = undefined;
    this.workerInitialized = false;
    this.workerReadyDeferred = Promise.withResolvers<void>();
    this.#serverAutoStarted = false;
  }

  override firstUpdated(_changedProperties: PropertyValues) {
    super.firstUpdated(_changedProperties);
    if (!this._isUserProvidedFiles && this._files.length === 0) {
      this.#parseScriptsFromDom();
    }
    this.#initWorker();
  }

  override updated(changedProperties: PropertyValues) {
    super.updated(changedProperties);
    if (
      changedProperties.has('optLevel') ||
      changedProperties.has('worldName')
    ) {
      this.compiledWasmCache.clear();
      this.lastCompileStats = undefined;
      this.#dispatchStatusChanged();
    }
    if (changedProperties.has('allowUnusedVariables')) {
      this.dispatchEvent(
        new CustomEvent('diagnostics-changed', {
          bubbles: true,
          composed: true,
          detail: {diagnostics: this.diagnostics},
        }),
      );
    }
    if (
      this.#firstUpdateDone &&
      this.workerInitialized &&
      (changedProperties.has('zenafx') ||
        changedProperties.has('server') ||
        changedProperties.has('component') ||
        changedProperties.has('zenafxBaseUrl'))
    ) {
      this.stopServer();
      this.#serverAutoStarted = false;
      this.worker?.terminate();
      this.worker = undefined;
      this.compiledWasmCache.clear();
      this.status = 'loading';
      this.#dispatchStatusChanged();
      this.#initWorker();
    }
    this.#firstUpdateDone = true;
  }

  private setFiles(files: SampleFile[], preserveActive = true) {
    this._isUserProvidedFiles = true;
    this._files = [...files];
    this._fileMap = Object.fromEntries(
      this._files.map((file) => [file.name, file.content]),
    );
    this.compiledWasmCache.clear();
    this.lastCompileStats = undefined;

    if (this._files.length > 0) {
      const selectedFile = this._files.find((f) => f.selected)?.name;
      if (selectedFile) {
        this.activeFile = selectedFile;
      } else if (
        !preserveActive ||
        this._fileMap[this.activeFile] === undefined
      ) {
        this.activeFile = this._files[0].name;
      }
    } else {
      this.activeFile = 'main.zena';
    }

    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );

    this.scheduleCheck(0, false);
    if (
      this.server &&
      this.workerInitialized &&
      !this.#serverAutoStarted &&
      !this.serverWorker &&
      this._files.some((f) => f.name.endsWith('.zena') && f.content.trim())
    ) {
      void this.startServer();
    }
  }

  async #loadProjectFromSrc(url: string) {
    try {
      const res = await fetch(url);
      if (!res.ok) {
        throw new Error(`Failed to load project manifest: ${res.statusText}`);
      }
      const manifest = (await res.json()) as ProjectManifest;
      this.config = manifest;
    } catch (err) {
      this.status = 'error';
      this.#addLog(
        'error',
        `Error loading project config from ${url}: ${
          err instanceof Error ? err.message : String(err)
        }`,
      );
    }
  }

  #initMutationObserver() {
    this.mutationObserver = new MutationObserver(() => {
      if (!this._isUserProvidedFiles) {
        this.#parseScriptsFromDom();
      }
    });
    this.mutationObserver.observe(this, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
    });
  }

  #onSlotChange = () => {
    if (!this._isUserProvidedFiles) {
      this.#parseScriptsFromDom();
    }
  };

  #parseScriptsFromDom() {
    const slot = this.shadowRoot?.querySelector('slot');
    const assigned = slot
      ? (slot.assignedNodes({flatten: true}) as HTMLElement[])
      : [];
    const assignedScripts = assigned.filter(
      (n): n is HTMLScriptElement =>
        n.nodeType === Node.ELEMENT_NODE &&
        n.tagName === 'SCRIPT' &&
        (n.getAttribute('type') ?? '').startsWith('sample/'),
    );
    const directScripts = Array.from(
      this.querySelectorAll<HTMLScriptElement>('script[type^="sample/"]'),
    );
    const host = (this.getRootNode() as ShadowRoot)?.host;
    const hostScripts = host
      ? Array.from(
          host.querySelectorAll<HTMLScriptElement>('script[type^="sample/"]'),
        )
      : [];
    const scripts =
      assignedScripts.length > 0
        ? assignedScripts
        : directScripts.length > 0
          ? directScripts
          : hostScripts;

    if (scripts.length === 0) {
      if (this._files.length === 0) {
        this._files = [{name: 'main.zena', content: ''}];
        this._fileMap = {'main.zena': ''};
        this.activeFile = 'main.zena';
        this.dispatchEvent(
          new CustomEvent('files-changed', {
            bubbles: true,
            composed: true,
            detail: {files: this._files, activeFile: this.activeFile},
          }),
        );
      }
      return;
    }

    const parsedFiles: SampleFile[] = [];
    let explicitSelected: string | undefined;

    for (let i = 0; i < scripts.length; i++) {
      const script = scripts[i];
      const type = script.getAttribute('type') ?? '';
      let filename = script.getAttribute('filename') ?? '';
      const label = script.getAttribute('label') ?? undefined;
      const hidden = script.hasAttribute('hidden');
      const selected = script.hasAttribute('selected');
      const preserveWhitespace = script.hasAttribute('preserve-whitespace');

      if (!filename) {
        if (type === 'sample/html') {
          filename = 'index.html';
        } else if (type === 'sample/js' || type === 'sample/javascript') {
          filename = 'index.js';
        } else if (type === 'sample/css') {
          filename = 'style.css';
        } else if (scripts.length === 1) {
          filename = 'main.zena';
        } else if (type === 'sample/zena') {
          filename = i === 0 ? 'main.zena' : `module_${i}.zena`;
        } else if (type === 'sample/json') {
          filename = 'config.json';
        } else if (type === 'sample/wit') {
          filename = 'world.wit';
        } else {
          filename = `file_${i}`;
        }
      }

      let rawContent = (script.textContent ?? '')
        .replace(/<\\\/script>/gi, '</script>')
        .replace(/&lt;\\?\/script(?:>|&gt;)/gi, '</script>');
      const content = preserveWhitespace ? rawContent : unindent(rawContent);

      if (selected) {
        explicitSelected = filename;
      }

      parsedFiles.push({
        name: filename,
        content,
        contentType: type.replace(/^sample\//, ''),
        label,
        hidden,
        selected,
      });
    }

    this._files = parsedFiles;
    this._fileMap = Object.fromEntries(
      this._files.map((file) => [file.name, file.content]),
    );
    this.compiledWasmCache.clear();
    this.lastCompileStats = undefined;

    if (explicitSelected) {
      this.activeFile = explicitSelected;
    } else if (this._fileMap['main.zena'] !== undefined) {
      this.activeFile = 'main.zena';
    } else {
      const firstZena = this._files.find((f) => f.name.endsWith('.zena'));
      if (firstZena) {
        this.activeFile = firstZena.name;
      } else if (this._files.length > 0) {
        this.activeFile = this._files[0].name;
      }
    }

    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );

    this.scheduleCheck(0, false);
    if (
      this.server &&
      this.workerInitialized &&
      !this.#serverAutoStarted &&
      !this.serverWorker &&
      this._files.some((f) => f.name.endsWith('.zena') && f.content.trim())
    ) {
      void this.startServer();
    }
  }

  #normalizedZenafxBaseUrl(): URL {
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

  #initWorker() {
    if (this.workerInitialized) {
      this.workerReadyDeferred = Promise.withResolvers<void>();
    }
    this.workerInitialized = true;
    if (typeof Worker === 'undefined') {
      return;
    }
    try {
      this.worker = new Worker(
        new URL('./worker/compiler-worker.js', import.meta.url),
        {type: 'module'},
      );

      this.worker.onmessage = (e: MessageEvent<WorkerResponse>) =>
        this.handleWorkerResponse(e.data);

      this.worker.onerror = (err) => {
        this.status = 'error';
        this.#addLog('error', `Worker error: ${err.message}`);
        this.#dispatchStatusChanged();
      };

      const initRequest: WorkerRequest = {
        type: 'init',
        wasmUrl: this.wasmUrl,
      };
      if (this.zenafx) {
        initRequest.target = 'component';
        initRequest.workspaceRoot = '/workspace';
        initRequest.extraFilesUrl = new URL(
          'zenafx-ui.json',
          this.#normalizedZenafxBaseUrl(),
        ).href;
      } else if (this.server) {
        initRequest.target = 'zena-component';
      } else if (this.component || this.getWitSource() !== undefined) {
        initRequest.target = 'component';
      }
      this.worker.postMessage(initRequest);
    } catch (err) {
      this.status = 'error';
      this.#addLog(
        'error',
        `Failed to start the compiler worker: ${
          err instanceof Error ? err.message : String(err)
        }`,
      );
      this.#dispatchStatusChanged();
    }
  }

  private handleWorkerResponse(res: WorkerResponse) {
    switch (res.type) {
      case 'ready':
        this.status = 'ready';
        this.workerReadyDeferred.resolve();
        this.#dispatchStatusChanged();
        this.scheduleCheck(0, false);
        if (this.server && !this.#serverAutoStarted && !this.serverWorker) {
          void this.startServer();
        }
        break;
      case 'diagnostics':
        this.status = res.diagnostics.some((d) => d.severity === 'error')
          ? 'error'
          : 'ready';
        this.diagnostics = res.diagnostics;
        this.#dispatchStatusChanged();
        this.dispatchEvent(
          new CustomEvent('diagnostics-changed', {
            bubbles: true,
            composed: true,
            detail: {diagnostics: this.diagnostics},
          }),
        );
        break;
      case 'console':
        this.#addLog(res.level, res.message);
        break;
      case 'hover':
        this.pendingHovers.get(res.id)?.(res.hover);
        this.pendingHovers.delete(res.id);
        break;
      case 'completions':
        this.pendingCompletions.get(res.id)?.(res.completions);
        this.pendingCompletions.delete(res.id);
        break;
      case 'compile':
        this.status = res.diagnostics.some((d) => d.severity === 'error')
          ? 'error'
          : 'ready';
        this.diagnostics = res.diagnostics;
        if (res.compileStats) {
          this.lastCompileStats = res.compileStats;
        }
        this.#dispatchStatusChanged();
        this.dispatchEvent(
          new CustomEvent('diagnostics-changed', {
            bubbles: true,
            composed: true,
            detail: {diagnostics: this.diagnostics},
          }),
        );
        this.pendingCompiles.get(res.id)?.(res.wasm);
        this.pendingCompiles.delete(res.id);
        break;
      case 'compile-stats':
        this.lastCompileStats = res.stats;
        this.#dispatchStatusChanged();
        break;
      case 'format':
        this.pendingFormats.get(res.id)?.(res.formatted);
        this.pendingFormats.delete(res.id);
        break;
      case 'error':
        if (res.id !== undefined && this.pendingCompiles.has(res.id)) {
          this.pendingCompiles.get(res.id)?.(null);
          this.pendingCompiles.delete(res.id);
        }
        if (res.id !== undefined && this.pendingFormats.has(res.id)) {
          this.pendingFormats.get(res.id)?.('');
          this.pendingFormats.delete(res.id);
        }
        this.status = 'error';
        this.#addLog('error', res.message);
        this.#dispatchStatusChanged();
        break;
    }
  }

  #dispatchStatusChanged() {
    this.dispatchEvent(
      new CustomEvent('status-changed', {
        bubbles: true,
        composed: true,
        detail: {status: this.status},
      }),
    );
  }

  #addLog(level: ConsoleLevel, message: string) {
    this.addConsoleLog(level, message);
  }

  /** Appends an entry to the project console log. */
  addConsoleLog(level: ConsoleLevel, message: string) {
    const entry: ConsoleEntry = {
      id: Date.now() + Math.random(),
      level,
      message,
    };
    this.consoleLogs = [...this.consoleLogs, entry];
    this.dispatchEvent(
      new CustomEvent('console-changed', {
        bubbles: true,
        composed: true,
        detail: {consoleLogs: this.consoleLogs, entry},
      }),
    );
  }

  /** Clears all accumulated console logs. */
  clearConsole() {
    this.consoleLogs = [];
    this.dispatchEvent(
      new CustomEvent('console-changed', {
        bubbles: true,
        composed: true,
        detail: {consoleLogs: this.consoleLogs},
      }),
    );
  }

  /** Returns all project files as a filename-to-content map. */
  getAllFiles(): Record<string, string> {
    return {...this._fileMap};
  }

  #isIgnoredUnusedWarning(d: Diagnostic, filename?: string): boolean {
    if (d.severity !== 'warning') return false;
    if (
      !d.message.includes('is never read') &&
      !d.message.includes('is declared as mutable but never written to')
    ) {
      return false;
    }
    if (this.allowUnusedVariables) return true;
    const targetFile = filename ?? d.file;
    if (!targetFile) return false;
    const cleanFile = targetFile.replace(/^\.\//, '').replace(/^\//, '');
    const fileContent =
      this._fileMap[targetFile] ?? this._fileMap[cleanFile] ?? '';
    return (
      fileContent.includes('// @allow-unused') ||
      fileContent.includes('// @allow-unused-variables') ||
      fileContent.includes('// @no-unused-warnings')
    );
  }

  /** Returns project diagnostics after applying unused-variable suppression rules. */
  getEffectiveDiagnostics(): Diagnostic[] {
    return this.diagnostics.filter((d) => !this.#isIgnoredUnusedWarning(d));
  }

  /** Returns diagnostics that apply to a specific filename. */
  getFileDiagnostics(filename: string): Diagnostic[] {
    return this.diagnostics.filter((d) => {
      if (!d.file) return false;
      const matchesFile =
        d.file === filename ||
        d.file === `./${filename}` ||
        d.file.replace(/^\.\//, '') === filename.replace(/^\.\//, '') ||
        d.file.endsWith(`/${filename}`);
      if (!matchesFile) return false;
      if (this.#isIgnoredUnusedWarning(d, filename)) return false;

      return true;
    });
  }

  /** Updates the content of a project file. */
  setFileContent(filename: string, content: string) {
    this._fileMap[filename] = content;
    this.compiledWasmCache.clear();
    if (this.serverWorkFs) {
      const clean = filename.replace(/^\.?\//, '');
      if (clean) {
        try {
          this.serverWorkFs.writeFileSync(`/work/${clean}`, content);
        } catch {
          // Best-effort live VFS sync.
        }
      }
    }
    const fileIndex = this._files.findIndex((f) => f.name === filename);
    if (fileIndex >= 0) {
      this._files[fileIndex] = {...this._files[fileIndex], content};
    } else {
      this._files.push({name: filename, content});
    }

    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );

    if (
      this.preview ||
      filename.endsWith('.zena') ||
      filename.endsWith('.wit') ||
      !/\.[a-z0-9]+$/i.test(filename)
    ) {
      this.scheduleCheck(CHECK_DEBOUNCE_MS, false);
    }
  }

  /** Selects a file tab as the currently active file. */
  selectFile(filename: string) {
    if (this.activeFile === filename) return;
    this.activeFile = filename;
    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );
  }

  /** Creates and selects a new file. */
  addFile(filename?: string, content = '// New file\n'): string {
    let candidate = filename;
    if (!candidate) {
      const baseName = 'module';
      candidate = `${baseName}.zena`;
      let counter = 1;
      while (this._fileMap[candidate] !== undefined) {
        candidate = `${baseName}_${counter}.zena`;
        counter++;
      }
    }

    this._files.push({name: candidate, content});
    this._fileMap[candidate] = content;
    this.compiledWasmCache.clear();
    if (this.serverWorkFs) {
      const clean = candidate.replace(/^\.?\//, '');
      if (clean) {
        try {
          this.serverWorkFs.writeFileSync(`/work/${clean}`, content);
        } catch {
          // Best-effort live VFS sync.
        }
      }
    }
    this.activeFile = candidate;

    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );

    this.scheduleCheck(0, false);
    return candidate;
  }

  /** Renames a project file. */
  renameFile(oldFilename: string, newFilename: string): boolean {
    if (!newFilename || oldFilename === newFilename) return false;
    if (this._fileMap[newFilename] !== undefined) return false;

    const content = this._fileMap[oldFilename] ?? '';
    const nextFiles = this._files.map((f) =>
      f.name === oldFilename ? {...f, name: newFilename} : f,
    );

    delete this._fileMap[oldFilename];
    this._fileMap[newFilename] = content;
    this._files = nextFiles;
    this.compiledWasmCache.clear();
    if (this.serverWorkFs) {
      const oldClean = oldFilename.replace(/^\.?\//, '');
      const newClean = newFilename.replace(/^\.?\//, '');
      if (oldClean && newClean) {
        void this.serverWorkFs
          .rename(`/work/${oldClean}`, `/work/${newClean}`)
          .catch(() => {});
      }
    }

    if (this.activeFile === oldFilename) {
      this.activeFile = newFilename;
    }

    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );

    this.scheduleCheck(0, false);
    return true;
  }

  /** Deletes a project file. */
  deleteFile(filename: string): boolean {
    if (this._files.length <= 1) return false;
    if (this._fileMap[filename] === undefined) return false;

    this._files = this._files.filter((f) => f.name !== filename);
    delete this._fileMap[filename];
    this.compiledWasmCache.clear();
    if (this.serverWorkFs) {
      const clean = filename.replace(/^\.?\//, '');
      if (clean) {
        void this.serverWorkFs.unlink(`/work/${clean}`).catch(() => {});
      }
    }

    if (this.activeFile === filename) {
      this.activeFile = this._files[0]?.name ?? 'main.zena';
    }

    this.dispatchEvent(
      new CustomEvent('files-changed', {
        bubbles: true,
        composed: true,
        detail: {files: this._files, activeFile: this.activeFile},
      }),
    );

    this.scheduleCheck(0, false);
    return true;
  }

  private getEntryFile(): string | undefined {
    if (this._fileMap['main.zena'] !== undefined) return 'main.zena';
    if (this._fileMap['main'] !== undefined) return 'main';
    const firstZena = this._files.find((f) => f.name.endsWith('.zena'));
    return firstZena?.name;
  }

  /**
   * Resolves the entry `.html` file for preview mode:
   * returns the single `.html` file if there is only one, or `index.html` if
   * there are multiple `.html` files.
   */
  getPreviewHtmlFile(): string | undefined {
    const htmlFiles = this._files.filter((f) => f.name.endsWith('.html'));
    if (htmlFiles.length === 0) return undefined;
    if (htmlFiles.length === 1) return htmlFiles[0].name;
    const indexHtml = htmlFiles.find((f) => f.name === 'index.html');
    return indexHtml ? indexHtml.name : htmlFiles[0].name;
  }

  /** Schedules a compiler type-check after debounce delay. */
  scheduleCheck(delayMs = CHECK_DEBOUNCE_MS, shouldRun = false) {
    if (this.checkDebounceTimer) {
      clearTimeout(this.checkDebounceTimer);
    }
    this.checkDebounceTimer = setTimeout(() => {
      this.#triggerCheck(shouldRun);
    }, delayMs);
  }

  #triggerCheck(shouldRun = false) {
    if (!this.worker || this.status === 'loading') return;

    const files = this.getAllFiles();
    const entryPath = this.getEntryFile();
    if (!entryPath) {
      this.status = 'ready';
      this.diagnostics = [];
      this.#dispatchStatusChanged();
      return;
    }
    const entrySource = files[entryPath] ?? '';

    this.status = 'checking';
    this.#dispatchStatusChanged();

    this.worker.postMessage({
      type: 'check',
      id: this.nextRequestId++,
      path: entryPath,
      source: entrySource,
      files,
      run: shouldRun,
      optLevel: this.optLevel,
    } satisfies WorkerRequest);
  }

  /** Returns the entry `.zena` filename for this project. */
  getEntryFilename(): string | undefined {
    return this.getEntryFile();
  }

  /**
   * Returns the project's combined `.wit` source (with any file declaring a
   * `world` first, followed by library `.wit` files such as `web.wit`), or
   * {@link DEFAULT_ZENAFX_WIT} when in ZenaFX mode.
   */
  getWitSource(): string | undefined {
    const witFiles = this._files.filter((f) => f.name.endsWith('.wit'));
    if (witFiles.length === 1) return witFiles[0].content;
    if (witFiles.length > 1) {
      const hasWorld = (content: string) =>
        /(?:^|\n)\s*world\s+/m.test(content);
      const worlds = witFiles.filter((f) => hasWorld(f.content));
      const libs = witFiles.filter((f) => !hasWorld(f.content));
      return (
        [...worlds, ...libs].map((f) => f.content.trimEnd()).join('\n\n') + '\n'
      );
    }
    return this.zenafx ? DEFAULT_ZENAFX_WIT : undefined;
  }

  /**
   * Compiles a `.zena` file to a WebAssembly component (`component` or
   * `zena-component`), optionally against a WIT world.
   */
  async compileComponent(
    filename?: string,
    options?: {target?: string; witSource?: string; worldName?: string},
  ): Promise<Uint8Array<ArrayBuffer> | null> {
    const entry = filename ?? this.getEntryFile();
    if (!entry) return null;
    const target =
      options?.target ??
      (this.zenafx || this.component || this.getWitSource() !== undefined
        ? 'component'
        : 'zena-component');
    const witSource =
      options?.witSource ??
      (this.zenafx || this.component ? this.getWitSource() : undefined);
    const worldName =
      options?.worldName ??
      (this.worldName || (witSource && this.zenafx ? 'app' : undefined));
    const cacheKey = `${target}::${worldName ?? ''}::O${this.optLevel}::${entry}`;
    const cached = this.compiledWasmCache.get(cacheKey);
    if (cached !== undefined) {
      return cached;
    }
    const promise = (async () => {
      await this.workerReadyDeferred.promise;
      if (!this.worker) return null;
      const files = this.getAllFiles();
      const source = files[entry];
      if (source === undefined) return null;

      const id = this.nextRequestId++;
      return new Promise<Uint8Array<ArrayBuffer> | null>((resolve) => {
        this.pendingCompiles.set(id, resolve);
        this.worker!.postMessage({
          type: 'compile',
          id,
          path: entry,
          source,
          files,
          target,
          witSource,
          worldName,
          optLevel: this.optLevel,
        } satisfies WorkerRequest);
      });
    })();
    this.compiledWasmCache.set(cacheKey, promise);
    return promise;
  }

  /**
   * Compiles a `.zena` file in the project to a WebAssembly binary (`Uint8Array`).
   */
  async compileFile(filename: string): Promise<Uint8Array<ArrayBuffer> | null> {
    const cacheKey = `O${this.optLevel}::${filename}`;
    const cached = this.compiledWasmCache.get(cacheKey);
    if (cached !== undefined) {
      return cached;
    }
    const promise = (async () => {
      await this.workerReadyDeferred.promise;
      if (!this.worker) return null;
      const files = this.getAllFiles();
      const source = files[filename];
      if (source === undefined) return null;

      const id = this.nextRequestId++;
      return new Promise<Uint8Array<ArrayBuffer> | null>((resolve) => {
        this.pendingCompiles.set(id, resolve);
        this.worker!.postMessage({
          type: 'compile',
          id,
          path: filename,
          source,
          files,
          optLevel: this.optLevel,
        } satisfies WorkerRequest);
      });
    })();
    this.compiledWasmCache.set(cacheKey, promise);
    return promise;
  }

  /**
   * Serves a project file (or compiles `foo.zena` when `foo.wasm` is requested)
   * for `<zena-preview>`'s Service Worker `FileAPI`.
   */
  async getFile(filename: string): Promise<VirtualFile | HttpError> {
    let cleanName = filename;
    while (cleanName.startsWith('./')) {
      cleanName = cleanName.slice(2);
    }
    if (cleanName.startsWith('/')) {
      cleanName = cleanName.slice(1);
    }

    const directContent = this._fileMap[cleanName];
    if (directContent !== undefined) {
      return {
        name: cleanName,
        content: directContent,
        contentType: extensionToMimeType(cleanName),
      };
    }

    if (cleanName.endsWith('.wasm')) {
      const zenaName = cleanName.slice(0, -'.wasm'.length) + '.zena';
      if (this._fileMap[zenaName] !== undefined) {
        const witSource = this.getWitSource();
        const wasm =
          this.component || witSource !== undefined
            ? await this.compileComponent(zenaName, {
                target: 'component',
                witSource,
                worldName: this.worldName,
              })
            : await this.compileFile(zenaName);
        if (wasm !== null) {
          return {
            name: cleanName,
            content: wasm,
            contentType: 'application/wasm',
          };
        }
        const errors = this.diagnostics
          .filter((d) => d.severity === 'error')
          .map((d) => `${d.file}:${d.line}:${d.column}: ${d.message}`)
          .join('\n');
        const msg = errors || `Failed to compile ${zenaName}`;
        this.#addLog('error', msg);
        return {
          status: 500,
          body: msg,
        };
      }
    }

    return {
      status: 404,
      body: `Not found: ${cleanName}`,
    };
  }

  /**
   * Lazily loads `{zenafxBaseUrl}runtime.js` and returns the shared
   * `HttpServerRegistry` for this project (shared across server runs and shell).
   */
  async ensureHttpRegistry() {
    if (this.httpRegistry) return this.httpRegistry;
    if (this.httpRegistryPromise) return this.httpRegistryPromise;
    this.httpRegistryPromise = (async () => {
      const runtimeUrl = new URL('runtime.js', this.#normalizedZenafxBaseUrl())
        .href;
      const runtime = (await import(/* @vite-ignore */ runtimeUrl)) as {
        HttpServerRegistry: new () => NonNullable<ZenaProject['httpRegistry']>;
      };
      const registry = new runtime.HttpServerRegistry();
      this.httpRegistry = registry;
      this.httpRegistryUnsub = registry.onChange((ports) => {
        this.activePorts = [...ports];
        this.dispatchEvent(
          new CustomEvent('ports-changed', {
            bubbles: true,
            composed: true,
            detail: {ports: this.activePorts},
          }),
        );
      });
      return registry;
    })();
    return this.httpRegistryPromise;
  }

  /**
   * Dispatches an incoming HTTP request from the preview Service Worker to the
   * virtual server bound on `port`.
   */
  async handleHttpRequest(
    port: number,
    request: SerializedHttpRequest,
  ): Promise<SerializedHttpResponse> {
    if (!this.httpRegistry) {
      return {
        status: 502,
        headers: [['content-type', 'text/plain; charset=utf-8']],
        body: new TextEncoder().encode(`No server listening on port ${port}\n`),
      };
    }
    return this.httpRegistry.dispatch(port, request);
  }

  /** Stops any currently running server component worker. */
  stopServer() {
    this.serverRunSeq++;
    this.serverHttpBridge?.dispose();
    this.serverHttpBridge = undefined;
    this.serverWorker?.terminate();
    this.serverWorker = undefined;
    this.serverWorkFs = undefined;
  }

  /**
   * Compiles the entry `.zena` file to `zena-component` and starts it in a
   * `cli-worker.js` worker bridged to the project's `HttpServerRegistry`.
   */
  async startServer(): Promise<void> {
    const seq = ++this.serverRunSeq;
    this.serverHttpBridge?.dispose();
    this.serverHttpBridge = undefined;
    this.serverWorker?.terminate();
    this.serverWorker = undefined;
    this.serverWorkFs = undefined;

    if (this.#connected && (!this.hasUpdated || this.isUpdatePending)) {
      await this.updateComplete;
      if (seq !== this.serverRunSeq || !this.isConnected) return;
    }

    const entry = this.getEntryFile();
    const entrySource = entry ? (this._fileMap[entry] ?? '') : '';
    if (!entry || entrySource.trim().length === 0) {
      return;
    }
    this.#serverAutoStarted = true;

    const wasmBytes = await this.compileComponent(entry, {
      target: 'zena-component',
    });
    if (seq !== this.serverRunSeq || !this.isConnected) return;
    if (!wasmBytes) {
      const errors = this.diagnostics
        .filter((d) => d.severity === 'error')
        .map((d) => `${d.file}:${d.line}:${d.column}: ${d.message}`)
        .join('\n');
      this.#addLog('error', errors || 'Server failed to compile.');
      return;
    }

    const baseUrl = this.#normalizedZenafxBaseUrl();
    const runtimeUrl = new URL('runtime.js', baseUrl).href;
    const workerUrl = new URL('cli-worker.js', baseUrl).href;

    const [runtime, registry] = await Promise.all([
      import(/* @vite-ignore */ runtimeUrl) as Promise<{
        MemoryFileSystem: new (initial?: Record<string, string>) => {
          writeFileSync(p: string, b: Uint8Array | string): void;
          stat(p: string): Promise<unknown>;
          readDir(p: string): Promise<unknown>;
          readFile(p: string): Promise<Uint8Array>;
          writeFile(p: string, b: Uint8Array): Promise<void>;
          writeAt(p: string, o: number, b: Uint8Array): Promise<void>;
          setSize(p: string, s: number): Promise<void>;
          mkdir(p: string): Promise<void>;
          unlink(p: string): Promise<void>;
          rmdir(p: string): Promise<void>;
          rename(a: string, b: string): Promise<void>;
        };
        createWorkerHttpBridge: (
          w: Worker,
          r: unknown,
        ) => {handleMessage(msg: unknown): boolean; dispose(): void};
      }>,
      this.ensureHttpRegistry(),
    ]);
    if (seq !== this.serverRunSeq || !this.isConnected) return;

    const initialFiles: Record<string, string> = {};
    for (const [name, content] of Object.entries(this.getAllFiles())) {
      const clean = name.replace(/^\.?\//, '');
      initialFiles[`/work/${clean}`] = content;
    }
    const workFs = new runtime.MemoryFileSystem(initialFiles);

    const worker = new Worker(workerUrl, {type: 'module'});
    const bridge = runtime.createWorkerHttpBridge(worker, registry);
    this.serverWorker = worker;
    this.serverWorkFs = workFs;
    this.serverHttpBridge = bridge;

    const stdoutDecoder = new TextDecoder();
    const stderrDecoder = new TextDecoder();

    worker.onmessage = async (ev: MessageEvent) => {
      if (seq !== this.serverRunSeq) return;
      const msg = ev.data;
      if (!msg || typeof msg !== 'object') return;
      if (bridge.handleMessage(msg)) return;

      if (msg.type === 'vfs-req') {
        try {
          let value: unknown = null;
          switch (msg.op) {
            case 'stat':
              value = await workFs.stat(msg.args[0]);
              break;
            case 'readDir':
              value = await workFs.readDir(msg.args[0]);
              break;
            case 'readFile':
              value = await workFs.readFile(msg.args[0]);
              break;
            case 'writeFile':
              await workFs.writeFile(msg.args[0], msg.args[1]);
              break;
            case 'writeAt':
              await workFs.writeAt(msg.args[0], msg.args[1], msg.args[2]);
              break;
            case 'setSize':
              await workFs.setSize(msg.args[0], msg.args[1]);
              break;
            case 'mkdir':
              await workFs.mkdir(msg.args[0]);
              break;
            case 'unlink':
              await workFs.unlink(msg.args[0]);
              break;
            case 'rmdir':
              await workFs.rmdir(msg.args[0]);
              break;
            case 'rename':
              await workFs.rename(msg.args[0], msg.args[1]);
              break;
          }
          worker.postMessage({
            type: 'vfs-res',
            reqId: msg.reqId,
            ok: true,
            value,
          });
        } catch (err: any) {
          worker.postMessage({
            type: 'vfs-res',
            reqId: msg.reqId,
            ok: false,
            code: typeof err?.code === 'number' ? err.code : 29,
            message: err instanceof Error ? err.message : String(err),
          });
        }
        return;
      }

      if (msg.type === 'stdout') {
        const text = stdoutDecoder.decode(msg.bytes, {stream: true});
        for (const line of text.split('\n')) {
          if (line.length > 0) this.#addLog('log', line);
        }
      } else if (msg.type === 'stderr') {
        const text = stderrDecoder.decode(msg.bytes, {stream: true});
        for (const line of text.split('\n')) {
          if (line.length > 0) this.#addLog('error', line);
        }
      } else if (msg.type === 'done') {
        bridge.dispose();
        if (this.serverWorker === worker) {
          this.serverWorker = undefined;
          this.serverHttpBridge = undefined;
        }
        if (
          msg.result?.outcome === 'trapped' ||
          msg.result?.outcome === 'failed'
        ) {
          this.#addLog(
            'error',
            `Server stopped (${msg.result.outcome}): ${msg.result.message || 'unknown error'}`,
          );
        }
      }
    };

    worker.onerror = (err) => {
      if (seq !== this.serverRunSeq) return;
      this.#addLog('error', `Server worker error: ${err.message}`);
    };

    worker.postMessage({
      type: 'start',
      wasmBytes,
      options: {
        args: ['server'],
        env: [['PWD', '/work']],
        mounts: [
          {
            mountIndex: 0,
            guestPath: '.',
            rootPath: '/work',
            readOnly: false,
          },
          {
            mountIndex: 1,
            guestPath: '/work',
            rootPath: '/work',
            readOnly: false,
          },
        ],
        allowHttp: true,
      },
    });
  }

  /** Compiles and runs the current source (or reloads the preview / ZenaFX / server). */
  run() {
    if (this.zenafx) {
      this.dispatchEvent(
        new CustomEvent('reload-zenafx', {
          bubbles: true,
          composed: true,
        }),
      );
      return;
    }
    if (this.server) {
      void this.startServer();
      this.dispatchEvent(
        new CustomEvent('reload-server', {
          bubbles: true,
          composed: true,
        }),
      );
      return;
    }
    if (this.preview) {
      this.scheduleCheck(0, false);
      this.dispatchEvent(
        new CustomEvent('reload-preview', {
          bubbles: true,
          composed: true,
        }),
      );
      return;
    }
    this.scheduleCheck(0, true);
  }

  /** Alias for run(). */
  runProgram() {
    this.run();
  }

  /**
   * Formats a `.zena` file in the project and updates its content if changed.
   * Defaults to the currently active file.
   */
  async formatFile(filename = this.activeFile): Promise<string | null> {
    const isZena =
      filename.endsWith('.zena') || !/\.[a-z0-9]+$/i.test(filename);
    if (!isZena) return null;

    const source = this._fileMap[filename];
    if (source === undefined) return null;

    if (!this.worker) return null;
    await this.workerReadyDeferred.promise;
    if (!this.worker) return null;

    const id = this.nextRequestId++;
    const formatted = await new Promise<string>((resolve) => {
      this.pendingFormats.set(id, resolve);
      this.worker!.postMessage({
        type: 'format',
        id,
        source,
      } satisfies WorkerRequest);
    });

    if (
      formatted &&
      formatted !== source &&
      this._fileMap[filename] === source
    ) {
      this.setFileContent(filename, formatted);
    }
    return formatted || source;
  }

  /** Type information at a byte offset — what the hover tooltip shows. */
  queryHover(offset: number, filename?: string): Promise<HoverInfo | null> {
    if (!this.worker || this.status === 'loading') {
      return Promise.resolve(null);
    }
    const id = this.nextRequestId++;
    const path = filename ?? this.activeFile;
    return new Promise((resolve) => {
      this.pendingHovers.set(id, resolve);
      this.worker!.postMessage({
        type: 'hover',
        id,
        path,
        offset,
        files: this.getAllFiles(),
      } satisfies WorkerRequest);
    });
  }

  /** Completion proposals at a byte offset in `source`. */
  queryCompletions(
    source: string,
    offset: number,
    filename?: string,
  ): Promise<CompletionItem[]> {
    if (!this.worker || this.status === 'loading') {
      return Promise.resolve([]);
    }
    const id = this.nextRequestId++;
    const path = filename ?? this.activeFile;
    return new Promise((resolve) => {
      this.pendingCompletions.set(id, resolve);
      this.worker!.postMessage({
        type: 'completions',
        id,
        path,
        source,
        offset,
        files: this.getAllFiles(),
      } satisfies WorkerRequest);
    });
  }

  override render() {
    return html`<slot @slotchange=${this.#onSlotChange}></slot>`;
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'zena-project': ZenaProject;
  }
}
