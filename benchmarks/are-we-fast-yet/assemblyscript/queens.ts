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

class Queens extends ResultBenchmark<bool> {
  freeMaxs: StaticArray<bool> = [];
  freeRows: StaticArray<bool> = [];
  freeMins: StaticArray<bool> = [];
  queenRows: StaticArray<i32> = [];
  count: i32 = 0;
  checksum: i32 = 0;

  benchmark(): bool {
    this.count = 0;
    this.checksum = 0;
    let result = true;
    for (let i = 0; i < 10; i += 1) {
      result = result && this.queens();
    }
    return result;
  }

  verifyResult(result: bool): bool {
    return result && this.count == 1130 && this.checksum == 20884;
  }

  queens(): bool {
    this.freeRows = new StaticArray<bool>(8).fill(true);
    this.freeMaxs = new StaticArray<bool>(16).fill(true);
    this.freeMins = new StaticArray<bool>(16).fill(true);
    this.queenRows = new StaticArray<i32>(8).fill(-1);

    const result = this.placeQueen(0);
    this.checksum =
      ((this.checksum * 31 + this.queenRows[0]) * 31 + this.queenRows[7]) &
      65535;
    return result;
  }

  placeQueen(c: i32): bool {
    this.count += 1;
    for (let r = 0; r < 8; r += 1) {
      if (this.getRowColumn(r, c)) {
        this.queenRows[r] = c;
        this.setRowColumn(r, c, false);

        if (c == 7) {
          return true;
        }

        if (this.placeQueen(c + 1)) {
          return true;
        }
        this.setRowColumn(r, c, true);
      }
    }
    return false;
  }

  getRowColumn(r: i32, c: i32): bool {
    return this.freeRows[r] && this.freeMaxs[c + r] && this.freeMins[c - r + 7];
  }

  setRowColumn(r: i32, c: i32, v: bool): void {
    this.freeRows[r] = v;
    this.freeMaxs[c + r] = v;
    this.freeMins[c - r + 7] = v;
  }
}

export function newInstance(): Benchmark {
  return new Queens();
}
