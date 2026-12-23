// This code is derived from the SOM benchmarks, see AUTHORS.md file.
//
// Copyright (c) 2015-2016 Stefan Marr <git@stefan-marr.de>
//
// Permission is hereby granted, free of charge, to any person obtaining a copy
// of this software and associated documentation files (the 'Software'), to deal
// in the Software without restriction, including without limitation the rights
// to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
// copies of the Software, and to permit persons to whom the Software is
// furnished to do so, subject to the following conditions:
//
// The above copyright notice and this permission notice shall be included in
// all copies or substantial portions of the Software.
//
// THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
// IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
// FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
// AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
// LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
// OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
// THE SOFTWARE.

// Ported to AssemblyScript from the JavaScript version of Are We Fast Yet.
//
// The program is a WASI preview 1 command:
//
//     wasmtime run assemblyscript.wasm <benchmark> [num-iterations [inner-iter]]

import {print, printError} from './benchmark';
import {Run} from './run';
import {args_get, args_sizes_get, proc_exit} from './wasi_snapshot_preview1';

/** The command line. The program's name comes first. */
function commandLine(): Array<string> {
  const sizes = memory.data(8);
  args_sizes_get(sizes, sizes + 4);
  const count = load<u32>(sizes);
  const size = load<u32>(sizes, 4);

  // `args_get` stores a pointer for each argument in the first buffer, and
  // the arguments in the second, each ended by a zero byte.
  const pointers = new ArrayBuffer(count * 4);
  const text = new ArrayBuffer(size);
  const textStart = changetype<usize>(text);
  args_get(changetype<usize>(pointers), textStart);

  const args = new Array<string>();
  for (let i: u32 = 0; i < count; i += 1) {
    const start = <usize>load<u32>(changetype<usize>(pointers) + i * 4);
    args.push(String.UTF8.decodeUnsafe(start, textStart + size - start, true));
  }
  return args;
}

function processArguments(args: Array<string>): Run {
  const run = new Run(args[1]);

  if (args.length > 2) {
    run.numIterations = I32.parseInt(args[2], 10);
    if (args.length > 3) {
      run.innerIterations = I32.parseInt(args[3], 10);
    }
  }
  return run;
}

function printUsage(): void {
  print('harness.ts [benchmark] [num-iterations [inner-iter]]\n');
  print('\n');
  print('  benchmark      - benchmark class name\n');
  print(
    '  num-iterations - number of times to execute benchmark, default: 1\n',
  );
  print(
    '  inner-iter     - number of times the benchmark is executed in an inner loop,\n',
  );
  print('                   which is measured in total, default: 1\n');
}

/**
 * What AssemblyScript calls for a `throw`, and for an error of its own such
 * as an index out of range, in place of the `abort` function it would import
 * from the host. Prints the error and ends the program with status 1, as
 * Node.js does for an error that nothing catches.
 */
export function onAbort(
  message: string | null,
  fileName: string | null,
  lineNumber: u32,
  columnNumber: u32,
): void {
  // An error while printing an error, such as running out of memory, would
  // otherwise come back here without end. The mark is a byte of static
  // memory, and not a variable, because this function can run before the
  // variables of this file are set.
  const aborting = memory.data(1);
  if (load<u8>(aborting) != 0) {
    proc_exit(1);
  }
  store<u8>(aborting, 1);

  let text = 'Error';
  if (message !== null) {
    text += ': ' + message;
  }
  if (fileName !== null) {
    text += `\n    at ${fileName}:${lineNumber}:${columnNumber}`;
  }
  printError(text + '\n');
  proc_exit(1);
}

export function _start(): void {
  const args = commandLine();
  if (args.length < 2) {
    printUsage();
    proc_exit(1);
  }

  const run = processArguments(args);
  run.runBenchmark();
  run.printTotal();
}
