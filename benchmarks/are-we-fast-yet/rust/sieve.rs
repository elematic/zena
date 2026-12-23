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

pub struct Sieve;

impl Sieve {
    pub fn new() -> Sieve {
        Sieve
    }

    fn sieve(&self, flags: &mut [bool], size: usize) -> i32 {
        let mut prime_count = 0;

        for i in 2..=size {
            if flags[i - 1] {
                prime_count += 1;
                let mut k = i + i;
                while k <= size {
                    flags[k - 1] = false;
                    k += i;
                }
            }
        }
        prime_count
    }
}

impl Benchmark for Sieve {
    type Result = i32;

    fn benchmark(&mut self) -> i32 {
        let mut flags = vec![true; 5000];
        self.sieve(&mut flags, 5000)
    }

    fn verify_result(&self, result: i32) -> bool {
        result == 669
    }
}
