// Ported from the JavaScript version of the Are We Fast Yet benchmarks.
//
// This code is derived from the SOM benchmarks, see AUTHORS.md file.
//
// Copyright (c) 2015-2022 Stefan Marr <git@stefan-marr.de>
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
use crate::bounce::Bounce;
use crate::cd::CD;
use crate::deltablue::DeltaBlue;
use crate::havlak::Havlak;
use crate::host;
use crate::json::Json;
use crate::list::List;
use crate::mandelbrot::Mandelbrot;
use crate::nbody::NBody;
use crate::permute::Permute;
use crate::queens::Queens;
use crate::richards::Richards;
use crate::sieve::Sieve;
use crate::storage::Storage;
use crate::towers::Towers;

pub struct Run {
    name: String,
    pub num_iterations: i32,
    pub inner_iterations: i32,
    total: i64,
}

impl Run {
    pub fn new(name: String) -> Run {
        Run {
            name,
            num_iterations: 1,
            inner_iterations: 1,
            total: 0,
        }
    }

    pub fn run_benchmark(&mut self) {
        host::print(&format!("Starting {} benchmark ...\n", self.name));

        match self.name.as_str() {
            "Bounce" => self.do_runs(&mut Bounce::new()),
            "CD" => self.do_runs(&mut CD::new()),
            "DeltaBlue" => self.do_runs(&mut DeltaBlue::new()),
            "Havlak" => self.do_runs(&mut Havlak::new()),
            "Json" => self.do_runs(&mut Json::new()),
            "List" => self.do_runs(&mut List::new()),
            "Mandelbrot" => self.do_runs(&mut Mandelbrot::new()),
            "NBody" => self.do_runs(&mut NBody::new()),
            "Permute" => self.do_runs(&mut Permute::new()),
            "Queens" => self.do_runs(&mut Queens::new()),
            "Richards" => self.do_runs(&mut Richards::new()),
            "Sieve" => self.do_runs(&mut Sieve::new()),
            "Storage" => self.do_runs(&mut Storage::new()),
            "Towers" => self.do_runs(&mut Towers::new()),
            _ => {
                host::print_error(&format!(
                    "No benchmark found with the name: {}\n",
                    self.name
                ));
                host::exit(1);
            }
        }

        self.report_benchmark();
        host::print("\n");
    }

    // Not inlined, so that each iteration is a call. V8 starts a function in
    // its baseline compiler's code and moves to optimized code at a later
    // call of it. Inlined, the benchmark would be part of the one call of
    // `_start` and stay in the baseline code for the whole run.
    #[inline(never)]
    fn measure<B: Benchmark>(&mut self, bench: &mut B) {
        let start_time = host::monotonic_microseconds();
        if !bench.inner_benchmark_loop(self.inner_iterations) {
            host::print_error("Benchmark failed with incorrect result\n");
            host::exit(1);
        }
        let run_time = host::monotonic_microseconds() - start_time;

        self.print_result(run_time);
        self.total += run_time;
    }

    fn do_runs<B: Benchmark>(&mut self, bench: &mut B) {
        for _ in 0..self.num_iterations {
            self.measure(bench);
        }
    }

    fn report_benchmark(&self) {
        let average = (self.total as f64 / f64::from(self.num_iterations)).round() as i64;
        host::print(&format!(
            "{}: iterations={} average: {}us total: {}us\n\n",
            self.name, self.num_iterations, average, self.total
        ));
    }

    fn print_result(&self, run_time: i64) {
        host::print(&format!(
            "{}: iterations=1 runtime: {}us\n",
            self.name, run_time
        ));
    }

    pub fn print_total(&self) {
        host::print(&format!("Total Runtime: {}us\n", self.total));
    }
}
