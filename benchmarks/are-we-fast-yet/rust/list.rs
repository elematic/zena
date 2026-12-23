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

use std::rc::Rc;

use crate::benchmark::Benchmark;

/// A list, or the tail of one. The benchmark's lists share their tails, so
/// an element is reference-counted.
type Link = Option<Rc<Element>>;

struct Element {
    val: i32,
    next: Link,
}

impl Element {
    fn length(&self) -> i32 {
        match &self.next {
            None => 1,
            Some(next) => 1 + next.length(),
        }
    }

    fn sum(&self) -> i32 {
        match &self.next {
            None => self.val,
            Some(next) => self.val + next.sum(),
        }
    }
}

pub struct List {
    tak_count: i32,
}

impl List {
    pub fn new() -> List {
        List { tak_count: 0 }
    }

    fn make_list(&self, length: i32) -> Link {
        if length == 0 {
            return None;
        }
        Some(Rc::new(Element {
            val: length,
            next: self.make_list(length - 1),
        }))
    }

    fn is_shorter_than(&self, x: &Link, y: &Link) -> bool {
        let mut x_tail = x;
        let mut y_tail = y;

        while let Some(y_element) = y_tail {
            match x_tail {
                None => return true,
                Some(x_element) => {
                    x_tail = &x_element.next;
                    y_tail = &y_element.next;
                }
            }
        }
        false
    }

    fn tak(&mut self, x: &Link, y: &Link, z: &Link) -> Link {
        self.tak_count += 1;
        if self.is_shorter_than(y, x) {
            let a = self.tak(next(x), y, z);
            let b = self.tak(next(y), z, x);
            let c = self.tak(next(z), x, y);
            return self.tak(&a, &b, &c);
        }
        z.clone()
    }
}

fn next(link: &Link) -> &Link {
    &link.as_ref().expect("the list has ended").next
}

impl Benchmark for List {
    type Result = i32;

    fn benchmark(&mut self) -> i32 {
        self.tak_count = 0;
        let x = self.make_list(15);
        let y = self.make_list(10);
        let z = self.make_list(6);
        let result = self.tak(&x, &y, &z).expect("tak returned an empty list");
        result.length() + result.sum()
    }

    fn verify_result(&self, result: i32) -> bool {
        result == 65 && self.tak_count == 2809
    }
}
