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

const aoc2026Url = (filename: string) =>
  new URL(`../../website/src/_includes/aoc-2026/${filename}`, import.meta.url);

const runPlaygroundSnippet = async (
  source: string,
  files: Record<string, string>,
  {allowWarnings = false} = {},
): Promise<string[]> => {
  const wasmBytes = await readFile(fileURLToPath(compilerWasmUrl));
  const compiler = await createCompiler({
    wasm: wasmBytes,
    readFile: createVirtualFileReader(STDLIB_FILES as Record<string, string>),
  });

  for (const [path, fileSource] of Object.entries(files)) {
    if (path.endsWith('.zena')) {
      compiler.openDocument(path, fileSource);
    }
  }
  compiler.openDocument('main.zena', source);
  const allDiagnostics = await compiler.check('main.zena', source);
  const diagnostics = allowWarnings
    ? allDiagnostics.filter((d) => d.severity === 'error')
    : allDiagnostics;
  assert.strictEqual(
    diagnostics.length,
    0,
    `Unexpected compiler diagnostics: ${JSON.stringify(diagnostics)}`,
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

const runAocSolution = async (
  dayFile: string,
  input: string,
): Promise<string[]> => {
  const [mainSource, timerSource] = await Promise.all([
    readFile(aoc2026Url(dayFile), 'utf8'),
    readFile(aoc2026Url('timer.zena'), 'utf8'),
  ]);
  const logs = await runPlaygroundSnippet(mainSource, {
    'main.zena': mainSource,
    'timer.zena': timerSource,
    'input.txt': input,
  });
  return logs.flatMap((line) => line.split('\n'));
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

  it('runs AoC solutions with imported timer.zena helper', async () => {
    const timerSource = await readFile(aoc2026Url('timer.zena'), 'utf8');
    const mainSource = `
import {readFile} from 'zena:fs';
import {time} from './timer.zena';

function part1(input: String): i32 {
  return input.trim().length;
}

export async function main() {
  let input = await readFile('input.txt');
  let (p1, t1) = time(() => part1(input));
  console.log(\`Part 1: \${p1} (\${t1})\`);
}
`;
    const logs = await runPlaygroundSnippet(mainSource, {
      'main.zena': mainSource,
      'timer.zena': timerSource,
      'input.txt': 'obbvb\n',
    });
    assert.strictEqual(logs.length, 1);
    assert.match(logs[0], /^Part 1: 5 \(.+\)$/);
  });

  it('runs the Day 1 Dusty Shed Part 1 and Part 2 solutions against the example', async () => {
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

    const logs = await runAocSolution('day-01.zena', input);
    assert.match(logs[0], /^Parse: .+$/);
    assert.match(logs[1], /^Part 1: 186276 \(.+\)$/);
    assert.match(logs[2], /^Part 2: 193050 \(.+\)$/);
  });

  it('runs the Day 2 Fulminating Farmland Part 1 and Part 2 solutions against all examples', async () => {
    for (const [input, expectedPart1] of [
      ['obbvb\n', 16],
      ['roygbv', 11],
      ['vbgyor', 30],
      ['vvvvvv', 35],
    ] as const) {
      const logs = await runAocSolution('day-02.zena', input);
      assert.match(logs[1], new RegExp(`^Part 1: ${expectedPart1} \\(.+\\)$`));
    }

    for (const [input, expectedPart2] of [
      ['rybryb\n', 32],
      ['vrvbvg', 33],
      ['groovyyoyo', 55],
      ['roygbvroygbvroygbv', 103],
    ] as const) {
      const logs = await runAocSolution('day-02.zena', input);
      assert.match(logs[2], new RegExp(`^Part 2: ${expectedPart2} \\(.+\\)$`));
    }
  });

  it('runs the Day 3 Foggy Forest Part 1 and Part 2 solutions against examples', async () => {
    for (const [input, expectedP1, expectedP2] of [
      ['#.###\n.##.#\n##.##\n.#.#.\n.##.#\n', 1, 5],
      ['#..#..#\n.......\n.......\n#..#..#\n.......\n.......\n#..#..#\n', 5, 6],
      ['#####\n#####\n#####\n#####\n#####\n', 30, 50],
      [
        '#######\n#######\n#######\n#######\n#######\n#######\n#######\n',
        91,
        196,
      ],
    ] as const) {
      const lines = await runAocSolution('day-03.zena', input);
      assert.match(lines[0], /^Parse: .+$/);
      assert.match(lines[1], new RegExp(`^Part 1: ${expectedP1} \\(.+\\)$`));
      assert.match(lines[2], new RegExp(`^Part 2: ${expectedP2} \\(.+\\)$`));
    }
  });

  it('runs the Day 4 Perilous Pier Part 1 and Part 2 solutions against examples', async () => {
    for (const [input, expectedP1, expectedP2] of [
      ['rgbrgbrgbr\n', 3, 3],
      ['?rv\n', 2, 2],
      ['o??v???y\n', 5, 5],
      ['??bg?v??\n', 4, 4],
      ['??b?????\n', 1, 1],
      ['???\n', 1, 1],
      [
        'rro??\n?g\n?g???\n??r?????\n??g?\n??\nyy?v?o\n???v\nb?g??\n?y??v?or\n????r?o\n??\n?????\n?r??v?r\n',
        31,
        16,
      ],
    ] as const) {
      const logs = await runAocSolution('day-04.zena', input);
      assert.match(logs[1], new RegExp(`^Part 1: ${expectedP1} \\(.+\\)$`));
      assert.match(logs[2], new RegExp(`^Part 2: ${expectedP2} \\(.+\\)$`));
    }
    const p1Logs = await runAocSolution(
      'day-04.zena',
      'rgbrgbrgbr\n?rv\no??v???y\n??bg?v??\n??b?????\n???\n',
    );
    assert.match(p1Logs[1], /^Part 1: 16 \(.+\)$/);
  });

  it('runs the Day 5 Rhythmic Factory Part 1 and Part 2 solutions against examples', async () => {
    const logs = await runAocSolution(
      'day-05.zena',
      '[9] [*9] [/2] [1->9] [oct] [bksp]\n',
    );
    assert.match(logs[0], /^Parse: .+$/);
    assert.match(logs[1], /^Part 1: 4268 \(.+\)$/);
    assert.match(logs[2], /^Part 2: 35332647 \(.+\)$/);

    // Verify 4-digit cap blocks 8192 * 2 = 16384 while keeping 0, 4096, 8192.
    const capLogs = await runAocSolution('day-05.zena', '[4096] [*2]\n');
    assert.match(capLogs[2], /^Part 2: 12288 \(.+\)$/);
  });

  it('runs the Day 6 Obscured Airfield Part 1 and Part 2 solutions against the example', async () => {
    const logs = await runAocSolution(
      'day-06.zena',
      '7-8\n6-9,8\n1-4,6\n5-7,6,2\n9-2,4\n3-1\n8-3\n',
    );
    assert.match(logs[0], /^Parse: .+$/);
    assert.match(logs[1], /^Part 1: 6 \(.+\)$/);
    assert.match(logs[2], /^Part 2: 12,22 \(.+\)$/);
  });

  it('runs the Day 7 Lava Flows Part 1 and Part 2 solutions against examples and coupled equations', async () => {
    const exampleLogs = await runAocSolution(
      'day-07.zena',
      [
        'A is at 10606,13707',
        'B is +17,-161 from A',
        'C is -91,+60 from D',
        'E is at 10379,13888',
        'G is +0,-0 from H',
        'SHOVEL is between F and C',
        'F is at 9960,13817',
        'D is between E and B',
        '',
      ].join('\n'),
    );
    assert.match(exampleLogs[0], /^Parse: .+$/);
    assert.match(exampleLogs[1], /^Solve: .+$/);
    assert.match(exampleLogs[2], /^Part 1: 10185,13797 \(.+\)$/);
    assert.match(exampleLogs[3], /^Part 2: \(not in input\) \(.+\)$/);

    // Exercises reverse deductions, cyclic noise, aliasing (`NP` from both `X`
    // and `T1`), and a coupled trisection (`T1 = (P + T2)/2`, `T2 = (T1 + Q)/2`).
    const coupledLogs = await runAocSolution(
      'day-07.zena',
      [
        'U is +1,+1 from V',
        'V is -1,-1 from U',
        'M is at 5,10',
        'A is at 2,4',
        'M is between A and B',
        'N is at -10,-20',
        'N is between C and B',
        'C is +3,-5 from SHOVEL',
        'P is at 0,0',
        'Q is at 9,15',
        'T1 is between P and T2',
        'T2 is between T1 and Q',
        'NP is +7,-216 from X',
        'NP is +7,-216 from T1',
        '',
      ].join('\n'),
    );
    assert.match(coupledLogs[2], /^Part 1: -31,-51 \(.+\)$/);
    assert.match(coupledLogs[3], /^Part 2: 3,5 \(.+\)$/);
  });

  it('runs the Day 8 Word Pass Part 1 and Part 2 solutions against the example and large offsets', async () => {
    const exampleLogs = await runAocSolution(
      'day-08.zena',
      'Seed: abcde\nPassword start: 60\nPassword length: 8\n',
    );
    assert.match(exampleLogs[0], /^Parse: .+$/);
    assert.match(exampleLogs[1], /^Part 1: dceacbed \(.+\)$/);
    assert.match(exampleLogs[2], /^Part 2: edebcaac \(.+\)$/);

    const hugeLogs = await runAocSolution(
      'day-08.zena',
      'Seed: abcdefghij\nPassword start: 1000000000000000\nPassword length: 16\n',
    );
    assert.match(hugeLogs[1], /^Part 1: jihgfeajihgfbcaj \(.+\)$/);
  });
});
