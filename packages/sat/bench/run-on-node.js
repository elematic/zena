// Runs a module built for the `js` target on this JavaScript engine, and
// prints the milliseconds its `main` took as the last line of output,
// which is what a `command` variant of a `zena bench` suite reports:
//
//   node run-on-node.js <module.wasm>
//
// JavaScript because it measures the engine a browser runs Zena on, which
// `zena` cannot.

import {readFile} from 'node:fs/promises';

const path = process.argv[2];
if (path === undefined) {
  console.error('usage: run-on-node.js <module.wasm>');
  process.exit(2);
}

const module = await WebAssembly.compile(await readFile(path), {
  builtins: ['js-string'],
  importedStringConstants: '_',
});

// A new instance for each call, so both start from the same state. The
// first call lets the engine finish compiling the hot functions.
const run = async () => {
  const instance = await WebAssembly.instantiate(module, {});
  const start = performance.now();
  const result = instance.exports.main();
  return {result, milliseconds: performance.now() - start};
};
await run();
const {result, milliseconds} = await run();
console.log(`main returned ${result}`);
// String() so Node never wraps the number in color escapes.
console.log(String(milliseconds));
