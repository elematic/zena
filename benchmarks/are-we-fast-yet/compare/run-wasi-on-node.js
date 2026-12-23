// Runs a harness that is a WASI preview 1 command on this JavaScript
// engine, with the harness's arguments:
//
//   node --no-warnings run-wasi-on-node.js <harness.wasm> <benchmark> [num-iterations [inner-iter]]
//
// The module is a version of the benchmarks in a language other than Zena.
// It imports `wasi_snapshot_preview1` and exports `_start` and `memory`, so
// the same file runs under `wasmtime run`. `--no-warnings` keeps Node's
// notice that `node:wasi` is experimental out of the output.

import {readFile} from 'node:fs/promises';
import {WASI} from 'node:wasi';

const [path, ...harnessArguments] = process.argv.slice(2);
if (path === undefined || harnessArguments.length === 0) {
  console.error(
    'usage: run-wasi-on-node.js <harness.wasm> <benchmark> [num-iterations [inner-iter]]',
  );
  process.exit(2);
}

const wasi = new WASI({
  version: 'preview1',
  args: [path, ...harnessArguments],
  // `start` then returns the status the module exits with, where it would
  // otherwise end this process before its output is flushed.
  returnOnExit: true,
});
const {instance} = await WebAssembly.instantiate(
  await readFile(path),
  wasi.getImportObject(),
);
process.exitCode = wasi.start(instance);
