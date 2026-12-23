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

import {fd_write} from './wasi_snapshot_preview1';

/**
 * A benchmark as the harness sees it. `innerBenchmarkLoop` does the measured
 * work `innerIterations` times, or at a problem size of `innerIterations`,
 * and returns whether the result was the expected one.
 */
export abstract class Benchmark {
  abstract innerBenchmarkLoop(innerIterations: i32): bool;
}

/**
 * A benchmark that computes one result of type `T` each iteration and checks
 * it. In JavaScript `benchmark` returns any value; here the result keeps its
 * type, which a class shared by all benchmarks cannot name.
 */
export abstract class ResultBenchmark<T> extends Benchmark {
  innerBenchmarkLoop(innerIterations: i32): bool {
    for (let i = 0; i < innerIterations; i += 1) {
      if (!this.verifyResult(this.benchmark())) {
        return false;
      }
    }
    return true;
  }

  abstract benchmark(): T;

  abstract verifyResult(result: T): bool;
}

/** Writes `text` to standard output, as `process.stdout.write` does. */
export function print(text: string): void {
  write(1, text);
}

/** Writes `text` to standard error. */
export function printError(text: string): void {
  write(2, text);
}

function write(fd: i32, text: string): void {
  const bytes = String.UTF8.encode(text);
  // The address and the length of the bytes, then room for the count that
  // `fd_write` reports.
  const buffers = memory.data(12);
  store<usize>(buffers, changetype<usize>(bytes));
  store<usize>(buffers, <usize>bytes.byteLength, 4);
  fd_write(fd, buffers, 1, buffers + 8);
}
