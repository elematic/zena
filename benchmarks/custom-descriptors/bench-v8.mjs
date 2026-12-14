/**
 * V8 benchmark and reproducer harness for the WebAssembly Custom Descriptors
 * proposal, comparing Zena's standard WasmGC output against
 * `--custom-descriptors`.
 *
 * Run with:
 *   node --expose-gc --experimental-wasm-custom-descriptors \
 *     benchmarks/custom-descriptors/bench-v8.mjs [--build]
 */
import fs from 'node:fs';
import path from 'node:path';
import v8 from 'node:v8';
import zlib from 'node:zlib';
import {execFileSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, '../..');
const zenaCli = path.join(repoRoot, 'target/release/zena');
const outDir = path.join(__dirname, 'out');
fs.mkdirSync(outDir, {recursive: true});

// Child-process mode for isolated heap + timing measurements.
if (process.argv.includes('--child-macro')) {
  const mode = process.argv[process.argv.indexOf('--child-macro') + 1];
  const {createCompiler} = await import(path.join(repoRoot, 'packages/compiler-js/index.js'));
  const bytes = fs.readFileSync(path.join(outDir, `lsp-${mode}.wasm`));
  const src = fs.readFileSync(
    path.join(repoRoot, 'packages/compiler/test-files/custom-descriptors.zena'),
    'utf8',
  );
  global.gc();
  global.gc();
  const h0 = v8.getHeapStatistics().used_heap_size;
  const compiler = await createCompiler({wasm: bytes});
  const t0 = performance.now();
  const diags = await compiler.check('bench.zena', src);
  const coldCheckMs = performance.now() - t0;
  if (diags.length > 0) {
    throw new Error(`Unexpected diagnostics: ${JSON.stringify(diags)}`);
  }
  const compileTimes = [];
  for (let i = 0; i < 7; i += 1) {
    const s = performance.now();
    const out = await compiler.compileToWasm('bench.zena', src);
    compileTimes.push(performance.now() - s);
    if (!out || out.length === 0) {
      throw new Error('compileToWasm returned empty wasm');
    }
  }
  global.gc();
  global.gc();
  const h1 = v8.getHeapStatistics().used_heap_size;
  // Keep compiler alive past heap measurement.
  await compiler.check('bench.zena', src);
  compileTimes.sort((a, b) => a - b);
  console.log(
    JSON.stringify({
      coldCheckMs,
      compileMedMs: compileTimes[3],
      liveHeapBytes: h1 - h0,
    }),
  );
  process.exit(0);
}

if (process.argv.includes('--child-vdisp')) {
  const mode = process.argv[process.argv.indexOf('--child-vdisp') + 1];
  const bytes = fs.readFileSync(path.join(outDir, `virtual-dispatch-${mode}.wasm`));
  const mod = new WebAssembly.Module(bytes);
  const inst = new WebAssembly.Instance(mod);
  global.gc();
  global.gc();
  const h0 = v8.getHeapStatistics().used_heap_size;
  const count = 400_000;
  const tAlloc0 = performance.now();
  inst.exports.allocate(count);
  const allocMs = performance.now() - tAlloc0;
  global.gc();
  global.gc();
  const h1 = v8.getHeapStatistics().used_heap_size;

  // Warmup
  inst.exports.dispatch(5);
  const times = [];
  let check = 0;
  for (let i = 0; i < 11; i += 1) {
    const t0 = performance.now();
    check = inst.exports.dispatch(25);
    times.push(performance.now() - t0);
  }
  times.sort((a, b) => a - b);
  console.log(
    JSON.stringify({
      allocMs,
      dispatchMedMs: times[5],
      liveHeapBytes: h1 - h0,
      check,
    }),
  );
  process.exit(0);
}

const shouldBuild = process.argv.includes('--build');

const WORKLOADS = [
  'iface-test-anyref-many',
  'iface-test-anyref',
  'iface-test-class',
  'poly-param',
  'iface-param',
  'map-fusion',
  'iter-protocol',
  'zip-protocol',
  'record-ctor',
  'sieve',
];

const SECTION_NAMES = {
  0: 'custom',
  1: 'type',
  2: 'import',
  3: 'function',
  4: 'table',
  5: 'memory',
  6: 'global',
  7: 'export',
  8: 'start',
  9: 'element',
  10: 'code',
  11: 'data',
  12: 'datacount',
  13: 'tag',
};

const readUleb = (buf, pos) => {
  let result = 0;
  let shift = 0;
  while (true) {
    const byte = buf[pos++];
    result |= (byte & 0x7f) << shift;
    if ((byte & 0x80) === 0) return [result >>> 0, pos];
    shift += 7;
  }
};

const parseSections = (buf) => {
  const sizes = {};
  let pos = 8;
  while (pos < buf.length) {
    const id = buf[pos++];
    const [len, next] = readUleb(buf, pos);
    const name = SECTION_NAMES[id] ?? `sec_${id}`;
    sizes[name] = (sizes[name] ?? 0) + len;
    pos = next + len;
  }
  return sizes;
};

const median = (arr) => {
  const s = [...arr].sort((a, b) => a - b);
  const m = Math.floor(s.length / 2);
  return s.length % 2 ? s[m] : (s[m - 1] + s[m]) / 2;
};

const fmtDelta = (base, desc) => {
  const diff = desc - base;
  const pct = base === 0 ? 0 : (diff / base) * 100;
  const sign = diff > 0 ? '+' : '';
  return `${sign}${diff} (${sign}${pct.toFixed(2)}%)`;
};

const fmtSpeedup = (baseMs, descMs) => {
  const pct = ((descMs - baseMs) / baseMs) * 100;
  const sign = pct > 0 ? '+' : '';
  return `${sign}${pct.toFixed(1)}% (${(baseMs / descMs).toFixed(2)}x)`;
};

const compilePair = (entryRel, name, target) => {
  const basePath = path.join(outDir, `${name}-baseline.wasm`);
  const descPath = path.join(outDir, `${name}-desc.wasm`);
  if (shouldBuild || !fs.existsSync(basePath)) {
    execFileSync(
      zenaCli,
      ['-O', '2', 'build', '-t', target, entryRel, '-o', basePath],
      {cwd: repoRoot, stdio: 'pipe', env: {...process.env, ZENA_GC_RESERVE_MB: '1536'}},
    );
  }
  if (shouldBuild || !fs.existsSync(descPath)) {
    execFileSync(
      zenaCli,
      ['-O', '2', 'build', '--custom-descriptors', '-t', target, entryRel, '-o', descPath],
      {cwd: repoRoot, stdio: 'pipe', env: {...process.env, ZENA_GC_RESERVE_MB: '1536'}},
    );
  }
  return {basePath, descPath};
};

const runChild = (flag, mode) => {
  const stdout = execFileSync(
    process.execPath,
    ['--expose-gc', '--experimental-wasm-custom-descriptors', fileURLToPath(import.meta.url), flag, mode],
    {encoding: 'utf8'},
  );
  return JSON.parse(stdout.trim());
};

console.log(`Node ${process.version}, V8 ${process.versions.v8}`);
console.log('Preparing binaries...\n');

const lsp = compilePair('packages/language-service/src/lsp.zena', 'lsp', 'zena-js');
const vdisp = compilePair('benchmarks/custom-descriptors/virtual-dispatch.zena', 'virtual-dispatch', 'core');
const lspBase = fs.readFileSync(lsp.basePath);
const lspDesc = fs.readFileSync(lsp.descPath);

// 1. Section-by-section binary size breakdown for lsp.wasm
console.log('=== 1. Binary Size Breakdown: Self-Hosted Compiler + LSP (lsp.wasm, -O2 -t zena-js) ===');
const baseSecs = parseSections(lspBase);
const descSecs = parseSections(lspDesc);
const baseGzip = zlib.gzipSync(lspBase).length;
const descGzip = zlib.gzipSync(lspDesc).length;

const sectionOrder = ['type', 'import', 'function', 'global', 'export', 'element', 'code', 'data', 'tag'];
console.log('Section'.padEnd(12), 'Baseline'.padStart(12), 'CustomDesc'.padStart(12), 'Delta'.padStart(22));
for (const sec of sectionOrder) {
  const b = baseSecs[sec] ?? 0;
  const d = descSecs[sec] ?? 0;
  if (b === 0 && d === 0) continue;
  console.log(sec.padEnd(12), String(b).padStart(12), String(d).padStart(12), fmtDelta(b, d).padStart(22));
}
console.log('TOTAL'.padEnd(12), String(lspBase.length).padStart(12), String(lspDesc.length).padStart(12), fmtDelta(lspBase.length, lspDesc.length).padStart(22));
console.log('GZIP'.padEnd(12), String(baseGzip).padStart(12), String(descGzip).padStart(12), fmtDelta(baseGzip, descGzip).padStart(22));

// 2. V8 module validation/compile time for lsp.wasm
console.log('\n=== 2. V8 Module Compile Time (lsp.wasm, median of 15) ===');
const compileOpts = {builtins: ['js-string'], importedStringConstants: '_'};
const baseCompileTimes = [];
const descCompileTimes = [];
for (let i = 0; i < 15; i += 1) {
  const t0 = performance.now();
  new WebAssembly.Module(lspBase, compileOpts);
  baseCompileTimes.push(performance.now() - t0);

  const t1 = performance.now();
  new WebAssembly.Module(lspDesc, compileOpts);
  descCompileTimes.push(performance.now() - t1);
}
const baseCompileMed = median(baseCompileTimes);
const descCompileMed = median(descCompileTimes);
console.log(
  `Baseline: ${baseCompileMed.toFixed(2)} ms | CustomDesc: ${descCompileMed.toFixed(2)} ms | ${fmtSpeedup(baseCompileMed, descCompileMed)}`,
);

// 3. Macro-benchmark in isolated child processes (interleaved, median of 3)
console.log('\n=== 3. Macro-Benchmark: Self-Hosted Compiler Inside V8 (isolated processes, median of 3) ===');
const baseMacroRuns = [];
const descMacroRuns = [];
for (let i = 0; i < 3; i += 1) {
  baseMacroRuns.push(runChild('--child-macro', 'baseline'));
  descMacroRuns.push(runChild('--child-macro', 'desc'));
}
const bCheck = median(baseMacroRuns.map((r) => r.coldCheckMs));
const dCheck = median(descMacroRuns.map((r) => r.coldCheckMs));
const bComp = median(baseMacroRuns.map((r) => r.compileMedMs));
const dComp = median(descMacroRuns.map((r) => r.compileMedMs));
const bHeap = median(baseMacroRuns.map((r) => r.liveHeapBytes));
const dHeap = median(descMacroRuns.map((r) => r.liveHeapBytes));
console.log(`Cold check (incl. stdlib): Baseline ${bCheck.toFixed(1)} ms | CustomDesc ${dCheck.toFixed(1)} ms | ${fmtSpeedup(bCheck, dCheck)}`);
console.log(`compileToWasm (median 7):  Baseline ${bComp.toFixed(1)} ms | CustomDesc ${dComp.toFixed(1)} ms | ${fmtSpeedup(bComp, dComp)}`);
console.log(`Live V8 heap delta:        Baseline ${(bHeap / 1024 / 1024).toFixed(2)} MB | CustomDesc ${(dHeap / 1024 / 1024).toFixed(2)} MB | ${fmtDelta(bHeap, dHeap)}`);

// 4. Polymorphic virtual-dispatch + live-heap benchmark (400k live objects, 10M virtual calls)
console.log('\n=== 4. Polymorphic Virtual Dispatch & Heap Density (400k live objects, 10M calls, isolated) ===');
const bVdisp = [];
const dVdisp = [];
for (let i = 0; i < 3; i += 1) {
  bVdisp.push(runChild('--child-vdisp', 'baseline'));
  dVdisp.push(runChild('--child-vdisp', 'desc'));
}
if (bVdisp[0].check !== dVdisp[0].check) {
  throw new Error(`virtual-dispatch mismatch: ${bVdisp[0].check} vs ${dVdisp[0].check}`);
}
const bVAlloc = median(bVdisp.map((r) => r.allocMs));
const dVAlloc = median(dVdisp.map((r) => r.allocMs));
const bVCall = median(bVdisp.map((r) => r.dispatchMedMs));
const dVCall = median(dVdisp.map((r) => r.dispatchMedMs));
const bVHeap = median(bVdisp.map((r) => r.liveHeapBytes));
const dVHeap = median(dVdisp.map((r) => r.liveHeapBytes));
console.log(`Allocate 400k objects:     Baseline ${bVAlloc.toFixed(2)} ms | CustomDesc ${dVAlloc.toFixed(2)} ms | ${fmtSpeedup(bVAlloc, dVAlloc)}`);
console.log(`10M virtual calls:         Baseline ${bVCall.toFixed(2)} ms | CustomDesc ${dVCall.toFixed(2)} ms | ${fmtSpeedup(bVCall, dVCall)}`);
console.log(`Live V8 heap (400k objs):  Baseline ${(bVHeap / 1024 / 1024).toFixed(2)} MB | CustomDesc ${(dVHeap / 1024 / 1024).toFixed(2)} MB | ${fmtDelta(bVHeap, dVHeap)}`);

// 5. Microbenchmarks (`benchmarks/workloads/*`)
console.log('\n=== 5. Standard Workloads on V8 (round-robin, median of 15, -O2 -t core) ===');
console.log(
  'Workload'.padEnd(24),
  'Size (B/D)'.padStart(18),
  'Baseline ms'.padStart(12),
  'CustomDesc ms'.padStart(14),
  'Delta'.padStart(18),
);
for (const name of WORKLOADS) {
  const entry = `benchmarks/workloads/${name}/main.zena`;
  const {basePath, descPath} = compilePair(entry, name, 'core');
  const bBytes = fs.readFileSync(basePath);
  const dBytes = fs.readFileSync(descPath);
  const bMod = new WebAssembly.Module(bBytes);
  const dMod = new WebAssembly.Module(dBytes);

  for (let w = 0; w < 3; w += 1) {
    new WebAssembly.Instance(bMod).exports.main();
    new WebAssembly.Instance(dMod).exports.main();
  }

  const bTimes = [];
  const dTimes = [];
  for (let i = 0; i < 15; i += 1) {
    const bInst = new WebAssembly.Instance(bMod);
    const t0 = performance.now();
    const bRes = bInst.exports.main();
    bTimes.push(performance.now() - t0);

    const dInst = new WebAssembly.Instance(dMod);
    const t1 = performance.now();
    const dRes = dInst.exports.main();
    dTimes.push(performance.now() - t1);

    if (bRes !== dRes) {
      throw new Error(`Result mismatch in ${name}: baseline=${bRes} desc=${dRes}`);
    }
  }
  const bMed = median(bTimes);
  const dMed = median(dTimes);
  console.log(
    name.padEnd(24),
    `${bBytes.length}/${dBytes.length}`.padStart(18),
    bMed.toFixed(2).padStart(12),
    dMed.toFixed(2).padStart(14),
    fmtSpeedup(bMed, dMed).padStart(18),
  );
}
