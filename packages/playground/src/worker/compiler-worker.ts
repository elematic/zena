/**
 * The playground's compiler worker.
 *
 * Owns one `lsp.wasm` instance, answers checks and editor queries against it,
 * and instantiates the programs it compiles so their output can be streamed
 * back to the console pane. Everything here is a thin adapter over
 * `@zena-lang/language-service`; the Wasm poking lives there.
 */

import {createStringReader, instantiate, run} from '@zena-lang/runtime';
import {
  createCompiler,
  createVirtualDirReader,
  createVirtualFileReader,
  type ZenaCompiler,
} from '@zena-lang/compiler';
import stdlibFiles from '../stdlib-data.json' with {type: 'json'};
import type {
  ConsoleLevel,
  OptLevel,
  WorkerRequest,
  WorkerResponse,
  InitRequest,
  CheckRequest,
  HoverRequest,
  CompletionsRequest,
  CompileRequest,
  FormatRequest,
} from '../types.js';

/**
 * The worker global, typed for the protocol this worker speaks.
 *
 * A module-scoped declaration, so the file type checks against the DOM lib
 * without the whole WebWorker lib and its conflicting globals.
 */
declare const self: {
  postMessage(message: WorkerResponse): void;
  onmessage: ((event: MessageEvent<WorkerRequest>) => void) | null;
};

const STDLIB_FILES: Record<string, string> = stdlibFiles;

let service: ZenaCompiler | undefined;

const post = (message: WorkerResponse) => self.postMessage(message);

const sendLog = (level: ConsoleLevel, message: string) =>
  post({type: 'console', level, message});

const errorMessage = (err: unknown): string => {
  if (err instanceof Error) return err.message;
  if (typeof err === 'object' && err !== null && 'message' in err) {
    return String((err as any).message);
  }
  if (
    typeof WebAssembly !== 'undefined' &&
    'Exception' in WebAssembly &&
    err instanceof (WebAssembly as any).Exception
  ) {
    return 'WebAssembly execution exception';
  }
  return String(err);
};

async function init(request: InitRequest): Promise<void> {
  if (!request.wasmBytes && !request.wasmUrl) {
    post({type: 'error', message: 'init needs either wasmBytes or wasmUrl.'});
    return;
  }

  try {
    let virtualFiles: Record<string, string> = STDLIB_FILES;
    if (request.extraFilesUrl || request.extraFiles) {
      virtualFiles = {...STDLIB_FILES};
      if (request.extraFilesUrl) {
        const res = await fetch(request.extraFilesUrl);
        if (!res.ok) {
          throw new Error(
            `Failed to fetch ${request.extraFilesUrl}: ${res.status} ${res.statusText}`,
          );
        }
        const loaded = (await res.json()) as Record<string, string>;
        Object.assign(virtualFiles, loaded);
      }
      if (request.extraFiles) {
        Object.assign(virtualFiles, request.extraFiles);
      }
    }

    service = await createCompiler({
      wasm: request.wasmBytes ?? request.wasmUrl!,
      readFile: createVirtualFileReader(virtualFiles),
      listDir: createVirtualDirReader(virtualFiles),
      stdlibUrl: null,
      target: request.target,
      workspaceRoot: request.workspaceRoot,
      console: {
        log: (message) => sendLog('log', message),
        warn: (message) => sendLog('warn', message),
        error: (message) => sendLog('error', message),
        info: (message) => sendLog('info', message),
      },
    });
    post({type: 'ready'});
  } catch (err) {
    post({
      type: 'error',
      message: `Failed to load the Zena compiler: ${errorMessage(err)}`,
    });
  }
}

let serviceQueue: Promise<void> = Promise.resolve();

/**
 * Runs a request against the service, reporting a missing one as an
 * error. Operations are serialized in FIFO order so concurrent `check` and
 * `compile` requests never re-enter the same `compiler.wasm` instance.
 */
function withService(
  id: number,
  run: (service: ZenaCompiler) => Promise<void>,
): Promise<void> {
  const next = serviceQueue.then(async () => {
    if (!service) {
      post({
        type: 'error',
        id,
        message: 'The compiler is not initialized yet.',
      });
      return;
    }
    try {
      await run(service);
    } catch (err) {
      post({type: 'error', id, message: errorMessage(err)});
    }
  });
  serviceQueue = next.catch(() => {});
  return next;
}

const openDocPaths = new Set<string>();

const isCompilerDoc = (path: string): boolean =>
  path.endsWith('.zena') ||
  path.endsWith('.wit') ||
  !/\.[a-z0-9]+$/i.test(path);

function syncFiles(
  service: ZenaCompiler,
  files?: Record<string, string>,
): void {
  if (files) {
    const entries = Object.entries(files).filter(([path]) =>
      isCompilerDoc(path),
    );
    const currentKeys = new Set(entries.map(([path]) => path));
    for (const oldPath of openDocPaths) {
      if (!currentKeys.has(oldPath)) {
        service.closeDocument(oldPath);
        openDocPaths.delete(oldPath);
      }
    }
    for (const [path, source] of entries) {
      service.openDocument(path, source);
      openDocPaths.add(path);
    }
  }
}

const isStdlibOrSyntheticFile = (file?: string): boolean =>
  Boolean(
    file?.startsWith('zena:') ||
    file?.startsWith('wit:') ||
    file?.startsWith('/stdlib/'),
  );

function check(request: CheckRequest): void {
  void withService(request.id, async (service) => {
    syncFiles(service, request.files);
    const all = await service.check(request.path, request.source);

    // A check reports on every module it reached, not just this document,
    // and a diagnostic from an imported module carries *that* module's
    // line numbers. Placing one in the editor would pin it to whatever
    // line of this document happened to be closest — so only the ones
    // that belong here become markers, and an error somewhere else goes
    // to the console pane, where it can say which file it came from.
    // stdlib (zena:*) and synthetic WIT binding warnings are excluded.
    const filtered = all.filter(
      (d) => !isStdlibOrSyntheticFile(d.file) || d.severity === 'error',
    );
    post({type: 'diagnostics', id: request.id, diagnostics: filtered});

    // Gated on *all* errors: an error in an imported module fails the
    // compile too, however far from this document it is.
    if (request.run && !all.some((d) => d.severity === 'error')) {
      void runProgram(
        service,
        request.path,
        request.source,
        request.files,
        request.optLevel,
      );
    }
  });
}

function hover(request: HoverRequest): void {
  void withService(request.id, async (service) => {
    syncFiles(service, request.files);
    try {
      post({
        type: 'hover',
        id: request.id,
        hover: await service.hover(request.path, request.offset),
      });
    } catch {
      post({type: 'hover', id: request.id, hover: null});
    }
  });
}

function completions(request: CompletionsRequest): void {
  void withService(request.id, async (service) => {
    syncFiles(service, request.files);
    try {
      post({
        type: 'completions',
        id: request.id,
        completions: await service.completions(
          request.path,
          request.offset,
          request.source,
        ),
      });
    } catch {
      post({type: 'completions', id: request.id, completions: []});
    }
  });
}

function compile(request: CompileRequest): void {
  void withService(request.id, async (service) => {
    syncFiles(service, request.files);
    const all = await service.check(request.path, request.source);
    const filtered = all.filter(
      (d) => !isStdlibOrSyntheticFile(d.file) || d.severity === 'error',
    );
    const hasErrors = all.some((d) => d.severity === 'error');
    const isComponent =
      request.target === 'component' || request.target === 'zena-component';
    const optLevel: OptLevel = request.optLevel ?? 1;
    const start = performance.now();
    const wasm = hasErrors
      ? null
      : isComponent
        ? await service.compileToComponent(request.path, request.source, {
            target: request.target,
            witSource: request.witSource,
            worldName: request.worldName,
            optLevel,
          })
        : await service.compileToWasm(request.path, request.source, {
            target: request.target,
            optLevel,
          });
    const compileTimeMs = performance.now() - start;
    post({
      type: 'compile',
      id: request.id,
      wasm,
      diagnostics: filtered,
      compileStats: wasm
        ? {optLevel, compileTimeMs, wasmBytes: wasm.byteLength}
        : undefined,
    });
  });
}

function format(request: FormatRequest): void {
  withService(request.id, async (service) => {
    try {
      post({
        type: 'format',
        id: request.id,
        formatted: service.format(request.source),
      });
    } catch {
      post({
        type: 'format',
        id: request.id,
        formatted: request.source,
      });
    }
  });
}

/**
 * Compiles a document and runs its `main()`, with `console.*` wired to the
 * playground's console pane.
 *
 * The program is a second, independent Wasm instance, and it needs its own
 * string reader: the strings it logs live in its heap, not the compiler's.
 *
 * The runtime's `instantiate` supplies the imports a host-target module
 * expects — `env`, `console`, `time`, and the host-async completion
 * plumbing behind them — and only `console`'s string methods are
 * overridden here, to reach the pane instead of the worker's own console.
 * `run` then drives the program to completion: an async `main` returns
 * before its timers have fired, so its value (and its later output)
 * arrives only once nothing is outstanding.
 */
async function runProgram(
  service: ZenaCompiler,
  path: string,
  source: string,
  files?: Record<string, string>,
  optLevel: OptLevel = 1,
): Promise<void> {
  const start = performance.now();
  const bytes = await service.compileToWasm(path, source, {optLevel});
  const compileTimeMs = performance.now() - start;
  if (!bytes) {
    sendLog('error', 'The program failed to compile.');
    return;
  }
  post({
    type: 'compile-stats',
    stats: {optLevel, compileTimeMs, wasmBytes: bytes.byteLength},
  });

  let programExports: WebAssembly.Exports | undefined;
  let readString: ((strRef: unknown, length: number) => string) | undefined;
  const logToPane =
    (level: ConsoleLevel) => (strRef: unknown, length: number) => {
      if (!programExports) {
        return;
      }
      readString ??= createStringReader(programExports);
      sendLog(level, readString(strRef, length));
    };

  try {
    const result = await instantiate(bytes, {
      files,
      console: {
        log_string: logToPane('log'),
        error_string: logToPane('error'),
        warn_string: logToPane('warn'),
        info_string: logToPane('info'),
        debug_string: logToPane('log'),
      },
    });
    const instance = 'instance' in result ? result.instance : result;
    programExports = instance.exports;

    if (typeof instance.exports.main !== 'function') {
      sendLog(
        'info',
        `Compiled, but there is nothing to run — export a \`main\` (exports: ${
          Object.keys(instance.exports).join(', ') || 'none'
        }).`,
      );
      return;
    }

    const value = await run(instance);
    if (value !== undefined && value !== null && typeof value !== 'object') {
      sendLog('info', `main() returned ${value}`);
    }
  } catch (err) {
    sendLog('error', `Program error: ${errorMessage(err)}`);
  }
}

self.onmessage = (event: MessageEvent<WorkerRequest>) => {
  const request = event.data;
  switch (request.type) {
    case 'init':
      void init(request);
      break;
    case 'check':
      check(request);
      break;
    case 'hover':
      hover(request);
      break;
    case 'completions':
      completions(request);
      break;
    case 'compile':
      compile(request);
      break;
    case 'format':
      format(request);
      break;
  }
};
