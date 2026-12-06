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

  for (const [path, fileSource] of Object.entries(files)) {
    if (path.endsWith('.zena')) {
      compiler.openDocument(path, fileSource);
    }
  }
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
  let ids = input.split('\\n').filterMap((line) => parseI64(line.trim()));

  let counts = new Map<i64, i32>();
  for (let id in ids) {
    counts.update(id, (n) => n + 1, () => 1);
  }
  let top = counts.toArray().sorted((a, b) => b.value - a.value)[..3];
  let product = top.fold(1 as i64, (product, {key}) => product * key);

  console.log(top.map((e) => \`\${e.key}: \${e.value}\`) |> join($, ', '));
  console.log(\`Part 1: \${product}\`);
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

  it('runs the Day 2 Fulminating Farmland Part 1 and Part 2 solutions against all examples', async () => {
    const source = `
import {readFile} from 'zena:fs';

let colors = {'r' => 0, 'o' => 1, 'y' => 2, 'g' => 3, 'b' => 4, 'v' => 5};

function part1(steps: GrowableArray<i32>): i32 {
  var pos = 0;
  var distance = 0;
  for (let next in steps) {
    let step = (next - pos + 6) % 6;
    distance += if (step == 0) 6 else step;
    pos = next;
  }
  return distance;
}

function part2(steps: GrowableArray<i32>): i32 {
  let counts = new Array.fixed(6, 0);
  for (let color in steps) {
    counts[color] += 1;
  }
  var pos = 0;
  var distance = 0;
  var remaining = steps.length;
  while (remaining > 0) {
    for (var d = 6; d >= 1; d -= 1) {
      let next = (pos + d) % 6;
      if (counts[next] > 0) {
        distance += d + (counts[next] - 1) * 6;
        remaining -= counts[next];
        counts[next] = 0;
        pos = next;
        break;
      }
    }
  }
  return distance;
}

export async function main() {
  let input = await readFile('input.txt');
  let steps = input.toArray().filterMap((ch) => colors.get(ch));
  console.log(\`Part 1: \${part1(steps)}\`);
  console.log(\`Part 2: \${part2(steps)}\`);
}
`;
    for (const [input, expectedPart1] of [
      ['obbvb\n', 'Part 1: 16'],
      ['roygbv', 'Part 1: 11'],
      ['vbgyor', 'Part 1: 30'],
      ['vvvvvv', 'Part 1: 35'],
    ]) {
      const logs = await runPlaygroundSnippet(source, {
        'main.zena': source,
        'input.txt': input,
      });
      assert.strictEqual(logs[0], expectedPart1);
    }

    for (const [input, expectedPart2] of [
      ['rybryb\n', 'Part 2: 32'],
      ['vrvbvg', 'Part 2: 33'],
      ['groovyyoyo', 'Part 2: 55'],
      ['roygbvroygbvroygbv', 'Part 2: 103'],
    ]) {
      const logs = await runPlaygroundSnippet(source, {
        'main.zena': source,
        'input.txt': input,
      });
      assert.strictEqual(logs[1], expectedPart2);
    }
  });

  it('runs AoC solutions with imported timer.zena helper', async () => {
    const timerSource = `
import {monotonic, Duration} from 'zena:time';
import {div} from 'zena:math';

export function formatDuration(d: Duration): String {
  let ns = d as i64;
  if (ns <= (0 as i64)) {
    return '0 µs';
  }
  if (ns < (1000 as i64)) {
    return \`\${ns} ns\`;
  }
  if (ns < (1000000 as i64)) {
    let us = div(ns, 1000 as i64);
    return \`\${us} µs\`;
  }
  if (ns < (1000000000 as i64)) {
    let tenths = div(ns, 100000 as i64);
    let whole = div(tenths, 10 as i64);
    let frac = tenths % (10 as i64);
    return \`\${whole}.\${frac} ms\`;
  }
  let hundredths = div(ns, 10000000 as i64);
  let whole = div(hundredths, 100 as i64);
  let frac = hundredths % (100 as i64);
  let pad = if (frac < (10 as i64)) '0' else '';
  return \`\${whole}.\${pad}\${frac} s\`;
}

export let time = <T>(fn: () => T): (T, String) => {
  let start = monotonic();
  let result = fn();
  let elapsed = monotonic() - start;
  return (result, formatDuration(elapsed));
};
`;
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

  it('runs the Day 3 Foggy Forest Part 1 and Part 2 solutions against examples', async () => {
    const timerSource = `
import {monotonic, Duration} from 'zena:time';
import {div} from 'zena:math';

export function formatDuration(d: Duration): String {
  let ns = d as i64;
  if (ns <= (0 as i64)) { return '0 µs'; }
  if (ns < (1000 as i64)) { return \`\${ns} ns\`; }
  if (ns < (1000000 as i64)) { return \`\${div(ns, 1000 as i64)} µs\`; }
  let tenths = div(ns, 100000 as i64);
  return \`\${div(tenths, 10 as i64)}.\${tenths % (10 as i64)} ms\`;
}

export function time<T>(fn: () => T): (T, String) {
  let start = monotonic();
  let result = fn();
  let elapsed = monotonic() - start;
  return (result, formatDuration(elapsed));
}
`;
    const mainSource = `
import {readFile} from 'zena:fs';
import {min} from 'zena:math';
import {time} from './timer.zena';

final class Grid {
  rows: i32;
  cols: i32;
  #trees: FixedArray<boolean>;

  new(this.rows, this.cols, this.#trees) {}

  hasTree(r: i32, c: i32): boolean {
    return this.#trees[r * this.cols + c];
  }
}

function parseGrid(input: String) {
  let lines = input.trim().split('\\n');
  let rows = lines.length;
  let cols = if (rows > 0) lines[0].trim().utf16.length else 0;
  let trees = new Array.fixed(rows * cols, false);
  let treeChar = '#'.utf16[0];
  for (let r in 0..rows) {
    let units = lines[r].trim().utf16;
    let offset = r * cols;
    for (let c in 0..cols) {
      trees[offset + c] = units[c] == treeChar;
    }
  }
  return new Grid(rows, cols, trees);
}

function part1(grid: Grid) {
  var count = 0;
  for (let r in 0..grid.rows) {
    for (let c in 0..grid.cols) {
      if (!grid.hasTree(r, c)) {
        continue;
      }
      let maxSize = min(grid.rows - 1 - r, grid.cols - 1 - c);
      for (let s in 1..maxSize + 1) {
        if (grid.hasTree(r, c + s)
          && grid.hasTree(r + s, c)
          && grid.hasTree(r + s, c + s)) {
          count += 1;
        }
      }
    }
  }
  return count;
}

function part2(grid: Grid) {
  var count = 0;
  for (let r in 0..grid.rows) {
    for (let c in 0..grid.cols) {
      if (!grid.hasTree(r, c)) {
        continue;
      }
      let maxDr = min(c, grid.rows - 2 - r);
      for (let dr in 0..maxDr + 1) {
        let maxDc = min(grid.cols - 1 - c, grid.rows - 1 - r - dr);
        for (let dc in 1..maxDc + 1) {
          if (grid.hasTree(r + dr, c + dc)
            && grid.hasTree(r + dr + dc, c + dc - dr)
            && grid.hasTree(r + dc, c - dr)) {
            count += 1;
          }
        }
      }
    }
  }
  return count;
}

export async function main() {
  let input = await readFile('input.txt');
  let (grid, parseTime) = time(() => parseGrid(input));
  let (p1, t1) = time(() => part1(grid));
  let (p2, t2) = time(() => part2(grid));
  console.log(\`Parse: \${parseTime}\`);
  console.log(\`Part 1: \${p1} (\${t1})\`);
  console.log(\`Part 2: \${p2} (\${t2})\`);
}
`;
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
      const logs = await runPlaygroundSnippet(mainSource, {
        'main.zena': mainSource,
        'timer.zena': timerSource,
        'input.txt': input,
      });
      assert.match(logs[1], new RegExp(`^Part 1: ${expectedP1} \\(.+\\)$`));
      assert.match(logs[2], new RegExp(`^Part 2: ${expectedP2} \\(.+\\)$`));
    }
  });

  it('runs the Day 4 Perilous Pier Part 1 and Part 2 solutions against examples', async () => {
    const timerSource = `
import {monotonic, Duration} from 'zena:time';
import {div} from 'zena:math';

export function formatDuration(d: Duration): String {
  let ns = d as i64;
  if (ns <= (0 as i64)) {
    return '0 µs';
  }
  if (ns < (1000 as i64)) {
    return \`\${ns} ns\`;
  }
  if (ns < (1000000 as i64)) {
    let us = div(ns, 1000 as i64);
    return \`\${us} µs\`;
  }
  let tenths = div(ns, 100000 as i64);
  return \`\${div(tenths, 10 as i64)}.\${tenths % (10 as i64)} ms\`;
}

export function time<T>(fn: () => T): (T, String) {
  let start = monotonic();
  let result = fn();
  let elapsed = monotonic() - start;
  return (result, formatDuration(elapsed));
}
`;
    const mainSource = `
import {join} from 'zena:core';
import {readFile} from 'zena:fs';
import {PI, cos, min, sin} from 'zena:math';
import {time} from './timer.zena';

let wildcard = '?'.utf8[0];

function fitsPeriod(bytes: StringUtf8View, period: i32) {
  let len = bytes.length;
  let limit = min(period, len - period);
  for (let offset in 0..limit) {
    var color: u8 = 0;
    for (var i = offset; i < len; i += period) {
      let byte = bytes[i];
      if (byte == wildcard) {
        continue;
      }
      if (color == 0) {
        color = byte;
      } else if (byte != color) {
        return false;
      }
    }
  }
  return true;
}

function minInstructions(barcode: String) {
  let bytes = barcode.utf8;
  let len = bytes.length;
  for (let period in 1..len) {
    if (fitsPeriod(bytes, period)) {
      return period;
    }
  }
  return len;
}

function colorCode(byte: u8): f64 {
  return match (byte) {
    case 114: 1.0
    case 111: 2.0
    case 121: 3.0
    case 103: 4.0
    case 98: 5.0
    case 118: 6.0
    case _: 0.0
  };
}

function fft(re: FixedArray<f64>, im: FixedArray<f64>, invert: boolean) {
  let n = re.length;
  var j = 0;
  for (let i in 1..n) {
    var bit = n >> 1;
    while ((j & bit) != 0) {
      j = j ^ bit;
      bit = bit >> 1;
    }
    j = j ^ bit;
    if (i < j) {
      let tr = re[i];
      re[i] = re[j];
      re[j] = tr;
      let ti = im[i];
      im[i] = im[j];
      im[j] = ti;
    }
  }

  let sign = if (invert) 2.0 * PI else -2.0 * PI;
  var len = 2;
  while (len <= n) {
    let half = len >> 1;
    let angle = sign / (len as f64);
    let wLenRe = cos(angle);
    let wLenIm = sin(angle);
    for (var i = 0; i < n; i += len) {
      var wRe = 1.0;
      var wIm = 0.0;
      for (let k in 0..half) {
        let u = i + k;
        let v = u + half;
        let vr = re[v] * wRe - im[v] * wIm;
        let vi = re[v] * wIm + im[v] * wRe;
        re[v] = re[u] - vr;
        im[v] = im[u] - vi;
        re[u] = re[u] + vr;
        im[u] = im[u] + vi;
        let nextRe = wRe * wLenRe - wIm * wLenIm;
        wIm = wRe * wLenIm + wIm * wLenRe;
        wRe = nextRe;
      }
    }
    len = len << 1;
  }

  if (invert) {
    let invN = 1.0 / (n as f64);
    for (let i in 0..n) {
      re[i] = re[i] * invN;
      im[i] = im[i] * invN;
    }
  }
}

function minInstructionsFFT(barcode: String) {
  let bytes = barcode.utf8;
  let len = bytes.length;
  if (len <= 1) {
    return len;
  }
  var size = 1;
  while (size < len * 2) {
    size = size << 1;
  }

  let re1 = new Array.fixed(size, 0.0);
  let im1 = new Array.fixed(size, 0.0);
  let re2 = new Array.fixed(size, 0.0);
  let im2 = new Array.fixed(size, 0.0);
  for (let i in 0..len) {
    let a = colorCode(bytes[i]);
    if (a != 0.0) {
      let a2 = a * a;
      re1[i] = a;
      im1[i] = a2 * a;
      re2[i] = a2;
    }
  }
  fft(re1, im1, false);
  fft(re2, im2, false);

  let mask = size - 1;
  for (let k in 0..size) {
    let nk = size - k & mask;
    let cross = 0.5 * (re1[nk] * im1[k] + im1[nk] * re1[k]);
    let sq = re2[k] * re2[k] + im2[k] * im2[k];
    re2[k] = cross - sq;
    im2[k] = 0.0;
  }
  fft(re2, im2, true);

  for (let period in 1..len) {
    var ok = true;
    for (var d = period; d < len; d += period) {
      if (re2[d] > 0.5) {
        ok = false;
        break;
      }
    }
    if (ok) {
      return period;
    }
  }
  return len;
}

function parseBarcodes(input: String) {
  return input
    .split('\\n')
    .filterMap(
      (line) => {
        let trimmed = line.trim();
        return (!trimmed.isEmpty, trimmed);
      }
    );
}

function part1(barcodes: GrowableArray<String>) {
  var total = 0;
  for (let barcode in barcodes) {
    total += minInstructions(barcode);
  }
  return total;
}

function part2(barcodes: GrowableArray<String>) {
  return minInstructionsFFT(join(barcodes));
}

export async function main() {
  let input = await readFile('input.txt');
  let (barcodes, parseTime) = time(() => parseBarcodes(input));
  let (p1, t1) = time(() => part1(barcodes));
  let (p2, t2) = time(() => part2(barcodes));
  console.log(\`Parse: \${parseTime}\`);
  console.log(\`Part 1: \${p1} (\${t1})\`);
  console.log(\`Part 2: \${p2} (\${t2})\`);
}
`;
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
      const logs = await runPlaygroundSnippet(mainSource, {
        'main.zena': mainSource,
        'timer.zena': timerSource,
        'input.txt': input,
      });
      assert.match(logs[1], new RegExp(`^Part 1: ${expectedP1} \\(.+\\)$`));
      assert.match(logs[2], new RegExp(`^Part 2: ${expectedP2} \\(.+\\)$`));
    }
    const p1Logs = await runPlaygroundSnippet(mainSource, {
      'main.zena': mainSource,
      'timer.zena': timerSource,
      'input.txt': 'rgbrgbrgbr\n?rv\no??v???y\n??bg?v??\n??b?????\n???\n',
    });
    assert.match(p1Logs[1], /^Part 1: 16 \(.+\)$/);
  });
});
