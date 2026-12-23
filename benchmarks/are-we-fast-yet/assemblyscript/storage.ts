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

import {Benchmark, ResultBenchmark} from './benchmark';
import {Random} from './som';

class Storage extends ResultBenchmark<i32> {
  count: i32 = 0;
  leafSum: i32 = 0;

  benchmark(): i32 {
    const random = new Random();
    this.count = 0;
    this.leafSum = 0;
    this.buildTreeDepth(7, random);
    return this.leafSum;
  }

  verifyResult(result: i32): bool {
    return result == 22420 && this.count == 5461;
  }

  // A node is an array of four nodes, and a leaf an array of empty slots.
  buildTreeDepth(depth: i32, random: Random): StaticArray<Object | null> {
    this.count += 1;
    if (depth == 1) {
      const leaf = new StaticArray<Object | null>((random.next() % 10) + 1);
      this.leafSum += leaf.length;
      return leaf;
    }
    const arr = new StaticArray<Object | null>(4);
    for (let i = 0; i < 4; i += 1) {
      arr[i] = this.buildTreeDepth(depth - 1, random);
    }
    return arr;
  }
}

export function newInstance(): Benchmark {
  return new Storage();
}
