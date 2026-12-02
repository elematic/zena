/**
 * End-to-end tests for the browser-compatible WASI 0.3 + `zena:host/terminal`
 * runtime (`WasiCliRunner`, `WasiFilesystemHost`, `MemoryFileSystem`,
 * `CmAsyncRuntime`) executing unmodified `--target zena-component` CLI
 * binaries (`prompts.wasm`, `changes.wasm`, `zenadoc.wasm`, `zebra.wasm`).
 */

import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {describe, it} from 'node:test';
import {fileURLToPath} from 'node:url';

import {
  FsError,
  MemoryFileSystem,
  WasiCliRunner,
  WasiFsError,
  resolveSandboxedPath,
  runWasiCli,
} from '../src/index.js';

const here = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(here, '..');
const shellBinDir = path.resolve(pkgRoot, '../zenafx/out/shell-bin');

const loadShellBin = (name) => {
  const fullPath = path.join(shellBinDir, name);
  assert.ok(
    fs.existsSync(fullPath),
    `Missing ${fullPath}; run ./target/release/zena run ./packages/zenafx:build:shell-bins`,
  );
  return fs.readFileSync(fullPath);
};

const stripAnsi = (s) => s.replace(/\x1b\[[0-9;?]*[ -/]*[@-~]/g, '');

describe('wasi-fs: MemoryFileSystem & path sandboxing', () => {
  it('normalizes and rejects paths escaping the preopen root', () => {
    assert.equal(resolveSandboxedPath('/work', '/work', 'a/./b'), '/work/a/b');
    assert.equal(
      resolveSandboxedPath('/work', '/work/sub', '../file.txt'),
      '/work/file.txt',
    );
    assert.throws(
      () => resolveSandboxedPath('/work', '/work', '../escape'),
      (err) => err instanceof WasiFsError && err.code === FsError.NOT_PERMITTED,
    );
    assert.throws(
      () => resolveSandboxedPath('/work', '/work', '/abs/path'),
      (err) => err instanceof WasiFsError && err.code === FsError.NOT_PERMITTED,
    );
  });

  it('supports CRUD, directory listing, writeAt, and rename', async () => {
    const mfs = new MemoryFileSystem({
      '/work/hello.txt': 'hello',
    });
    assert.equal(mfs.readTextSync('/work/hello.txt'), 'hello');

    await mfs.writeAt('/work/hello.txt', 5, new TextEncoder().encode(' world'));
    assert.equal(mfs.readTextSync('/work/hello.txt'), 'hello world');

    await mfs.mkdir('/work/sub');
    await mfs.rename('/work/hello.txt', '/work/sub/greet.txt');
    assert.equal(mfs.readTextSync('/work/hello.txt'), null);
    assert.equal(mfs.readTextSync('/work/sub/greet.txt'), 'hello world');

    const entries = await mfs.readDir('/work');
    assert.deepEqual(entries, [{name: 'sub', type: 'directory'}]);

    await assert.rejects(
      () => mfs.rmdir('/work/sub'),
      (err) => err instanceof WasiFsError && err.code === FsError.NOT_EMPTY,
    );
    await mfs.unlink('/work/sub/greet.txt');
    await mfs.rmdir('/work/sub');
    assert.deepEqual(await mfs.readDir('/work'), []);
  });
});

describe('wasi-cli: unmodified zena-component CLIs', () => {
  it('runs changes.wasm status and check over MemoryFileSystem', async () => {
    const changesWasm = loadShellBin('changes.wasm');
    const mfs = new MemoryFileSystem({
      '/work/package.json': '{"name":"demo","version":"0.1.0"}\n',
      '/work/.changes/config.json': '{"units":{"demo":{"dir":"."}}}\n',
      '/work/.changes/init.md':
        '## demo\n\n### Added\n\n- Initial browser WASI demo.\n',
    });

    const status = await runWasiCli(changesWasm, {
      args: ['changes', 'status'],
      cwd: '/work',
      fs: mfs,
    });
    assert.equal(status.exitCode, 0, `stderr: ${status.stderr}`);
    assert.match(status.stdout, /demo/);

    const check = await runWasiCli(changesWasm, {
      args: ['changes', 'check'],
      cwd: '/work',
      fs: mfs,
    });
    assert.equal(check.exitCode, 0, `stderr: ${check.stderr}`);
    assert.match(check.stdout, /no problems/);

    // Invalid unit name should exit non-zero via `wasi:cli/exit.exit-with-code`.
    mfs.writeFileSync(
      '/work/.changes/bad.md',
      '## nonexistent-unit\n\n### Added\n\n- Oops.\n',
    );
    const badCheck = await runWasiCli(changesWasm, {
      args: ['changes', 'check'],
      cwd: '/work',
      fs: mfs,
    });
    assert.notEqual(badCheck.exitCode, 0);
    assert.equal(badCheck.outcome, 'exited');
  });

  it('runs changes.wasm over an async delayed FsBackend (RPC simulation)', async () => {
    const changesWasm = loadShellBin('changes.wasm');
    const inner = new MemoryFileSystem({
      '/work/package.json': '{"name":"async-demo","version":"0.1.0"}\n',
      '/work/.changes/config.json': '{"units":{"async-demo":{"dir":"."}}}\n',
      '/work/.changes/feat.md':
        '## async-demo\n\n### Added\n\n- Works across async MessagePort RPC.\n',
    });
    const delay = (fn) =>
      new Promise((resolve, reject) =>
        setTimeout(() => Promise.resolve().then(fn).then(resolve, reject), 1),
      );
    const asyncBackend = {
      stat: (p) => delay(() => inner.stat(p)),
      readDir: (p) => delay(() => inner.readDir(p)),
      readFile: (p) => delay(() => inner.readFile(p)),
      writeFile: (p, b) => delay(() => inner.writeFile(p, b)),
      mkdir: (p) => delay(() => inner.mkdir(p)),
      unlink: (p) => delay(() => inner.unlink(p)),
      rmdir: (p) => delay(() => inner.rmdir(p)),
      rename: (a, b) => delay(() => inner.rename(a, b)),
    };

    const res = await runWasiCli(changesWasm, {
      args: ['changes', 'status'],
      cwd: '/work',
      fs: asyncBackend,
    });
    assert.equal(res.exitCode, 0, `stderr: ${res.stderr}`);
    assert.match(res.stdout, /async-demo/);
  });

  it('runs zenadoc.wasm to read source files and write docs JSON into MemoryFileSystem', async () => {
    const zenadocWasm = loadShellBin('zenadoc.wasm');
    const stdlibDir = path.resolve(pkgRoot, '../stdlib/zena');
    const mfs = new MemoryFileSystem({
      '/work/math.zena':
        '/** Adds two numbers. */\nexport function add(a: i32, b: i32): i32 {\n  return a + b;\n}\n',
    });

    const loadDirIntoMfs = (hostDir, guestPrefix) => {
      for (const entry of fs.readdirSync(hostDir, {withFileTypes: true})) {
        const hostPath = path.join(hostDir, entry.name);
        const guestPath = `${guestPrefix}/${entry.name}`;
        if (entry.isDirectory()) {
          loadDirIntoMfs(hostPath, guestPath);
        } else if (entry.isFile() && entry.name.endsWith('.zena')) {
          mfs.writeFileSync(guestPath, fs.readFileSync(hostPath));
        }
      }
    };
    loadDirIntoMfs(stdlibDir, '/stdlib');

    const res = await runWasiCli(zenadocWasm, {
      args: [
        'zenadoc',
        'math.zena',
        '-o',
        'docs.json',
        '--stdlib-root',
        '/stdlib',
      ],
      cwd: '/work',
      fs: mfs,
    });
    assert.equal(res.exitCode, 0, `stderr: ${res.stderr}`);
    const out = mfs.readTextSync('/work/docs.json');
    assert.ok(out !== null, 'expected zenadoc to create /work/docs.json');
    const parsed = JSON.parse(out);
    assert.ok(
      JSON.stringify(parsed).includes('Adds two numbers'),
      `missing doc comment in docs.json: ${out}`,
    );
  });

  it('runs prompts.wasm interactively with raw mode, keyboard input, and Ctrl+C', async () => {
    const promptsWasm = loadShellBin('prompts.wasm');
    const rawTransitions = [];
    const decoder = new TextDecoder();
    let stdout = '';

    const runner = new WasiCliRunner({
      args: ['prompts'],
      env: {TERM: 'xterm-256color'},
      tty: true,
      columns: 90,
      rows: 30,
      onStdout: (chunk) => {
        stdout += decoder.decode(chunk, {stream: true});
      },
      onRawModeChange: (raw) => {
        rawTransitions.push(raw);
      },
    });

    const runPromise = runner.run(promptsWasm);

    // Wait until prompts enters raw mode and renders the first prompt.
    const deadline = Date.now() + 5000;
    while (rawTransitions.length === 0 && Date.now() < deadline) {
      await new Promise((r) => setTimeout(r, 10));
    }
    assert.equal(rawTransitions[0], true, 'expected prompts to enter raw mode');
    assert.equal(runner.isRawMode, true);
    assert.match(stripAnsi(stdout), /What is the package called/);

    // Exercise live resize while running.
    runner.resizeTerminal(100, 32);

    // Type a package name and press Enter to advance to the next prompt.
    runner.writeStdin('demo-app\r');
    const step2Deadline = Date.now() + 5000;
    while (
      !stripAnsi(stdout).includes('demo-app') &&
      Date.now() < step2Deadline
    ) {
      await new Promise((r) => setTimeout(r, 10));
    }
    assert.match(stripAnsi(stdout), /demo-app/);

    // Send Ctrl+C (0x03) so prompts cancels cleanly and releases raw mode.
    runner.writeStdin(new Uint8Array([0x03]));
    const result = await runPromise;
    stdout += decoder.decode();

    assert.equal(result.outcome, 'returned');
    assert.equal(
      runner.isRawMode,
      false,
      'raw mode must exit when prompts ends',
    );
    assert.equal(
      rawTransitions[rawTransitions.length - 1],
      false,
      `expected raw mode transition back to false: ${JSON.stringify(rawTransitions)}`,
    );
    assert.match(stripAnsi(stdout), /Cancelled/);
  });

  it('runs zebra.wasm over MemoryFileSystem without Node.js APIs', async () => {
    const zebraWasm = loadShellBin('zebra.wasm');
    const mfs = new MemoryFileSystem({
      '/work/package.json':
        '{"name":"demo","scripts":{"build":"wireit"},"wireit":{"build":{"command":"echo hi"}}}\n',
    });

    const res = await runWasiCli(zebraWasm, {
      args: ['zebra', '--migrate'],
      cwd: '/work',
      fs: mfs,
    });
    assert.equal(
      res.exitCode,
      0,
      `stdout: ${res.stdout} stderr: ${res.stderr}`,
    );
    const migrated = mfs.readTextSync('/work/zebra.json');
    assert.ok(
      migrated !== null,
      'expected zebra --migrate to write /work/zebra.json',
    );
    const parsed = JSON.parse(migrated);
    assert.equal(parsed.scripts.build.command, 'echo hi');
  });

  it('compiles a Zena CLI with unmodified zena.wasm and runs the output component', async () => {
    const zenaWasmPath = path.resolve(pkgRoot, '../cli/out/zena.wasm');
    assert.ok(
      fs.existsSync(zenaWasmPath),
      `Missing ${zenaWasmPath}; run ./target/release/zena run ./packages/cli:build`,
    );
    const zenaWasm = fs.readFileSync(zenaWasmPath);
    const stdlibDir = path.resolve(pkgRoot, '../stdlib/zena');

    const mfs = new MemoryFileSystem({
      '/bin/zena.wasm': new Uint8Array([0]),
      '/work/hello.zena': [
        "import {getArguments} from 'zena:cli';",
        'export function main(): i32 {',
        '  let args = getArguments();',
        "  let who = if (args.length > 1) args[1] else 'world';",
        '  console.log(`Hello from ${who}!`);',
        '  return 0;',
        '}',
        '',
      ].join('\n'),
    });

    const loadDirIntoMfs = (hostDir, guestPrefix) => {
      for (const entry of fs.readdirSync(hostDir, {withFileTypes: true})) {
        const hostPath = path.join(hostDir, entry.name);
        const guestPath = `${guestPrefix}/${entry.name}`;
        if (entry.isDirectory()) {
          loadDirIntoMfs(hostPath, guestPath);
        } else if (
          entry.isFile() &&
          (entry.name.endsWith('.zena') ||
            entry.name.endsWith('.json') ||
            entry.name.endsWith('.wit'))
        ) {
          mfs.writeFileSync(guestPath, fs.readFileSync(hostPath));
        }
      }
    };
    loadDirIntoMfs(stdlibDir, '/stdlib');

    const buildRes = await runWasiCli(zenaWasm, {
      args: ['zena', 'build', 'hello.zena', '-o', 'hello.wasm'],
      cwd: '/work',
      env: {
        ZENA_STDLIB_DIR: '/stdlib',
        ZENA_CWD: '/work',
        ZENA_WORKSPACE_ROOT: '/work',
        ZENA_CLI_MODULE: '/bin/zena.wasm',
        ZENA_AVAILABLE_PARALLELISM: '1',
        ZENA_CACHE_DIR: '/tmp/zena-cache',
      },
      fs: mfs,
    });
    assert.equal(buildRes.exitCode, 0, `stderr: ${buildRes.stderr}`);

    const builtBytes = mfs.readFileSync('/work/hello.wasm');
    assert.ok(
      builtBytes !== null && builtBytes.length > 0,
      'expected zena build to emit /work/hello.wasm',
    );

    const runRes = await runWasiCli(builtBytes, {
      args: ['hello', 'Browser WASI'],
      cwd: '/work',
      fs: mfs,
    });
    assert.equal(runRes.exitCode, 0, `stderr: ${runRes.stderr}`);
    assert.equal(runRes.stdout, 'Hello from Browser WASI!\n');
  });

  it('packages/zenafx-web/src/ contains zero node: imports', () => {
    const srcDir = path.join(pkgRoot, 'src');
    for (const file of fs.readdirSync(srcDir)) {
      if (!file.endsWith('.js')) continue;
      const content = fs.readFileSync(path.join(srcDir, file), 'utf8');
      assert.equal(
        /\bfrom\s+['"]node:/.test(content),
        false,
        `packages/zenafx-web/src/${file} must not import node: builtins`,
      );
    }
  });
});
