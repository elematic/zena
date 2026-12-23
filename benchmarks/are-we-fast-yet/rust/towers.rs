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

struct TowersDisk {
    size: i32,
    next: Option<Box<TowersDisk>>,
}

impl TowersDisk {
    fn new(size: i32) -> Box<TowersDisk> {
        Box::new(TowersDisk { size, next: None })
    }

    fn pile_size(&self) -> i32 {
        match &self.next {
            None => 1,
            Some(next) => 1 + next.pile_size(),
        }
    }
}

pub struct Towers {
    piles: [Option<Box<TowersDisk>>; 3],
    moves_done: i32,
}

impl Towers {
    pub fn new() -> Towers {
        Towers {
            piles: [None, None, None],
            moves_done: 0,
        }
    }

    fn push_disk(&mut self, mut disk: Box<TowersDisk>, pile: usize) {
        let top = self.piles[pile].take();
        if let Some(top) = &top {
            if disk.size >= top.size {
                panic!("Cannot put a big disk on a smaller one");
            }
        }

        disk.next = top;
        self.piles[pile] = Some(disk);
    }

    fn pop_disk_from(&mut self, pile: usize) -> Box<TowersDisk> {
        let mut top = self.piles[pile]
            .take()
            .expect("Attempting to remove a disk from an empty pile");

        self.piles[pile] = top.next.take();
        top
    }

    fn move_top_disk(&mut self, from_pile: usize, to_pile: usize) {
        let disk = self.pop_disk_from(from_pile);
        self.push_disk(disk, to_pile);
        self.moves_done += 1;
    }

    fn build_tower_at(&mut self, pile: usize, disks: i32) {
        for i in (1..=disks).rev() {
            self.push_disk(TowersDisk::new(i), pile);
        }
    }

    fn move_disks(&mut self, disks: i32, from_pile: usize, to_pile: usize) {
        if disks == 1 {
            self.move_top_disk(from_pile, to_pile);
        } else {
            let other_pile = 3 - from_pile - to_pile;
            self.move_disks(disks - 1, from_pile, other_pile);
            self.move_top_disk(from_pile, to_pile);
            self.move_disks(disks - 1, other_pile, to_pile);
        }
    }
}

impl Benchmark for Towers {
    type Result = i32;

    fn benchmark(&mut self) -> i32 {
        self.piles = [None, None, None];
        self.build_tower_at(0, 13);
        self.moves_done = 0;
        self.move_disks(13, 0, 1);
        self.moves_done
    }

    fn verify_result(&self, result: i32) -> bool {
        result == 8191
            && self.piles[0].is_none()
            && self.piles[1]
                .as_ref()
                .is_some_and(|pile| pile.pile_size() == 13)
            && self.piles[2].is_none()
    }
}
