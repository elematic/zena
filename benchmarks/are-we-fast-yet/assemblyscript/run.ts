// This code is derived from the SOM benchmarks, see AUTHORS.md file.
//
// Copyright (c) 2015-2022 Stefan Marr <git@stefan-marr.de>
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

import {Benchmark, print} from './benchmark';
import * as bounce from './bounce';
import * as cd from './cd';
import * as deltablue from './deltablue';
import * as havlak from './havlak';
import * as json from './json';
import * as list from './list';
import * as mandelbrot from './mandelbrot';
import * as nbody from './nbody';
import * as permute from './permute';
import * as queens from './queens';
import * as richards from './richards';
import * as sieve from './sieve';
import * as storage from './storage';
import * as towers from './towers';
import {clock_time_get} from './wasi_snapshot_preview1';

const benchmarksPreLoaded = new Map<string, () => Benchmark>();
benchmarksPreLoaded.set('Bounce', bounce.newInstance);
benchmarksPreLoaded.set('CD', cd.newInstance);
benchmarksPreLoaded.set('DeltaBlue', deltablue.newInstance);
benchmarksPreLoaded.set('Havlak', havlak.newInstance);
benchmarksPreLoaded.set('Json', json.newInstance);
benchmarksPreLoaded.set('List', list.newInstance);
benchmarksPreLoaded.set('Mandelbrot', mandelbrot.newInstance);
benchmarksPreLoaded.set('NBody', nbody.newInstance);
benchmarksPreLoaded.set('Permute', permute.newInstance);
benchmarksPreLoaded.set('Queens', queens.newInstance);
benchmarksPreLoaded.set('Richards', richards.newInstance);
benchmarksPreLoaded.set('Sieve', sieve.newInstance);
benchmarksPreLoaded.set('Storage', storage.newInstance);
benchmarksPreLoaded.set('Towers', towers.newInstance);

/** The monotonic clock's time in nanoseconds. */
function monotonicTime(): i64 {
  const time = memory.data(8);
  clock_time_get(1, 1, time);
  return load<i64>(time);
}

export class Run {
  name: string;
  benchmarkSuite: (() => Benchmark) | null;
  numIterations: i32 = 1;
  innerIterations: i32 = 1;
  total: i64 = 0;

  constructor(name: string) {
    this.name = name;
    this.benchmarkSuite = this.loadBenchmark();
  }

  loadBenchmark(): (() => Benchmark) | null {
    if (!benchmarksPreLoaded.has(this.name)) {
      return null;
    }
    return benchmarksPreLoaded.get(this.name);
  }

  reportBenchmark(): void {
    const average = <i64>Math.round(<f64>this.total / <f64>this.numIterations);
    print(
      `${this.name}: iterations=${this.numIterations} average: ${average}us total: ${this.total}us\n\n`,
    );
  }

  printResult(runTime: i64): void {
    print(`${this.name}: iterations=1 runtime: ${runTime}us\n`);
  }

  measure(bench: Benchmark): void {
    const startTime = monotonicTime();
    if (!bench.innerBenchmarkLoop(this.innerIterations)) {
      throw new Error('Benchmark failed with incorrect result');
    }
    const diff = monotonicTime() - startTime;
    const runTime = diff / 1000; // truncate to integer

    this.printResult(runTime);
    this.total += runTime;
  }

  doRuns(bench: Benchmark): void {
    for (let i = 0; i < this.numIterations; i += 1) {
      this.measure(bench);
    }
  }

  printTotal(): void {
    print(`Total Runtime: ${this.total}us\n`);
  }

  runBenchmark(): void {
    print(`Starting ${this.name} benchmark ...\n`);

    const benchmarkSuite = this.benchmarkSuite;
    if (benchmarkSuite === null) {
      throw new Error(`No benchmark found with the name: ${this.name}`);
    }
    this.doRuns(benchmarkSuite());

    this.reportBenchmark();
    print('\n');
  }
}
