import {suite, test} from 'node:test';
import assert from 'node:assert';
import {ZenaProject} from '../lib/zena-project.js';
import {formatByteSize, formatCompileTime} from '../lib/util.js';

suite('ZenaProject file management', () => {
  test('initializes with default file if none provided', () => {
    const project = new ZenaProject();
    assert.strictEqual(project.activeFile, 'main.zena');
  });

  test('manages custom files via setFiles / files setter', () => {
    const project = new ZenaProject();
    project.files = {
      'main.zena': 'let x = 1;',
      'helper.zena': 'let y = 2;',
    };

    assert.strictEqual(project.files.length, 2);
    assert.strictEqual(project.getAllFiles()['main.zena'], 'let x = 1;');
    assert.strictEqual(project.getAllFiles()['helper.zena'], 'let y = 2;');
  });

  test('adds new file and selects it', () => {
    const project = new ZenaProject();
    project.files = {'main.zena': 'let x = 1;'};

    const added = project.addFile();
    assert.strictEqual(added, 'module.zena');
    assert.strictEqual(project.activeFile, 'module.zena');
    assert.strictEqual(project.files.length, 2);

    const added2 = project.addFile();
    assert.strictEqual(added2, 'module_1.zena');
    assert.strictEqual(project.activeFile, 'module_1.zena');
    assert.strictEqual(project.files.length, 3);
  });

  test('renames existing file', () => {
    const project = new ZenaProject();
    project.files = {
      'main.zena': 'let x = 1;',
      'old.zena': 'let old = true;',
    };

    const renamed = project.renameFile('old.zena', 'new.zena');
    assert.strictEqual(renamed, true);
    assert.strictEqual(project.getAllFiles()['old.zena'], undefined);
    assert.strictEqual(project.getAllFiles()['new.zena'], 'let old = true;');
  });

  test('deletes file and falls back to remaining file', () => {
    const project = new ZenaProject();
    project.files = {
      'main.zena': 'let x = 1;',
      'temp.zena': 'let temp = 0;',
    };
    project.selectFile('temp.zena');
    assert.strictEqual(project.activeFile, 'temp.zena');

    const deleted = project.deleteFile('temp.zena');
    assert.strictEqual(deleted, true);
    assert.strictEqual(project.files.length, 1);
    assert.strictEqual(project.activeFile, 'main.zena');
  });

  test('filters diagnostics by filename', () => {
    const project = new ZenaProject();
    project.diagnostics = [
      {
        file: 'main.zena',
        line: 1,
        column: 1,
        length: 5,
        severity: 'error',
        message: 'Main error',
      },
      {
        file: './math.zena',
        line: 2,
        column: 3,
        length: 4,
        severity: 'warning',
        message: 'Math warning',
      },
    ];

    const mainDiags = project.getFileDiagnostics('main.zena');
    assert.strictEqual(mainDiags.length, 1);
    assert.strictEqual(mainDiags[0].message, 'Main error');

    const mathDiags = project.getFileDiagnostics('math.zena');
    assert.strictEqual(mathDiags.length, 1);
    assert.strictEqual(mathDiags[0].message, 'Math warning');
  });

  test('filters unused variable diagnostics when allowUnusedVariables is true', () => {
    const project = new ZenaProject();
    project.allowUnusedVariables = true;
    project.diagnostics = [
      {
        file: 'main.zena',
        line: 1,
        column: 1,
        length: 5,
        severity: 'warning',
        message: "Variable 'x' is never read.",
      },
      {
        file: 'main.zena',
        line: 2,
        column: 1,
        length: 5,
        severity: 'error',
        message: 'Type error',
      },
    ];

    const mainDiags = project.getFileDiagnostics('main.zena');
    assert.strictEqual(mainDiags.length, 1);
    assert.strictEqual(mainDiags[0].message, 'Type error');

    const effectiveDiags = project.getEffectiveDiagnostics();
    assert.strictEqual(effectiveDiags.length, 1);
    assert.strictEqual(effectiveDiags[0].message, 'Type error');
  });

  test('filters unused variable diagnostics when file contains // @allow-unused', () => {
    const project = new ZenaProject();
    project.files = {
      'main.zena': '// @allow-unused\nlet x = 1;',
    };
    project.diagnostics = [
      {
        file: 'main.zena',
        line: 2,
        column: 1,
        length: 5,
        severity: 'warning',
        message: "Variable 'x' is never read.",
      },
    ];

    const mainDiags = project.getFileDiagnostics('main.zena');
    assert.strictEqual(mainDiags.length, 0);
    assert.strictEqual(project.getEffectiveDiagnostics().length, 0);
  });

  test('formatFile formats active .zena file via worker and updates project content', async () => {
    const project = new ZenaProject();
    project.files = {
      'main.zena': 'let   x=1;',
      'index.html': '<h1>Hi</h1>',
    };

    // Mock worker to respond to format requests
    const postedMessages: any[] = [];
    (project as any).worker = {
      postMessage(msg: any) {
        postedMessages.push(msg);
        if (msg.type === 'format') {
          (project as any).pendingFormats.get(msg.id)?.('let x = 1;\n');
          (project as any).pendingFormats.delete(msg.id);
        }
      },
      terminate() {},
    };
    (project as any).workerReadyDeferred.resolve();

    let filesChangedCount = 0;
    project.addEventListener('files-changed', () => {
      filesChangedCount += 1;
    });

    const formatted = await project.formatFile();
    assert.strictEqual(formatted, 'let x = 1;\n');
    assert.strictEqual(project.getAllFiles()['main.zena'], 'let x = 1;\n');
    assert.strictEqual(filesChangedCount, 1);
    assert.strictEqual(
      postedMessages.some(
        (m) => m.type === 'format' && m.source === 'let   x=1;',
      ),
      true,
    );

    // Non-.zena files should return null without formatting
    const htmlFormatted = await project.formatFile('index.html');
    assert.strictEqual(htmlFormatted, null);
    assert.strictEqual(project.getAllFiles()['index.html'], '<h1>Hi</h1>');
  });

  test('forwards optLevel to worker compile/check requests and invalidates cache on change', async () => {
    const project = new ZenaProject();
    assert.strictEqual(project.optLevel, 1);
    project.files = {
      'main.zena': 'export function main(): i32 { return 1; }',
    };

    const postedMessages: any[] = [];
    (project as any).worker = {
      postMessage(msg: any) {
        postedMessages.push(msg);
        if (msg.type === 'compile') {
          (project as any).pendingCompiles.get(msg.id)?.(
            new Uint8Array([0, 97, 115, 109]),
          );
          (project as any).pendingCompiles.delete(msg.id);
        }
      },
      terminate() {},
    };
    (project as any).workerReadyDeferred.resolve();
    project.status = 'ready';

    await project.compileFile('main.zena');
    assert.strictEqual(
      postedMessages.find((m) => m.type === 'compile')?.optLevel,
      1,
    );

    project.optLevel = 2;
    await project.compileFile('main.zena');
    const compileMessages = postedMessages.filter((m) => m.type === 'compile');
    assert.strictEqual(compileMessages.length, 2);
    assert.strictEqual(compileMessages[1].optLevel, 2);

    project.run();
    await new Promise((r) => setTimeout(r, 10));
    const checkMessage = postedMessages.find(
      (m) => m.type === 'check' && m.run === true,
    );
    assert.ok(checkMessage);
    assert.strictEqual(checkMessage.optLevel, 2);
  });

  test('tracks lastCompileStats from worker responses and formats status values', () => {
    const project = new ZenaProject();
    project.files = {'main.zena': 'export function main(): i32 { return 1; }'};
    assert.strictEqual(project.lastCompileStats, undefined);

    let statusEvents = 0;
    project.addEventListener('status-changed', () => {
      statusEvents += 1;
    });

    (project as any).handleWorkerResponse({
      type: 'compile-stats',
      stats: {optLevel: 2, compileTimeMs: 42.3, wasmBytes: 22400},
    });
    assert.deepStrictEqual(project.lastCompileStats, {
      optLevel: 2,
      compileTimeMs: 42.3,
      wasmBytes: 22400,
    });
    assert.strictEqual(statusEvents, 1);

    // Switching files clears stale build stats
    project.files = {'main.zena': 'export function main(): i32 { return 2; }'};
    assert.strictEqual(project.lastCompileStats, undefined);

    // Compile response also records compileStats
    (project as any).handleWorkerResponse({
      type: 'compile',
      id: 999,
      wasm: new Uint8Array(1024),
      diagnostics: [],
      compileStats: {optLevel: 1, compileTimeMs: 18.4, wasmBytes: 1024},
    });
    assert.deepStrictEqual(project.lastCompileStats, {
      optLevel: 1,
      compileTimeMs: 18.4,
      wasmBytes: 1024,
    });

    assert.strictEqual(formatCompileTime(4.26), '4.3 ms');
    assert.strictEqual(formatCompileTime(42.3), '42 ms');
    assert.strictEqual(formatCompileTime(1250), '1.25 s');
    assert.strictEqual(formatByteSize(512), '512 B');
    assert.strictEqual(formatByteSize(22426), '21.9 KB');
    assert.strictEqual(formatByteSize(1572864), '1.50 MB');
  });
});
