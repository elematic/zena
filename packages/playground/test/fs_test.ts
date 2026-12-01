import {describe, it} from 'node:test';
import assert from 'node:assert/strict';
import {readFile} from 'node:fs/promises';
import {fileURLToPath} from 'node:url';
import {
  compilerWasmUrl,
  createCompiler,
  createVirtualFileReader,
} from '@zena-lang/compiler';
import {createStringReader, instantiate, run} from '@zena-lang/runtime';
import STDLIB_FILES from '../src/stdlib-data.json' with {type: 'json'};

const runPlaygroundSnippet = async (
  source: string,
  files: Record<string, string>,
): Promise<string[]> => {
  const wasmBytes = await readFile(fileURLToPath(compilerWasmUrl));
  const compiler = await createCompiler({
    wasm: wasmBytes,
    readFile: createVirtualFileReader(STDLIB_FILES as Record<string, string>),
  });

  compiler.openDocument('main.zena', source);
  const diagnostics = (await compiler.check('main.zena', source)).filter(
    (d) => d.severity === 'error',
  );
  assert.strictEqual(
    diagnostics.length,
    0,
    `Unexpected compiler errors: ${JSON.stringify(diagnostics)}`,
  );

  const bytes = await compiler.compileToWasm('main.zena', source);
  assert.ok(bytes, 'expected compiled wasm bytes');

  const logs: string[] = [];
  let exports: WebAssembly.Exports | undefined;
  let readStr: ((ref: unknown, len: number) => string) | undefined;
  const log = (ref: unknown, len: number) => {
    if (!exports) return;
    readStr ??= createStringReader(exports);
    logs.push(readStr(ref, len));
  };

  const result = await instantiate(bytes, {
    files,
    console: {
      log_string: log,
      info_string: log,
      warn_string: log,
      error_string: log,
      debug_string: log,
    },
  });
  const instance = 'instance' in result ? result.instance : result;
  exports = instance.exports;
  await run(instance);
  return logs;
};

describe('playground zena:fs host support', () => {
  it('reads text files passed in instantiate({files}) and supports writeFile/exists', async () => {
    const source = `
import {exists, readFile, writeFile} from 'zena:fs';

export async function main() {
  let content = await readFile('input.txt');
  console.log(\`read:\${content.trim()}\`);
  console.log(\`hasInput:\${await exists('input.txt')}\`);
  console.log(\`hasOut:\${await exists('out.txt')}\`);
  await writeFile('out.txt', 'written');
  console.log(\`out:\${await readFile('out.txt')}\`);
}
`;
    const logs = await runPlaygroundSnippet(source, {
      'main.zena': source,
      'input.txt': 'hello world\n',
    });
    assert.deepStrictEqual(logs, [
      'read:hello world',
      'hasInput:true',
      'hasOut:false',
      'out:written',
    ]);
  });

  it('runs a Day 1 frequency-counting program reading from input.txt', async () => {
    const source = `
import {parseI64} from 'zena:core';
import {readFile} from 'zena:fs';
import {join} from 'zena:string';

export async function main() {
  let input = await readFile('input.txt');
  let counts = new Map<i64, i32>();
  for (let line in input.split('\\n')) {
    let trimmed = line.trim();
    if (!trimmed.isEmpty) {
      if (let (true, id) = parseI64(trimmed)) {
        counts.update(id, (n) => n + 1, () => 1);
      }
    }
  }
  let top = counts.toArray().sorted((a, b) => b.value - a.value)[..3];
  console.log(top.map((e) => \`\${e.key}: \${e.value}\`) |> join($, ', '));
  console.log(\`Part 1: \${top.fold(1 as i64, (p, {key}) => p * key)}\`);
}
`;
    const input = [
      '57',
      '57',
      '55',
      '57',
      '76',
      '78',
      '57',
      '45',
      '43',
      '78',
      '43',
      '76',
      '43',
      '78',
      '57',
      '45',
      '57',
      '76',
      '43',
      '43',
      '76',
    ].join('\n');

    const logs = await runPlaygroundSnippet(source, {
      'main.zena': source,
      'input.txt': input,
    });
    assert.deepStrictEqual(logs, ['57: 6, 43: 5, 76: 4', 'Part 1: 186276']);
  });
});
