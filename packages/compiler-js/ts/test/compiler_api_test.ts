/**
 * Tests for the JavaScript API wrapping lsp.wasm.
 *
 * `lsp_test.ts` covers the Wasm exports directly; this covers the wrapper the
 * playground and other embedders actually use, running it in Node against the
 * real stdlib on disk.
 */

import {suite, test, before} from 'node:test';
import assert from 'node:assert';
import {readdirSync, readFileSync} from 'node:fs';
import {readFile} from 'node:fs/promises';
import {resolve, dirname} from 'node:path';
import {fileURLToPath} from 'node:url';
import {
  compilerWasmUrl,
  createCompiler,
  createLanguageService,
  createVirtualDirReader,
  createVirtualFileReader,
  lspWasmUrl,
  stdlibUrl,
  ZenaCompiler,
  ZenaLanguageService,
} from '../index.js';
import {instantiate, run, createStringReader} from '@zena-lang/runtime';

const __dirname = dirname(fileURLToPath(import.meta.url));
const wasmPath = resolve(__dirname, '../compiler.wasm');
const stdlibRoot = resolve(__dirname, '../../stdlib/zena');

const PATH = '/test/main.zena';

suite('language service API', () => {
  let service: ZenaLanguageService;
  const logs: string[] = [];
  /** Files the reader serves that are not on disk. */
  const virtualFiles = new Map<string, string>();

  before(async () => {
    const wasm = await readFile(wasmPath);
    service = await createLanguageService({
      wasm,
      stdlibRoot,
      readFile: (path) => {
        if (virtualFiles.has(path)) {
          return virtualFiles.get(path);
        }
        try {
          return readFileSync(path, 'utf8');
        } catch {
          return undefined;
        }
      },
      console: {log: (message) => logs.push(message)},
    });
  });

  test('accepts valid source', async () => {
    assert.deepStrictEqual(await service.check(PATH, 'let _x = 42;'), []);
  });

  test('reports type errors with a position', async () => {
    const diagnostics = await service.check(PATH, 'let x: i32 = "hello";');
    const error = diagnostics.find((d) => d.severity === 'error');
    assert.ok(error, `expected an error in ${JSON.stringify(diagnostics)}`);
    assert.strictEqual(error.file, PATH);
    assert.strictEqual(error.line, 1);
    assert.match(error.message, /not assignable/);
    // The unused-variable warning rides along, so severity is per-diagnostic.
    assert.ok(diagnostics.some((d) => d.severity === 'warning'));
  });

  test('reports syntax errors with a file, position, and token length', async () => {
    const source =
      'export function main() {\n  let _x = 1\n  console.log("hi");\n}\n';
    const diagnostics = await service.check(PATH, source);
    assert.strictEqual(diagnostics.length, 1);
    const [error] = diagnostics;
    assert.strictEqual(error.severity, 'error');
    assert.strictEqual(error.file, PATH);
    assert.strictEqual(error.line, 3);
    assert.strictEqual(error.column, 3);
    assert.strictEqual(error.start, source.indexOf('console'));
    assert.strictEqual(error.length, 'console'.length);
    assert.strictEqual(
      error.message,
      "Expected ';' after variable declaration (got 'console')",
    );
  });

  test('reports multiple syntax errors in the same file', async () => {
    const source =
      'export function main() {\n  let _x = 1\n  let _y = 2\n  console.log("hi");\n}\n';
    const diagnostics = await service.check(PATH, source);
    const errors = diagnostics.filter((d) => d.severity === 'error');
    assert.strictEqual(
      errors.length,
      2,
      `expected 2 errors in ${JSON.stringify(diagnostics)}`,
    );
    assert.strictEqual(errors[0].line, 3);
    assert.match(errors[0].message, /Expected ';' after variable declaration/);
    assert.strictEqual(errors[1].line, 4);
    assert.match(errors[1].message, /Expected ';' after variable declaration/);
  });

  test('reports both syntax errors at the end of a block when semicolons are omitted', async () => {
    const source =
      'export function main() {\n  console.log("a")\n  console.log("b")\n}\n';
    const diagnostics = await service.check(PATH, source);
    const errors = diagnostics.filter((d) => d.severity === 'error');
    assert.strictEqual(
      errors.length,
      2,
      `expected 2 errors in ${JSON.stringify(diagnostics)}`,
    );
    assert.strictEqual(errors[0].line, 3);
    assert.match(errors[0].message, /Expected ';' after expression/);
    assert.strictEqual(errors[1].line, 4);
    assert.match(errors[1].message, /Expected ';' after expression/);
  });

  test('reports both syntax errors and type errors in the same file', async () => {
    const source =
      'export function main() {\n  let _x = \n  let _y: i32 = "hello";\n}\ntype U = String | i32;\n';
    const diagnostics = await service.check(PATH, source);
    const errors = diagnostics.filter((d) => d.severity === 'error');
    assert.strictEqual(
      errors.length,
      3,
      `expected 3 errors in ${JSON.stringify(diagnostics)}`,
    );
    assert.match(errors[0].message, /Unexpected token in expression/);
    assert.match(errors[1].message, /not assignable/);
    assert.match(
      errors[2].message,
      /cannot mix primitive types with reference types/,
    );
  });

  test('reports syntax errors in an imported module with its file and position', async () => {
    const depPath = '/test/broken_dep.zena';
    const depSource = 'export let a = 1;\nexport let b = ;\n';
    service.openDocument(depPath, depSource);
    try {
      const diagnostics = await service.check(
        PATH,
        "import { a } from './broken_dep.zena';\nlet _ = a;\n",
      );
      assert.strictEqual(diagnostics.length, 1);
      const [error] = diagnostics;
      assert.strictEqual(error.severity, 'error');
      assert.strictEqual(error.file, depPath);
      assert.strictEqual(error.line, 2);
      assert.strictEqual(error.column, 16);
      assert.strictEqual(error.start, depSource.lastIndexOf(';'));
      assert.strictEqual(error.length, 1);
    } finally {
      service.closeDocument(depPath);
    }
  });

  test('reports exactly one error for an illegal union type alias', async () => {
    const diagnostics = await service.check(PATH, 'type U = String | i32;\n');
    const errors = diagnostics.filter((d) => d.severity === 'error');
    assert.strictEqual(
      errors.length,
      1,
      `expected exactly 1 error in ${JSON.stringify(diagnostics)}`,
    );
    assert.strictEqual(errors[0].line, 1);
    assert.match(
      errors[0].message,
      /cannot mix primitive types with reference types/,
    );
  });

  test('reports errors for both earlier statements and illegal union aliases', async () => {
    const diagnostics = await service.check(
      PATH,
      'let _x: i32 = "hello";\ntype U = String | i32;\n',
    );
    const errors = diagnostics.filter((d) => d.severity === 'error');
    assert.strictEqual(
      errors.length,
      2,
      `expected exactly 2 errors in ${JSON.stringify(diagnostics)}`,
    );
    assert.strictEqual(errors[0].line, 1);
    assert.match(errors[0].message, /not assignable/);
    assert.strictEqual(errors[1].line, 2);
    assert.match(
      errors[1].message,
      /cannot mix primitive types with reference types/,
    );
  });

  test('resolves stdlib imports through the stdlib root', async () => {
    const diagnostics = await service.check(
      PATH,
      `import {OrderedHashMap} from 'zena:collections';\nlet _m = new OrderedHashMap<String, i32>();\n`,
    );
    assert.deepStrictEqual(diagnostics, []);
  });

  // A clean program must check clean all the way down. A warning in a
  // module it merely imports is still reported, with that module's `file`
  // and its line numbers — an embedder with one open document has nowhere
  // sensible to put it, so it lands on the wrong file's last line.
  test('a program awaiting zena:time reports nothing, in any file', async () => {
    const diagnostics = await service.check(
      PATH,
      `import {sleep, milliseconds} from 'zena:time';\n` +
        `export async function main() {\n` +
        `  await sleep(milliseconds(1));\n` +
        `}\n`,
    );
    assert.deepStrictEqual(diagnostics, []);
  });

  test('reports hover type information', async () => {
    const source = 'let greeting = 42;\nlet other = greeting;\n';
    const hover = await service.hover(
      PATH,
      source.indexOf('greeting;') + 1,
      source,
    );
    assert.ok(hover, 'expected hover info');
    assert.ok(
      `${hover.label}${hover.type}`.includes('i32'),
      `expected an i32 in ${JSON.stringify(hover)}`,
    );
  });

  test('proposes completions', async () => {
    const source = 'let s = "hello";\nlet _n = s.';
    const items = await service.completions(PATH, source.length, source);
    assert.ok(items.length > 0, 'expected completions');
    assert.ok(
      items.some((item) => item.label === 'startsWith'),
      'expected String members among the proposals',
    );
  });

  test('returns a document outline', async () => {
    const symbols = await service.documentSymbols(
      PATH,
      'class Point {\n  x: f64;\n  new(this.x);\n}\n',
    );
    assert.ok(symbols.length > 0, 'expected symbols');
    assert.strictEqual(symbols[0].name, 'Point');
  });

  test('compiles to a WebAssembly binary', async () => {
    const bytes = await service.compileToWasm(
      PATH,
      'export let main = (): i32 => 42;\n',
    );
    assert.ok(bytes, 'expected a binary');
    // \0asm
    assert.deepStrictEqual([...bytes.slice(0, 4)], [0x00, 0x61, 0x73, 0x6d]);
  });

  test('routes console output to the sink', async () => {
    logs.length = 0;
    const bytes = await service.compileToWasm(
      PATH,
      `export let main = () => {\n  console.log('from zena');\n};\n`,
    );
    assert.ok(bytes, 'expected a binary');
    // The sink is wired to the *service* instance, so nothing should arrive
    // from compiling alone — running the program is the embedder's job.
    assert.deepStrictEqual(logs, []);
  });

  test('runs snippet with top-level records and tuples', async () => {
    const source = `// Records are anonymous structures of named fields:
let origin = {x: 10.0, y: 20.0};

// Tuples are anonymous, ordered sets of values:
let point = (10.0, 20.0);

export let main = () => {
  console.log(\`x = \${origin.x}, y = \${origin.y}\`);
  console.log(\`p[0] = \${point[0]}, p[1] = \${point[1]}\`);
};
`;
    const docPath = 'main.zena';
    service.openDocument(docPath, source);
    const diags = await service.check(docPath, source);
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
    let programExports: WebAssembly.Exports | undefined;
    const output: string[] = [];
    const result = await instantiate(bytes, {
      console: {
        log_string: (strRef: unknown, length: number) => {
          const reader = createStringReader(programExports!);
          output.push(reader(strRef, length));
        },
      },
    });
    const instance = 'instance' in result ? result.instance : result;
    programExports = instance.exports;
    await run(instance);
    assert.deepStrictEqual(output, ['x = 10, y = 20', 'p[0] = 10, p[1] = 20']);
  });

  test('test basic mixin', async () => {
    const source = `mixin M {
  foo(): i32 {
    return 42;
  }
}

class C with M {}

export let main = (): i32 => {
  let c = new C();
  return c.foo();
};
`;
    const docPath = 'basic_mixin.zena';
    service.openDocument(docPath, source);
    const diags = (await service.check(docPath, source)).filter(
      (d) => d.severity === 'error',
    );
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
  });

  test('website mixins and interfaces example', async () => {
    const source = `interface Animal {
  speak(): void;
}

mixin Friendly {
  greet(name: String): void {
    console.log(\`Hello, \${name}!\`);
  }
}

class Dog with Friendly implements Animal {
  speak(): void {
    console.log('Woof');
  }
}

export let main = () => {
  let dog = new Dog();
  dog.speak();
  dog.greet('Zena');
};
`;
    const docPath = 'dog_friendly.zena';
    service.openDocument(docPath, source);
    const diags = (await service.check(docPath, source)).filter(
      (d) => d.severity === 'error',
    );
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
  });

  test('website sealed classes example', async () => {
    const source = `sealed class Expr {
  case Lit(value: i32)
  case Add(left: Expr, right: Expr)
  case Neg(operand: Expr)
}

let eval = (e: Expr): i32 => match (e) {
  case Lit {value}: value
  case Add {left, right}: eval(left) + eval(right)
  case Neg {operand}: -eval(operand)
};

export let main = () => {
  let expr = new Add(new Lit(2), new Neg(new Lit(5)));
  console.log(\`\${eval(expr)}\`);
};
`;
    const docPath = 'sealed_classes.zena';
    service.openDocument(docPath, source);
    const diags = (await service.check(docPath, source)).filter(
      (d) => d.severity === 'error',
    );
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
  });

  test('website pattern matching example', async () => {
    const source = `sealed class Shape {
  case Circle(radius: f64)
  case Rect(width: f64, height: f64)
}

// Guards run after the pattern matches; \`_\` is the wildcard.
let describe = (shape: Shape): String => match (shape) {
  case Circle {radius} if radius > 10.0: 'a large circle'
  case Circle: 'a circle'
  case Rect {width, height} if width == height: 'a square'
  case _: 'a rectangle'
};

export let main = () => {
  console.log(describe(new Circle(20.0)));
  console.log(describe(new Circle(5.0)));
  console.log(describe(new Rect(3.0, 3.0)));
  console.log(describe(new Rect(4.0, 5.0)));
};
`;
    const docPath = 'pattern_matching.zena';
    service.openDocument(docPath, source);
    const diags = (await service.check(docPath, source)).filter(
      (d) => d.severity === 'error',
    );
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
  });

  test('website modules example (multi-file)', async () => {
    const mathSource = `export let add = (a: i32, b: i32): i32 => a + b;
export let greet = (name: String): String => {
  return 'Hello ' + name + '!';
};
`;
    const mainSource = `import { add, greet } from './math.zena';

export let main = () => {
  console.log(greet('Zena Developer'));
  console.log(\`1 + 2 = \${add(1, 2)}\`);
};
`;
    service.openDocument('math.zena', mathSource);
    service.openDocument('main.zena', mainSource);
    const diags = (await service.check('main.zena', mainSource)).filter(
      (d) => d.severity === 'error',
    );
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm('main.zena', mainSource);
    assert.ok(bytes, 'expected a binary');
  });

  test('website regular expressions example', async () => {
    const source = `import {regex} from 'zena:regex';

export let main = () => {
  // The \`regex\` template tag takes raw text — no double-escaped backslashes.
  let pattern = regex\`^[a-z]+$\`;
  console.log(\`\${pattern.test('hello')}\`);
  console.log(\`\${pattern.test('Hello')}\`);
};
`;
    const docPath = 'regex_example.zena';
    service.openDocument(docPath, source);
    const diags = await service.check(docPath, source);
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
  });

  test('test interface only', async () => {
    const source = `interface Animal {
  speak(): void;
}

class Dog implements Animal {
  speak(): void {
    console.log('Woof');
  }
}

export let main = () => {
  let dog = new Dog();
  dog.speak();
};
`;
    const docPath = 'interface_only.zena';
    service.openDocument(docPath, source);
    const diags = (await service.check(docPath, source)).filter(
      (d) => d.severity === 'error',
    );
    assert.strictEqual(
      diags.length,
      0,
      `Unexpected diagnostics: ${JSON.stringify(diags)}`,
    );
    const bytes = await service.compileToWasm(docPath, source);
    assert.ok(bytes, 'expected a binary');
  });

  test('formats source', async () => {
    const formatted = service.format('let    x=1;');
    assert.ok(formatted.includes('let x = 1;'), formatted);
  });

  test('format returns source unchanged when syntax is invalid', () => {
    const broken = 'let x = ;;;';
    assert.strictEqual(service.format(broken), broken);
  });

  test('an open document shadows the file reader until closed', async () => {
    const path = '/virtual/only.zena';
    virtualFiles.set(path, 'let x: i32 = "from disk";');

    service.openDocument(path, 'let _ok = 1;');
    assert.deepStrictEqual(await service.check(path), []);

    service.closeDocument(path);
    assert.ok(
      (await service.check(path)).some((d) => d.severity === 'error'),
      'expected the reader’s copy to be checked once the document was closed',
    );
  });

  test('closing an imported document invalidates cache and reports missing module error', async () => {
    const mathPath = '/test/math.zena';
    const mainPath = '/test/main_import.zena';

    service.openDocument(
      mathPath,
      'export let add = (a: i32, b: i32): i32 => a + b;',
    );
    const diagsBefore = await service.check(
      mainPath,
      "import { add } from './math.zena';\nexport let main = () => add(1, 2);",
    );
    assert.deepStrictEqual(diagsBefore, []);

    service.closeDocument(mathPath);
    const diagsAfter = await service.check(
      mainPath,
      "import { add } from './math.zena';\nexport let main = () => add(1, 2);",
    );
    assert.ok(
      diagsAfter.some(
        (d) =>
          d.severity === 'error' &&
          d.line === 1 &&
          d.message.includes("Library not found: './math.zena'"),
      ),
      `Expected Library not found error on line 1, got: ${JSON.stringify(diagsAfter)}`,
    );

    const bytes = await service.compileToWasm(
      mainPath,
      "import { add } from './math.zena';\nexport let main = () => add(1, 2);",
    );
    assert.strictEqual(
      bytes,
      null,
      'compileToWasm should return null when dependency is missing',
    );
  });
});

suite('createVirtualFileReader', () => {
  const files = {
    '/stdlib/string.zena': 'string source',
    '/stdlib/collections/index.zena': 'collections source',
  };
  const read = createVirtualFileReader(files);

  test('finds an exact path', () => {
    assert.strictEqual(read('/stdlib/string.zena'), 'string source');
  });

  test('adds a missing leading slash', () => {
    assert.strictEqual(read('stdlib/string.zena'), 'string source');
  });

  test('maps a zena: specifier under the stdlib root', () => {
    assert.strictEqual(read('zena:string'), 'string source');
  });

  test('falls back to a directory index', () => {
    assert.strictEqual(read('zena:collections'), 'collections source');
  });

  test('returns undefined for an unknown path', () => {
    assert.strictEqual(read('/nope.zena'), undefined);
  });
});

suite('@zena-lang/compiler primary exports and bundled stdlib', () => {
  test('exposes createCompiler, ZenaCompiler, compilerWasmUrl, stdlibUrl, and language-service aliases', () => {
    assert.strictEqual(createLanguageService, createCompiler);
    assert.strictEqual(ZenaLanguageService, ZenaCompiler);
    assert.strictEqual(lspWasmUrl, compilerWasmUrl);
    assert.ok(compilerWasmUrl.endsWith('/compiler.wasm'));
    assert.ok(stdlibUrl.endsWith('/stdlib/'));
  });

  test('createCompiler() with zero options loads compiler.wasm and reads individual stdlib files from disk', async () => {
    const compiler = await createCompiler();
    assert.ok(compiler instanceof ZenaCompiler);
    const source = [
      "import { GrowableArray } from 'zena:core';",
      "import { OrderedHashMap } from 'zena:collections';",
      'export let main = (): i32 => {',
      '  let list = new GrowableArray<i32>();',
      '  let map = new OrderedHashMap<String, i32>();',
      '  map["answer"] = 42;',
      '  list.push(map["answer"]);',
      '  return list[0];',
      '};',
      '',
    ].join('\n');
    const diags = await compiler.check('/virtual/app.zena', source);
    assert.deepStrictEqual(
      diags.filter((d) => d.severity === 'error'),
      [],
    );
    const bytes = await compiler.compileToWasm('/virtual/app.zena', source);
    assert.ok(bytes && bytes.byteLength > 0);
  });

  test('compileToWasm honors optLevel (0, 1, 2) and -O2 produces smaller output than -O0', async () => {
    const compiler = await createCompiler();
    const source = [
      'function double(n: i32) { return n + n; }',
      'function sum(items: Array<i32>) {',
      '  var total = 0;',
      '  for (let x in items) {',
      '    total += double(x);',
      '  }',
      '  return total;',
      '}',
      'export function main(): i32 {',
      '  let arr = new Array<i32>();',
      '  arr.push(10);',
      '  arr.push(11);',
      '  return sum(arr);',
      '}',
      '',
    ].join('\n');
    const o0 = await compiler.compileToWasm('/virtual/opt.zena', source, {
      optLevel: 0,
    });
    const o1 = await compiler.compileToWasm('/virtual/opt.zena', source, {
      optLevel: 1,
    });
    const o2 = await compiler.compileToWasm('/virtual/opt.zena', source, {
      optLevel: 2,
    });
    assert.ok(o0 && o0.byteLength > 0);
    assert.ok(o1 && o1.byteLength > 0);
    assert.ok(o2 && o2.byteLength > 0);
    assert.ok(
      o2.byteLength < o0.byteLength,
      `expected -O2 (${o2.byteLength}B) to be smaller than -O0 (${o0.byteLength}B)`,
    );
  });

  test('createCompiler({target: "zena-component"}) synthesizes bundled WIT modules and resolves workspace packages', async () => {
    const standalone = await createCompiler({target: 'zena-component'});
    const fetchDiags = await standalone.check(
      '/virtual/fetch_app.zena',
      "import { fetch } from 'zena:fetch';\nexport function check(s: String): String { let _ = fetch; return s; }\n",
    );
    assert.deepStrictEqual(
      fetchDiags.filter((d) => d.severity === 'error'),
      [],
    );

    const list = createVirtualDirReader({
      '/stdlib/wit/cli.wit': 'package wasi:cli@0.3.0;',
      '/stdlib/wit/http.wit': 'package wasi:http@0.3.0;',
    });
    assert.deepStrictEqual(list('/stdlib/wit'), ['cli.wit', 'http.wit']);

    const wasm = await readFile(wasmPath);
    const repoRoot = resolve(__dirname, '../../..');
    const wsService = await createCompiler({
      wasm,
      stdlibRoot,
      target: 'zena-component',
      workspaceRoot: repoRoot,
      readFile: (p) => {
        try {
          return readFileSync(p, 'utf8');
        } catch {
          return undefined;
        }
      },
      listDir: (p) => {
        try {
          return readdirSync(p);
        } catch {
          return undefined;
        }
      },
    });

    const dnsPath = resolve(repoRoot, 'packages/google-cloud/src/dns.zena');
    const dnsSrc = readFileSync(dnsPath, 'utf8');
    const dnsDiags = await wsService.check(dnsPath, dnsSrc);
    assert.deepStrictEqual(
      dnsDiags.filter((d) => d.severity === 'error'),
      [],
    );

    const credOffset = dnsSrc.indexOf('import {Credentials}') + 8;
    const credDef = await wsService.definition(dnsPath, credOffset);
    assert.ok(credDef);
    assert.strictEqual(
      credDef.file,
      resolve(repoRoot, 'packages/protobuf/src/runtime.zena'),
    );

    const strOffset = dnsSrc.indexOf('name: String') + 6;
    const strDef = await wsService.definition(dnsPath, strOffset);
    assert.ok(strDef);
    assert.strictEqual(strDef.file, resolve(stdlibRoot, 'core/string.zena'));

    const strHover = await wsService.hover(dnsPath, strOffset);
    assert.ok(strHover);
    assert.match(strHover.doc, /immutable sequence of characters/i);

    const strFile = resolve(stdlibRoot, 'core/string.zena');
    const strDiags = await wsService.check(
      strFile,
      readFileSync(strFile, 'utf8'),
    );
    assert.deepStrictEqual(
      strDiags.filter((d) => d.severity === 'error'),
      [],
    );

    // Checking another entry (`core/string.zena`) must NOT evict `dns.zena`'s
    // checked state: hovering in `dns.zena` without re-checking it still works!
    const dnsHoverAfterOtherTab = await wsService.hover(dnsPath, strOffset);
    assert.ok(
      dnsHoverAfterOtherTab,
      'expected hover in previously checked tab to stay live after checking another tab',
    );
    assert.match(
      dnsHoverAfterOtherTab.doc,
      /immutable sequence of characters/i,
    );

    // `lsp.zena` imports `zena:js`: even though `wsService` defaults to
    // `zena-component`, `LanguageService` auto-selects `zena-js` for `lsp.zena`
    // while keeping `dns.zena` live on `zena-component`!
    const lspPath = resolve(repoRoot, 'packages/language-service/src/lsp.zena');
    const lspSrc = readFileSync(lspPath, 'utf8');
    const lspDiags = await wsService.check(lspPath, lspSrc);
    assert.deepStrictEqual(
      lspDiags.filter((d) => d.severity === 'error'),
      [],
      `expected lsp.zena to check with 0 errors via auto-selected zena-js target, got ${JSON.stringify(lspDiags.filter((d) => d.severity === 'error'))}`,
    );

    const toPromiseOff = lspSrc.indexOf('toPromise') + 2;
    const toPromiseDef = await wsService.definition(lspPath, toPromiseOff);
    assert.ok(toPromiseDef, 'expected definition for toPromise in lsp.zena');
    assert.strictEqual(
      toPromiseDef.file,
      resolve(stdlibRoot, 'js/promise.zena'),
    );

    const toPromiseHover = await wsService.hover(lspPath, toPromiseOff);
    assert.ok(toPromiseHover, 'expected hover for toPromise in lsp.zena');

    // And `dns.zena` (`zena-component`) remains live simultaneously!
    const dnsStillLive = await wsService.hover(dnsPath, strOffset);
    assert.ok(dnsStillLive);

    // JS-target stdlib files (`core/string-js.zena`) also check cleanly directly.
    const strJsFile = resolve(stdlibRoot, 'core/string-js.zena');
    const strJsDiags = await wsService.check(
      strJsFile,
      readFileSync(strJsFile, 'utf8'),
    );
    assert.deepStrictEqual(
      strJsDiags.filter((d) => d.severity === 'error'),
      [],
    );
  });

  test('parser recovery terminates quickly on unclosed block followed by function signature', async () => {
    // Regression test: previously, a stray `): anyref {` after a line break
    // inside an unclosed function body caused `#parsePrimary` +
    // `#parseExpressionStatement` to spin forever without advancing `#current`.
    const malformed = [
      'export function init(stdlibRoot: String): anyref {',
      '  return stdlibRoot;',
      '}',
      '',
      'async function initService(stdlibRoot: String): Future<void> {',
      '/**',
      ' * Partial merge doc comment.',
      ' */',
      'export function initWithOptions(',
      '  stdlibRoot: String,',
      '  target: String,',
      '): anyref {',
      '  return stdlibRoot;',
      '}',
      '',
    ].join('\n');

    const standalone = await createCompiler({target: 'zena-component'});
    const start = performance.now();
    const diags = await standalone.check('/broken_merge.zena', malformed);
    const elapsedMs = performance.now() - start;
    assert.ok(
      diags.some((d) => d.severity === 'error'),
      'expected syntax errors to be reported',
    );
    assert.ok(
      elapsedMs < 2000,
      `expected recovery check to complete quickly, took ${elapsedMs.toFixed(1)}ms`,
    );
  });

  test('compiles a zena-component binary via compileToComponent', async () => {
    const compCompiler = await createCompiler({target: 'zena-component'});
    const bytes = await compCompiler.compileToComponent(
      '/hello_comp.zena',
      'export function main(): void {\n  console.log("hi");\n}\n',
      {target: 'zena-component'},
    );
    assert.ok(bytes, 'expected component bytes');
    // Wasm Component header: \0asm + version 0x0d 0x00 + layer 0x01 0x00
    assert.deepStrictEqual(
      [...bytes.slice(0, 8)],
      [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00],
    );
  });

  test('compiles a ZenaFX component against a declared WIT world', async () => {
    const repoRoot = resolve(__dirname, '../../..');
    const stdlibRoot = resolve(repoRoot, 'packages/stdlib/zena');
    const fxCompiler = await createCompiler({
      target: 'component',
      stdlibRoot,
      stdlibUrl: null,
      workspaceRoot: repoRoot,
      readFile: (path) => {
        try {
          return readFileSync(path, 'utf8');
        } catch {
          return undefined;
        }
      },
      listDir: (path) => {
        try {
          return readdirSync(path);
        } catch {
          return undefined;
        }
      },
    });
    const buttonPath = resolve(repoRoot, 'examples/zenafx/button/main.zena');
    const buttonSrc = readFileSync(buttonPath, 'utf8');
    const buttonWit = readFileSync(
      resolve(repoRoot, 'examples/zenafx/button.wit'),
      'utf8',
    );
    const bytes = await fxCompiler.compileToComponent(buttonPath, buttonSrc, {
      target: 'component',
      witSource: buttonWit,
      worldName: 'app',
    });
    assert.ok(bytes, 'expected ZenaFX component bytes');
    assert.deepStrictEqual(
      [...bytes.slice(0, 8)],
      [0x00, 0x61, 0x73, 0x6d, 0x0d, 0x00, 0x01, 0x00],
    );
  });
});
