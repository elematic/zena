/**
 * End-to-end tests running unmodified `packages/zenafx/out/shell.wasm` inside
 * `ZenaFxComponentRunner` over `WasmHost` (`zena:wasm/{vfs,run,run-interactive}`)
 * and `WasiFilesystemHost`:
 * - Sandboxing: `shell.wasm` is rejected when `allowWasm` is not granted.
 * - Full shell session (in-process fallback): builtins, pipes/redirections,
 *   `changes status` & `changes check`, interactive raw-mode `prompts` with
 *   `Ctrl+C` cancellation, `zena build hello.zena -o /bin/hello.wasm && hello`,
 *   and nested `zena run hello.zena`.
 * - Full worker-thread session (`cli-worker.js` via `node:worker_threads`):
 *   proves the `postMessage` VFS RPC protocol, streaming stdio, raw-mode
 *   transitions, and `worker.terminate()` cancellation across a real worker
 *   thread boundary.
 */

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {describe, it} from 'node:test';
import {fileURLToPath, pathToFileURL} from 'node:url';
import {Worker as NodeWorker} from 'node:worker_threads';

import {
  DynamicFsBackend,
  MemoryFileSystem,
  RenderEngineModule,
  ZenaFxComponentRunner,
  encodeLazyWasmStub,
} from '../src/index.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(here, '..');
const repoRoot = path.resolve(pkgRoot, '../..');
const engineWasmPath = path.join(pkgRoot, 'out/zenafx_web_engine.wasm');
const platformWasmPath = path.resolve(pkgRoot, '../zenafx/out/platform.wasm');
const shellWasmPath = path.resolve(pkgRoot, '../zenafx/out/shell.wasm');
const shellBinDir = path.resolve(pkgRoot, '../zenafx/out/shell-bin');
const zenaCliWasmPath = path.resolve(pkgRoot, '../cli/out/zena.wasm');
const stdlibDir = path.resolve(pkgRoot, '../stdlib/zena');
const uiFontPath = path.join(
  repoRoot,
  'packages/website/src/fonts/OpenSans-Regular.ttf',
);
const monoFontPath = path.join(pkgRoot, 'fonts/DejaVuSansMono.ttf');
const cliWorkerUrl = pathToFileURL(
  path.join(pkgRoot, 'src/cli-worker.js'),
).href;

let cachedModule = null;
let cachedUiFont = null;
let cachedMonoFont = null;
let cachedStdlibMfs = null;

const getEngineModule = async () => {
  if (cachedModule === null) {
    const engineBytes = fs.readFileSync(engineWasmPath);
    const platformBytes = fs.readFileSync(platformWasmPath);
    cachedModule = await RenderEngineModule.compile(engineBytes, platformBytes);
  }
  if (cachedUiFont === null && fs.existsSync(uiFontPath)) {
    cachedUiFont = fs.readFileSync(uiFontPath);
  }
  if (cachedMonoFont === null) {
    cachedMonoFont = fs.readFileSync(monoFontPath);
  }
  return cachedModule;
};

const getStdlibMfs = () => {
  if (cachedStdlibMfs !== null) return cachedStdlibMfs;
  const mfs = new MemoryFileSystem();
  const walk = (hostDir, guestPrefix) => {
    for (const entry of fs.readdirSync(hostDir, {withFileTypes: true})) {
      const hp = path.join(hostDir, entry.name);
      const gp = `${guestPrefix}/${entry.name}`;
      if (entry.isDirectory()) {
        walk(hp, gp);
      } else if (
        entry.isFile() &&
        (entry.name.endsWith('.zena') ||
          entry.name.endsWith('.json') ||
          entry.name.endsWith('.wit'))
      ) {
        mfs.writeFileSync(gp, fs.readFileSync(hp));
      }
    }
  };
  walk(stdlibDir, '/stdlib');
  cachedStdlibMfs = mfs;
  return mfs;
};

const createShellMounts = () => {
  const hostBin = new MemoryFileSystem();
  for (const name of [
    'prompts.wasm',
    'changes.wasm',
    'zenadoc.wasm',
    'zebra.wasm',
  ]) {
    const p = path.join(shellBinDir, name);
    assert.ok(fs.existsSync(p), `Missing ${p}`);
    hostBin.writeFileSync(`/host-bin/${name}`, fs.readFileSync(p));
  }
  const hostCli = new MemoryFileSystem({
    '/host-cli/zena.wasm': fs.readFileSync(zenaCliWasmPath),
  });
  return [
    {
      guestPath: '/host-bin',
      rootPath: '/host-bin',
      backend: hostBin,
      readOnly: true,
    },
    {
      guestPath: '/host-cli',
      rootPath: '/host-cli',
      backend: hostCli,
      readOnly: true,
    },
    {
      guestPath: '/stdlib',
      rootPath: '/stdlib',
      backend: getStdlibMfs(),
      readOnly: true,
    },
  ];
};

const createNodeWorkerFactory = () => () =>
  new NodeWorker(
    `import {parentPort} from 'node:worker_threads';
     import {attachCliWorkerPort} from ${JSON.stringify(cliWorkerUrl)};
     attachCliWorkerPort(parentPort);`,
    {eval: true},
  );

const bootShell = async (runnerOptions = {}) => {
  const mod = await getEngineModule();
  const engine = await mod.instantiate();
  if (cachedUiFont) engine.registerFont(cachedUiFont);
  engine.registerMonospaceFont(cachedMonoFont);

  const runner = new ZenaFxComponentRunner(engine, {
    allowWasm: true,
    mounts: createShellMounts(),
    ...runnerOptions,
  });

  const shellBytes = fs.readFileSync(shellWasmPath);
  await runner.load(shellBytes);
  runner.frame(960, 640);

  const getTexts = () => {
    runner.frame(960, 640);
    return engine
      .inspectFrame()
      .commands.filter((c) => c.type === 'glyphs')
      .map((c) => c.text);
  };

  const waitForText = async (predicate, label, timeoutMs = 15_000) => {
    const deadline = Date.now() + timeoutMs;
    let last = [];
    while (Date.now() < deadline) {
      last = getTexts();
      if (last.some(predicate)) return last;
      await new Promise((r) => setTimeout(r, 15));
    }
    throw new Error(
      `Timed out waiting for ${label}; last texts: ${JSON.stringify(last)}`,
    );
  };

  await waitForText((t) => t === '[ready]', 'shell [ready] status');

  // Focus the terminal by clicking the center of the viewport.
  runner.pointer({type: 'button', x: 480, y: 320, button: 0, down: true});
  await runner.waitForDeliveries();
  runner.pointer({type: 'button', x: 480, y: 320, button: 0, down: false});
  await runner.waitForDeliveries();
  runner.frame(960, 640);

  const sendKey = async (key, text = null, modifiers = {}) => {
    runner.key({
      down: true,
      key,
      code: key,
      modifiers: {
        shift: false,
        control: false,
        alt: false,
        meta: false,
        ...modifiers,
      },
      repeat: false,
      text,
    });
    await runner.waitForDeliveries();
    runner.frame(960, 640);
  };

  const runLine = async (line) => {
    for (const ch of line) {
      await sendKey(ch, ch);
    }
    await sendKey('Enter');
  };

  return {engine, runner, getTexts, waitForText, sendKey, runLine};
};

describe('zenafx-web: shell.wasm interactive ZenaFX shell', () => {
  it('rejects shell.wasm by default when allowWasm is not granted', async () => {
    const mod = await getEngineModule();
    const engine = await mod.instantiate();
    engine.registerMonospaceFont(cachedMonoFont);
    const runner = new ZenaFxComponentRunner(engine);
    try {
      await assert.rejects(
        () => runner.load(fs.readFileSync(shellWasmPath)),
        /unpermitted import/i,
      );
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });

  it('runs builtins, changes, interactive raw-mode prompts, zena build, and zena run over VFS', async () => {
    const shell = await bootShell({useWorker: false});
    try {
      // Builtins & redirections
      await shell.runLine('echo "web-vfs-ok" > note.txt && cat note.txt');
      await shell.waitForText((t) => t.includes('web-vfs-ok'), 'cat note.txt');
      await shell.waitForText((t) => t === '[ready]', 'ready after echo');

      // First-party CLI over VFS bridge (`changes status`)
      await shell.runLine('changes status');
      await shell.waitForText(
        (t) => t.includes('demo'),
        'changes status output',
      );
      await shell.waitForText((t) => t === '[ready]', 'ready after changes');

      // Interactive raw-mode TUI (`prompts`), typing input, and Ctrl+C exit
      await shell.runLine('prompts');
      await shell.waitForText((t) => t === '[raw]', 'prompts [raw] status');
      await shell.waitForText(
        (t) => t.includes('What is the package called'),
        'prompts heading',
      );
      await shell.sendKey('c', null, {control: true});
      await shell.waitForText(
        (t) => t === '[ready]',
        'ready after prompts Ctrl+C',
      );

      // Self-hosted compiler (`zena build`) + running freshly compiled binary
      await shell.runLine(
        'zena build hello.zena -o /bin/hello.wasm && hello BrowserShell',
      );
      await shell.waitForText(
        (t) => t.includes('Hello from BrowserShell!'),
        'compiled hello output',
        20_000,
      );
      await shell.waitForText((t) => t === '[ready]', 'ready after zena build');

      // Nested `zena run hello.zena` (exercises `zena:wasm/run` + `inherit-stdio`)
      await shell.runLine('zena run hello.zena');
      await shell.waitForText(
        (t) => t.includes('Hello from ZenaFX Shell!'),
        'zena run hello.zena output',
        20_000,
      );
      await shell.waitForText((t) => t === '[ready]', 'ready after zena run');
    } finally {
      shell.runner.dispose();
      shell.engine.dispose();
    }
  });

  it('runs child sessions in a dedicated worker thread over async postMessage VFS RPC', async () => {
    const shell = await bootShell({
      workerFactory: createNodeWorkerFactory(),
      useWorker: true,
    });
    try {
      // `changes check` over worker thread + VFS RPC
      await shell.runLine('changes check');
      await shell.waitForText(
        (t) => t.includes('no problems'),
        'worker changes check output',
      );
      await shell.waitForText(
        (t) => t === '[ready]',
        'ready after worker changes',
      );

      // Interactive `prompts` across worker thread (raw mode + Ctrl+C)
      await shell.runLine('prompts');
      await shell.waitForText((t) => t === '[raw]', 'worker prompts [raw]');
      await shell.sendKey('c', null, {control: true});
      await shell.waitForText(
        (t) => t === '[ready]',
        'ready after worker prompts Ctrl+C',
      );

      // `zena build` + execute in worker thread over VFS RPC
      await shell.runLine(
        'zena build hello.zena -o /bin/hi.wasm && hi WorkerThread',
      );
      await shell.waitForText(
        (t) => t.includes('Hello from WorkerThread!'),
        'worker compiled hi output',
        20_000,
      );
      await shell.waitForText(
        (t) => t === '[ready]',
        'ready after worker zena build',
      );
    } finally {
      shell.runner.dispose();
      shell.engine.dispose();
    }
  });

  it('mounts host /work for upload/download and hot-mounts /local live via DynamicFsBackend', async () => {
    const workFs = new MemoryFileSystem();
    workFs.mkdirpSync('/work');
    const dynamicLocal = new DynamicFsBackend('/local');

    const mounts = [
      ...createShellMounts(),
      {guestPath: '/work', rootPath: '/work', backend: workFs, readOnly: false},
      {
        guestPath: '/local',
        rootPath: '/local',
        backend: dynamicLocal,
        readOnly: false,
      },
    ];

    const shell = await bootShell({
      mounts,
      workerFactory: createNodeWorkerFactory(),
      useWorker: true,
    });
    try {
      // Starter workspace was seeded directly into host-owned `workFs`.
      assert.ok(
        workFs.readTextSync('/work/hello.zena') !== null,
        'expected shell.wasm to seed starter files into mounted /work',
      );

      // Simulate browser file upload into `/work`.
      workFs.writeFileSync('/work/uploaded.txt', 'from-browser-upload\n');
      await shell.runLine(
        'cat uploaded.txt && echo "download-payload" > out.txt',
      );
      await shell.waitForText(
        (t) => t.includes('from-browser-upload'),
        'cat uploaded.txt',
      );
      await shell.waitForText(
        (t) => t === '[ready]',
        'ready after upload/write',
      );

      // Verify file written in the shell is immediately readable for download.
      assert.equal(workFs.readTextSync('/work/out.txt'), 'download-payload\n');

      // Hot-mount a local project folder at `/local` mid-session (no restart).
      const localFolder = new MemoryFileSystem({
        '/local/package.json': '{"name":"mounted-proj","version":"0.1.0"}\n',
        '/local/.changes/config.json':
          '{"units":{"mounted-proj":{"dir":"."}}}\n',
        '/local/.changes/note.md':
          '## mounted-proj\n\n### Added\n\n- Live local mount.\n',
      });
      dynamicLocal.mount(localFolder, 'mounted-proj');

      await shell.runLine(
        'cd /local && changes status && echo "written-live" > touched.txt',
      );
      await shell.waitForText(
        (t) => t.includes('mounted-proj'),
        'changes status inside hot-mounted /local',
      );
      await shell.waitForText((t) => t === '[ready]', 'ready after /local run');
      assert.equal(
        localFolder.readTextSync('/local/touched.txt'),
        'written-live\n',
      );
    } finally {
      shell.runner.dispose();
      shell.engine.dispose();
    }
  });

  it('lazily resolves /bin/*.wasm stub binaries on first invocation', async () => {
    const lazyBinFs = new MemoryFileSystem({
      '/host-bin/changes.wasm': encodeLazyWasmStub('changes'),
    });
    const loadedNames = [];
    const lazyBinaryLoader = async (name) => {
      loadedNames.push(name);
      return new Uint8Array(
        fs.readFileSync(path.join(shellBinDir, `${name}.wasm`)),
      );
    };

    const shell = await bootShell({
      mounts: [
        {
          guestPath: '/host-bin',
          rootPath: '/host-bin',
          backend: lazyBinFs,
          readOnly: true,
        },
      ],
      lazyBinaryLoader,
      workerFactory: createNodeWorkerFactory(),
      useWorker: true,
    });
    try {
      // Before invoking `changes`, zero binaries were fetched.
      assert.deepEqual(loadedNames, []);

      await shell.runLine('changes status');
      await shell.waitForText(
        (t) => t.includes('demo'),
        'lazy changes status output',
      );
      await shell.waitForText(
        (t) => t === '[ready]',
        'ready after lazy changes run',
      );
      assert.deepEqual(loadedNames, ['changes']);
    } finally {
      shell.runner.dispose();
      shell.engine.dispose();
    }
  });
});
