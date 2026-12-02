/**
 * End-to-end tests for browser `wasi:http/types@0.3.0`,
 * `wasi:http/client@0.3.0`, and `zena:host/http-server@1.0.0` in `zenafx-web`.
 */

import {describe, it, before, after} from 'node:test';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {Worker} from 'node:worker_threads';

import {
  HttpServerRegistry,
  WasiCliRunner,
  createWorkerHttpBridge,
  parseLoopbackPort,
} from '../src/index.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(__dirname, '..');
const repoRoot = path.resolve(pkgRoot, '../..');
const zenaBin = path.join(repoRoot, 'target/release/zena');
const textDecoder = new TextDecoder();
const textEncoder = new TextEncoder();

const SERVER_ZENA = `
import { App, Router } from 'zena:http';

export async function main(): Future<void> {
  let app = new App();
  let router = new Router();

  router.get('/', async (req, res, next, params) => {
    res.setHeader('content-type', 'text/html; charset=utf-8');
    res.body = '<h1>Hello from Zena Server</h1>';
  });

  router.get('/hello', async (req, res, next, params) => {
    let name = req.url.searchParams().get('name') ?? 'world';
    res.setHeader('x-powered-by', 'zena');
    res.body = \`Hello, \${name}!\`;
  });

  router.post('/echo', async (req, res, next, params) => {
    let method = req.method;
    let body = await req.text();
    res.setHeader('x-method', method);
    res.body = \`echo:\${body}\`;
  });

  router.get('/redirect', async (req, res, next, params) => {
    res.redirect('/hello?name=Redirected');
  });

  app.use(router.routes());
  let server = await app.listen(0 as u16);
  console.log(\`listening:\${server.port}\`);
  await server.done;
}
`;

const CLIENT_ZENA = `
import { fetch } from 'zena:fetch';
import { getArguments } from 'zena:cli';

export async function main(): Future<void> {
  let args = getArguments();
  let url = if (args.length > 1) args[1] else 'http://localhost:3000/hello';
  try {
    let res = await fetch(url);
    let status = res.status;
    let body = await res.text();
    console.log(\`\${status}:\${body}\`);
  } catch (e) {
    console.log(\`ERR:\${e.message}\`);
  }
}
`;

const spawnNodeCliWorker = () => {
  const cliWorkerUrl = new URL('../src/cli-worker.js', import.meta.url).href;
  const bootstrap = `
    import {parentPort} from 'node:worker_threads';
    import {attachCliWorkerPort} from ${JSON.stringify(cliWorkerUrl)};
    attachCliWorkerPort(parentPort);
  `;
  return new Worker(bootstrap, {eval: true});
};

describe('wasi:http and zena:host/http-server', () => {
  let tmpDir;
  let serverWasm;
  let clientWasm;

  before(() => {
    tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'zenafx-http-test-'));
    const serverSrc = path.join(tmpDir, 'server.zena');
    const serverOut = path.join(tmpDir, 'server.wasm');
    fs.writeFileSync(serverSrc, SERVER_ZENA);
    execFileSync(
      zenaBin,
      ['build', serverSrc, '-o', serverOut, '--target', 'zena-component'],
      {cwd: repoRoot, stdio: 'pipe'},
    );
    serverWasm = new Uint8Array(fs.readFileSync(serverOut));

    const clientSrc = path.join(tmpDir, 'client.zena');
    const clientOut = path.join(tmpDir, 'client.wasm');
    fs.writeFileSync(clientSrc, CLIENT_ZENA);
    execFileSync(
      zenaBin,
      ['build', clientSrc, '-o', clientOut, '--target', 'zena-component'],
      {cwd: repoRoot, stdio: 'pipe'},
    );
    clientWasm = new Uint8Array(fs.readFileSync(clientOut));
  });

  after(() => {
    if (tmpDir) {
      fs.rmSync(tmpDir, {recursive: true, force: true});
    }
  });

  it('has zero node: imports in wasi-http.js', () => {
    const src = fs.readFileSync(path.join(pkgRoot, 'src/wasi-http.js'), 'utf8');
    assert.equal(/\bfrom\s+['"]node:/.test(src), false);
  });

  it('parses loopback authorities', () => {
    assert.equal(parseLoopbackPort('localhost:3000', 'http'), 3000);
    assert.equal(parseLoopbackPort('127.0.0.1:8080', 'http'), 8080);
    assert.equal(parseLoopbackPort('localhost', 'http'), 80);
    assert.equal(parseLoopbackPort('example.com:3000', 'http'), null);
  });

  it('runs a zena:http Server in WasiCliRunner and serves GET, query, POST, redirect, 404, and loopback fetch', async () => {
    const registry = new HttpServerRegistry();
    const stdout = [];
    let boundPort = 0;
    const portReady = new Promise((resolve) => {
      const unsub = registry.onChange((ports) => {
        if (ports.length > 0) {
          boundPort = ports[0];
          unsub();
          resolve();
        }
      });
    });

    const runner = new WasiCliRunner({
      httpRegistry: registry,
      onStdout: (bytes) => stdout.push(textDecoder.decode(bytes)),
    });
    const runPromise = runner.run(serverWasm);
    try {
      await Promise.race([
        portReady,
        runPromise.then((r) => {
          throw new Error(`server exited before binding: ${JSON.stringify(r)}`);
        }),
      ]);

      assert.equal(boundPort, 3000);
      assert.ok(
        stdout.join('').includes('listening:3000'),
        `expected listening banner, got ${stdout.join('')}`,
      );

      const rootRes = await registry.dispatch(boundPort, {
        method: 'GET',
        pathWithQuery: '/',
      });
      assert.equal(rootRes.status, 200);
      assert.equal(
        textDecoder.decode(rootRes.body),
        '<h1>Hello from Zena Server</h1>',
      );
      assert.ok(
        rootRes.headers.some(
          ([k, v]) =>
            k.toLowerCase() === 'content-type' && v.includes('text/html'),
        ),
      );

      const helloRes = await registry.dispatch(boundPort, {
        method: 'GET',
        pathWithQuery: '/hello?name=Zena',
      });
      assert.equal(helloRes.status, 200);
      assert.equal(textDecoder.decode(helloRes.body), 'Hello, Zena!');
      assert.ok(
        helloRes.headers.some(
          ([k, v]) => k.toLowerCase() === 'x-powered-by' && v === 'zena',
        ),
      );

      const postRes = await registry.dispatch(boundPort, {
        method: 'POST',
        pathWithQuery: '/echo',
        headers: [['content-type', 'text/plain']],
        body: textEncoder.encode('ping-123'),
      });
      assert.equal(postRes.status, 200);
      assert.equal(textDecoder.decode(postRes.body), 'echo:ping-123');

      const redirRes = await registry.dispatch(boundPort, {
        method: 'GET',
        pathWithQuery: '/redirect',
      });
      assert.equal(redirRes.status, 302);
      assert.ok(
        redirRes.headers.some(
          ([k, v]) =>
            k.toLowerCase() === 'location' && v === '/hello?name=Redirected',
        ),
      );

      const notFound = await registry.dispatch(boundPort, {
        method: 'GET',
        pathWithQuery: '/does-not-exist',
      });
      assert.equal(notFound.status, 404);

      // Loopback `wasi:http/client` call from a second Zena component!
      const clientOut = [];
      const clientRunner = new WasiCliRunner({
        args: ['client', `http://localhost:${boundPort}/hello?name=Loopback`],
        httpRegistry: registry,
        onStdout: (bytes) => clientOut.push(textDecoder.decode(bytes)),
      });
      const clientResult = await clientRunner.run(clientWasm);
      assert.equal(
        clientResult.outcome,
        'returned',
        `client failed: ${JSON.stringify(clientResult)}`,
      );
      assert.equal(clientOut.join('').trim(), '200:Hello, Loopback!');
    } finally {
      runner.stop();
      await runPromise;
    }
    assert.deepEqual(registry.ports(), []);
  });

  it('bridges a zena:http Server running inside a worker thread to HttpServerRegistry', async () => {
    const registry = new HttpServerRegistry();
    const worker = spawnNodeCliWorker();
    const bridge = createWorkerHttpBridge(worker, registry);

    try {
      const portReady = new Promise((resolve, reject) => {
        const unsub = registry.onChange((ports) => {
          if (ports.length > 0) {
            unsub();
            resolve(ports[0]);
          }
        });
        worker.on('message', (msg) => {
          if (msg.type === 'done') {
            unsub();
            reject(
              new Error(`worker exited before binding: ${JSON.stringify(msg)}`),
            );
          }
        });
      });

      worker.on('message', (msg) => {
        bridge.handleMessage(msg);
      });

      worker.postMessage({
        type: 'start',
        wasmBytes: serverWasm,
        options: {args: ['server'], allowHttp: true},
      });

      const port = await portReady;
      assert.equal(port, 3000);

      const res = await registry.dispatch(port, {
        method: 'GET',
        pathWithQuery: '/hello?name=Worker',
      });
      assert.equal(res.status, 200);
      assert.equal(textDecoder.decode(res.body), 'Hello, Worker!');
    } finally {
      bridge.dispose();
      await worker.terminate();
    }
    assert.deepEqual(registry.ports(), []);
  });
});
