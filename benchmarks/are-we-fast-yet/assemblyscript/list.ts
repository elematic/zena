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

class Element {
  val: i32;
  next: Element | null;

  constructor(v: i32, n: Element | null) {
    this.val = v;
    this.next = n;
  }

  sum(): i32 {
    const next = this.next;
    if (next === null) {
      return this.val;
    }
    return this.val + next.sum();
  }

  length(): i32 {
    const next = this.next;
    if (next === null) {
      return 1;
    }
    return 1 + next.length();
  }
}

class List extends ResultBenchmark<i32> {
  takCount: i32 = 0;

  benchmark(): i32 {
    this.takCount = 0;
    const result = this.tak(
      this.makeList(15),
      this.makeList(10),
      this.makeList(6),
    )!;
    return result.length() + result.sum();
  }

  makeList(length: i32): Element | null {
    if (length == 0) {
      return null;
    }
    return new Element(length, this.makeList(length - 1));
  }

  isShorterThan(x: Element | null, y: Element | null): bool {
    let xTail = x;
    let yTail = y;

    while (yTail !== null) {
      if (xTail === null) {
        return true;
      }
      xTail = xTail.next;
      yTail = yTail.next;
    }
    return false;
  }

  tak(x: Element | null, y: Element | null, z: Element | null): Element | null {
    this.takCount += 1;
    if (this.isShorterThan(y, x)) {
      return this.tak(
        this.tak(x!.next, y, z),
        this.tak(y!.next, z, x),
        this.tak(z!.next, x, y),
      );
    }
    return z;
  }

  verifyResult(result: i32): bool {
    return 65 == result && 2809 == this.takCount;
  }
}

export function newInstance(): Benchmark {
  return new List();
}
