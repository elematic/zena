// Runs the Zena harness on this JavaScript engine, with the arguments of
// `harness.zena`:
//
//   node run-on-node.js <harness-js.wasm> <benchmark> [num-iterations [inner-iter]]
//
// The module is `harness-js.zena` built with `--target zena-js`. JavaScript
// because it measures the engine a browser runs Zena on, which `zena`
// cannot.

import {readFile} from 'node:fs/promises';

import {instantiate} from '../../../packages/runtime-js/index.js';

const [path, name, numIterations = '1', innerIterations = '1'] =
  process.argv.slice(2);
if (path === undefined || name === undefined) {
  console.error(
    'usage: run-on-node.js <harness-js.wasm> <benchmark> [num-iterations [inner-iter]]',
  );
  process.exit(2);
}

const {instance} = await instantiate(await readFile(path));
process.exitCode = instance.exports.main(
  name,
  Number.parseInt(numIterations, 10),
  Number.parseInt(innerIterations, 10),
);
