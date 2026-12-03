import {describe, test} from 'node:test';
import assert from 'node:assert/strict';
import {dirname, relative, resolve} from 'node:path';
import {fileURLToPath} from 'node:url';
import {
  createCompiler,
  createVirtualDirReader,
  createVirtualFileReader,
} from '@zena-lang/compiler';
import {
  injectPreviewBridge,
  parsePreviewAddress,
  parseScopedRequestUrl,
  rewriteRootRelativeHtml,
  rewriteRootRelativeLocation,
} from '../lib/service-worker/port-routing.js';
import {ZenaProject} from '../lib/zena-project.js';
import STDLIB_FILES from '../src/stdlib-data.json' with {type: 'json'};

const __dirname = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(__dirname, '../../..');

describe('Service Worker virtual port routing', () => {
  const scope = 'https://sandbox.zena-lang.dev/sandbox/';

  test('parses static file URLs without a port suffix', () => {
    const parsed = parseScopedRequestUrl(
      `${scope}12345-170000/dir/app.js?v=1`,
      scope,
    );
    assert.deepStrictEqual(parsed, {
      sessionId: '12345-170000',
      port: undefined,
      filePath: 'dir/app.js',
      pathWithQuery: '/dir/app.js?v=1',
    });
  });

  test('parses virtual port URLs preserving query strings', () => {
    const parsed = parseScopedRequestUrl(
      `${scope}12345-170000--3000/users?page=2&sort=asc#top`,
      scope,
    );
    assert.deepStrictEqual(parsed, {
      sessionId: '12345-170000',
      port: 3000,
      filePath: 'users',
      pathWithQuery: '/users?page=2&sort=asc',
    });
  });

  test('parses virtual port root URLs with or without trailing slash', () => {
    const a = parseScopedRequestUrl(`${scope}abc-1--8080/`, scope);
    assert.equal(a.sessionId, 'abc-1');
    assert.equal(a.port, 8080);
    assert.equal(a.pathWithQuery, '/');

    const b = parseScopedRequestUrl(`${scope}abc-1--8080`, scope);
    assert.equal(b.sessionId, 'abc-1');
    assert.equal(b.port, 8080);
    assert.equal(b.pathWithQuery, '/');
  });

  test('rewrites root-relative Location headers only when needed', () => {
    const prefix = '/sandbox/abc-1--3000';
    assert.equal(
      rewriteRootRelativeLocation('/login?next=%2F', prefix),
      '/sandbox/abc-1--3000/login?next=%2F',
    );
    assert.equal(
      rewriteRootRelativeLocation('/sandbox/abc-1--3000/already', prefix),
      '/sandbox/abc-1--3000/already',
    );
    assert.equal(
      rewriteRootRelativeLocation('https://zena-lang.dev/docs', prefix),
      'https://zena-lang.dev/docs',
    );
    assert.equal(
      rewriteRootRelativeLocation('//cdn.example.com/a.js', prefix),
      '//cdn.example.com/a.js',
    );
  });

  test('rewrites root-relative href, src, and action attributes in HTML', () => {
    const prefix = '/sandbox/abc-1--3000';
    const input =
      '<a href="/about">About</a><img src="/logo.svg"><form action="/submit"></form><a href="https://example.com">Ext</a><script src="//cdn.example.com/x.js"></script>';
    const output = rewriteRootRelativeHtml(input, prefix);
    assert.ok(output.includes('href="/sandbox/abc-1--3000/about"'));
    assert.ok(output.includes('src="/sandbox/abc-1--3000/logo.svg"'));
    assert.ok(output.includes('action="/sandbox/abc-1--3000/submit"'));
    assert.ok(output.includes('href="https://example.com"'));
    assert.ok(output.includes('src="//cdn.example.com/x.js"'));
  });

  test('injectPreviewBridge inserts navigation and fetch rewrite bridge into HTML', () => {
    const html = '<html><head><title>Hi</title></head><body>OK</body></html>';
    const out = injectPreviewBridge(
      html,
      'abc-1',
      3000,
      '/sandbox/abc-1--3000',
    );
    assert.ok(out.includes('zena-preview-navigate'));
    assert.ok(out.includes('zena-preview-console'));
    assert.ok(out.includes('/sandbox/abc-1--3000'));
  });
});

describe('parsePreviewAddress', () => {
  test('parses paths, host:port URLs, and :port shorthands', () => {
    assert.deepStrictEqual(parsePreviewAddress('/users?page=2', 3000, [3000]), {
      port: 3000,
      path: '/users?page=2',
    });
    assert.deepStrictEqual(parsePreviewAddress('about', 3000, [3000]), {
      port: 3000,
      path: '/about',
    });
    assert.deepStrictEqual(
      parsePreviewAddress('http://localhost:8080/api/info', 3000, [3000, 8080]),
      {port: 8080, path: '/api/info'},
    );
    assert.deepStrictEqual(parsePreviewAddress(':8080/health', 3000, [3000]), {
      port: 8080,
      path: '/health',
    });
  });
});

describe('Playground server compilation end-to-end', () => {
  test('compiles a zena:http server from bundled STDLIB_FILES and serves HTTP requests', async () => {
    const stdlib = STDLIB_FILES as Record<string, string>;
    const compiler = await createCompiler({
      target: 'zena-component',
      stdlibUrl: null,
      readFile: createVirtualFileReader(stdlib),
      listDir: createVirtualDirReader(stdlib),
    });

    const source = `
import { App, Router } from 'zena:http';

export async function main(): Future<void> {
  let app = new App();
  let router = new Router();
  router.get('/ping', async (req, res, next, params) => {
    res.setHeader('content-type', 'application/json');
    res.body = '{"ok":true}';
  });
  app.use(router.routes());
  let server = await app.listen(3000 as u16);
  await server.done;
}
`;

    const bytes = await compiler.compileToComponent('main.zena', source, {
      target: 'zena-component',
    });
    assert.ok(bytes, 'expected compiled server component bytes');

    const runtimeUrl = new URL(
      relative(
        __dirname,
        resolve(repoRoot, 'packages/zenafx-web/src/index.js'),
      ),
      import.meta.url,
    ).href;
    const runtime = (await import(runtimeUrl)) as {
      HttpServerRegistry: new () => any;
      WasiCliRunner: new (opts: any) => any;
    };

    const registry = new runtime.HttpServerRegistry();
    const portReady = new Promise<number>((resolvePort) => {
      const unsub = registry.onChange((ports: number[]) => {
        if (ports.length > 0) {
          unsub();
          resolvePort(ports[0]);
        }
      });
    });

    const runner = new runtime.WasiCliRunner({httpRegistry: registry});
    const runPromise = runner.run(bytes);
    try {
      const port = await portReady;
      assert.equal(port, 3000);
      const res = await registry.dispatch(port, {
        method: 'GET',
        pathWithQuery: '/ping',
      });
      assert.equal(res.status, 200);
      assert.equal(new TextDecoder().decode(res.body), '{"ok":true}');
    } finally {
      runner.stop();
      await runPromise;
    }
  });

  test('startServer does not log an error before project scripts are loaded', async () => {
    const project = new ZenaProject();
    Object.defineProperty(project, 'isConnected', {
      value: true,
      configurable: true,
    });
    project.server = true;
    await project.startServer();
    assert.deepStrictEqual(project.consoleLogs, []);

    project.files = {'main.zena': '   \n'};
    await project.startServer();
    assert.deepStrictEqual(project.consoleLogs, []);
  });

  test('compileComponent called before firstUpdated resolves once worker becomes ready', async () => {
    const originalWorker = (globalThis as any).Worker;
    const posted: any[] = [];
    let workerInstance: any;
    class FakeWorker {
      onmessage: ((e: {data: any}) => void) | null = null;
      onerror: ((e: any) => void) | null = null;
      constructor() {
        workerInstance = this;
      }
      postMessage(msg: any) {
        posted.push(msg);
        if (msg.type === 'init') {
          queueMicrotask(() => this.onmessage?.({data: {type: 'ready'}}));
        } else if (msg.type === 'compile') {
          queueMicrotask(() =>
            this.onmessage?.({
              data: {
                type: 'compile',
                id: msg.id,
                wasm: new Uint8Array([0, 97, 115, 109]),
                diagnostics: [],
              },
            }),
          );
        }
      }
      terminate() {}
    }
    (globalThis as any).Worker = FakeWorker;
    try {
      const project = new ZenaProject();
      project.server = true;
      project.files = {'main.zena': 'export let main = () => {};'};

      // Start compiling BEFORE firstUpdated() runs #initWorker()
      const compilePromise = project.compileComponent('main.zena', {
        target: 'zena-component',
      });
      // Now simulate firstUpdated() initializing the worker
      project.firstUpdated(new Map());

      const wasm = await compilePromise;
      assert.ok(workerInstance, 'expected worker to be created');
      assert.deepStrictEqual(wasm, new Uint8Array([0, 97, 115, 109]));
      assert.ok(
        posted.some(
          (m) => m.type === 'compile' && m.target === 'zena-component',
        ),
      );
    } finally {
      (globalThis as any).Worker = originalWorker;
    }
  });

  test('serves files from /work over worker vfs-req RPC and picks up live edits', async () => {
    const stdlib = STDLIB_FILES as Record<string, string>;
    const compiler = await createCompiler({
      target: 'zena-component',
      stdlibUrl: null,
      readFile: createVirtualFileReader(stdlib),
      listDir: createVirtualDirReader(stdlib),
    });

    const source = `
import { App, Router } from 'zena:http';
import { readFile } from 'zena:fs';

export async function main(): Future<void> {
  let app = new App();
  let router = new Router();
  router.get('/styles.css', async (_req, res) => {
    res.setHeader('content-type', 'text/css; charset=utf-8');
    res.body = await readFile('styles.css');
  });
  app.use(router.routes());
  let server = await app.listen(3000 as u16);
  await server.done;
}
`;
    const bytes = await compiler.compileToComponent('main.zena', source, {
      target: 'zena-component',
    });
    assert.ok(bytes);

    const runtimeUrl = new URL(
      relative(
        __dirname,
        resolve(repoRoot, 'packages/zenafx-web/src/index.js'),
      ),
      import.meta.url,
    ).href;
    const workerUrl = new URL(
      relative(
        __dirname,
        resolve(repoRoot, 'packages/zenafx-web/src/cli-worker.js'),
      ),
      import.meta.url,
    ).href;
    const [runtime, workerMod] = await Promise.all([
      import(runtimeUrl) as Promise<{
        HttpServerRegistry: new () => any;
        MemoryFileSystem: new (initial?: Record<string, string>) => any;
        createWorkerHttpBridge: (port: any, registry: any) => any;
      }>,
      import(workerUrl) as Promise<{attachCliWorkerPort: (port: any) => void}>,
    ]);

    const channel = new MessageChannel();
    workerMod.attachCliWorkerPort(channel.port2);
    const hostPort = channel.port1;

    const registry = new runtime.HttpServerRegistry();
    const workFs = new runtime.MemoryFileSystem({
      '/work/styles.css': 'body { color: #111; }',
    });
    const bridge = runtime.createWorkerHttpBridge(hostPort, registry);

    const portReady = new Promise<number>((resolvePort) => {
      const unsub = registry.onChange((ports: number[]) => {
        if (ports.length > 0) {
          unsub();
          resolvePort(ports[0]);
        }
      });
    });

    hostPort.onmessage = async (ev: MessageEvent) => {
      const msg = ev.data;
      if (!msg || typeof msg !== 'object') return;
      if (bridge.handleMessage(msg)) return;
      if (msg.type === 'vfs-req') {
        try {
          let value: unknown = null;
          if (msg.op === 'stat') value = await workFs.stat(msg.args[0]);
          else if (msg.op === 'readDir')
            value = await workFs.readDir(msg.args[0]);
          else if (msg.op === 'readFile')
            value = await workFs.readFile(msg.args[0]);
          hostPort.postMessage({
            type: 'vfs-res',
            reqId: msg.reqId,
            ok: true,
            value,
          });
        } catch (err: any) {
          hostPort.postMessage({
            type: 'vfs-res',
            reqId: msg.reqId,
            ok: false,
            code: typeof err?.code === 'number' ? err.code : 29,
            message: err instanceof Error ? err.message : String(err),
          });
        }
      }
    };
    hostPort.start();
    channel.port2.start();

    hostPort.postMessage({
      type: 'start',
      wasmBytes: bytes,
      options: {
        args: ['server'],
        env: [['PWD', '/work']],
        mounts: [
          {mountIndex: 0, guestPath: '.', rootPath: '/work', readOnly: false},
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

    try {
      const port = await portReady;
      const res1 = await registry.dispatch(port, {
        method: 'GET',
        pathWithQuery: '/styles.css',
      });
      assert.equal(res1.status, 200);
      assert.equal(
        new TextDecoder().decode(res1.body),
        'body { color: #111; }',
      );

      // Live update to styles.css is visible on the next request without restart.
      workFs.writeFileSync('/work/styles.css', 'body { color: #2563eb; }');
      const res2 = await registry.dispatch(port, {
        method: 'GET',
        pathWithQuery: '/styles.css',
      });
      assert.equal(res2.status, 200);
      assert.equal(
        new TextDecoder().decode(res2.body),
        'body { color: #2563eb; }',
      );
    } finally {
      hostPort.postMessage({type: 'stop'});
      bridge.dispose();
      hostPort.close();
      channel.port2.close();
    }
  });
});
