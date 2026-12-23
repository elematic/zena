// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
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

use crate::benchmark::Benchmark;

pub struct Permute {
    count: i32,
    checksum: i32,
    v: [i32; 7],
}

impl Permute {
    pub fn new() -> Permute {
        Permute {
            count: 0,
            checksum: 0,
            v: [0; 7],
        }
    }

    fn permute(&mut self, n: usize) {
        self.count += 1;
        if n != 1 {
            self.permute(n - 1);
            for i in (0..n - 1).rev() {
                self.swap(n - 1, i);
                self.permute(n - 1);
                self.swap(n - 1, i);
            }
        } else {
            self.checksum = (self.checksum * 31 + self.v[0]) & 65535;
        }
    }

    fn swap(&mut self, i: usize, j: usize) {
        let tmp = self.v[i];
        self.v[i] = self.v[j];
        self.v[j] = tmp;
    }
}

impl Benchmark for Permute {
    type Result = i32;

    fn benchmark(&mut self) -> i32 {
        self.count = 0;
        self.checksum = 0;
        self.v = [0, 1, 2, 3, 4, 5, 6];
        self.permute(7);
        self.checksum
    }

    fn verify_result(&self, result: i32) -> bool {
        result == 720 && self.count == 8660
    }
}
