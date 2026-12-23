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
use crate::som::Random;

/// An array of arrays. The other versions build the tree from untyped
/// arrays; a leaf is an array whose slots are all empty.
struct ArrayTree(Box<[Option<ArrayTree>]>);

impl ArrayTree {
    fn new(length: usize) -> ArrayTree {
        ArrayTree((0..length).map(|_| None).collect())
    }
}

pub struct Storage {
    count: i32,
    leaf_sum: i32,
}

impl Storage {
    pub fn new() -> Storage {
        Storage {
            count: 0,
            leaf_sum: 0,
        }
    }

    fn build_tree_depth(&mut self, depth: i32, random: &mut Random) -> ArrayTree {
        self.count += 1;
        if depth == 1 {
            let leaf = ArrayTree::new((random.next() % 10 + 1) as usize);
            self.leaf_sum += leaf.0.len() as i32;
            return leaf;
        }

        let mut arr = ArrayTree::new(4);
        for i in 0..4 {
            arr.0[i] = Some(self.build_tree_depth(depth - 1, random));
        }
        arr
    }
}

impl Benchmark for Storage {
    type Result = i32;

    fn benchmark(&mut self) -> i32 {
        let mut random = Random::new();

        self.count = 0;
        self.leaf_sum = 0;
        self.build_tree_depth(7, &mut random);
        self.leaf_sum
    }

    fn verify_result(&self, result: i32) -> bool {
        result == 22420 && self.count == 5461
    }
}
