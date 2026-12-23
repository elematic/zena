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

class Permute extends ResultBenchmark<i32> {
  count: i32 = 0;
  checksum: i32 = 0;
  v: StaticArray<i32> = [];

  benchmark(): i32 {
    this.count = 0;
    this.checksum = 0;
    this.v = [0, 1, 2, 3, 4, 5, 6];
    this.permute(7);
    return this.checksum;
  }

  verifyResult(result: i32): bool {
    return result == 720 && this.count == 8660;
  }

  permute(n: i32): void {
    this.count += 1;
    if (n != 1) {
      this.permute(n - 1);
      for (let i = n - 2; i >= 0; i -= 1) {
        this.swap(n - 1, i);
        this.permute(n - 1);
        this.swap(n - 1, i);
      }
    } else {
      this.checksum = (this.checksum * 31 + this.v[0]) & 65535;
    }
  }

  swap(i: i32, j: i32): void {
    const tmp = this.v[i];
    this.v[i] = this.v[j];
    this.v[j] = tmp;
  }
}

export function newInstance(): Benchmark {
  return new Permute();
}
