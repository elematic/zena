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

pub struct Queens {
    free_maxs: [bool; 16],
    free_rows: [bool; 8],
    free_mins: [bool; 16],
    queen_rows: [i32; 8],
    count: i32,
    checksum: i32,
}

impl Queens {
    pub fn new() -> Queens {
        Queens {
            free_maxs: [true; 16],
            free_rows: [true; 8],
            free_mins: [true; 16],
            queen_rows: [-1; 8],
            count: 0,
            checksum: 0,
        }
    }

    fn queens(&mut self) -> bool {
        self.free_rows = [true; 8];
        self.free_maxs = [true; 16];
        self.free_mins = [true; 16];
        self.queen_rows = [-1; 8];

        let result = self.place_queen(0);
        self.checksum =
            ((self.checksum * 31 + self.queen_rows[0]) * 31 + self.queen_rows[7]) & 65535;
        result
    }

    fn place_queen(&mut self, c: usize) -> bool {
        self.count += 1;
        for r in 0..8 {
            if self.get_row_column(r, c) {
                self.queen_rows[r] = c as i32;
                self.set_row_column(r, c, false);

                if c == 7 {
                    return true;
                }

                if self.place_queen(c + 1) {
                    return true;
                }
                self.set_row_column(r, c, true);
            }
        }
        false
    }

    fn get_row_column(&self, r: usize, c: usize) -> bool {
        self.free_rows[r] && self.free_maxs[c + r] && self.free_mins[c + 7 - r]
    }

    fn set_row_column(&mut self, r: usize, c: usize, v: bool) {
        self.free_rows[r] = v;
        self.free_maxs[c + r] = v;
        self.free_mins[c + 7 - r] = v;
    }
}

impl Benchmark for Queens {
    type Result = bool;

    fn benchmark(&mut self) -> bool {
        self.count = 0;
        self.checksum = 0;
        let mut result = true;
        for _ in 0..10 {
            result = result && self.queens();
        }
        result
    }

    fn verify_result(&self, result: bool) -> bool {
        result && self.count == 1130 && self.checksum == 20884
    }
}
