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

//! The Are We Fast Yet benchmarks, as one program that runs the benchmark
//! its first argument names.

// The benchmarks and their library are ported whole. They have methods
// that no benchmark calls, and fields that are written and never read.
#![allow(dead_code)]

mod benchmark;
mod bounce;
mod cd;
mod deltablue;
mod havlak;
mod host;
mod json;
mod json_input;
mod list;
mod mandelbrot;
mod nbody;
mod permute;
mod queens;
mod richards;
mod run;
mod sieve;
mod som;
mod storage;
mod towers;

use run::Run;

fn process_arguments(args: &[String]) -> Run {
    let mut run = Run::new(args[1].clone());

    if args.len() > 2 {
        run.num_iterations = parse(&args[2]);
        if args.len() > 3 {
            run.inner_iterations = parse(&args[3]);
        }
    }
    run
}

fn parse(argument: &str) -> i32 {
    argument.parse().unwrap_or_else(|_| {
        host::print_error(&format!("Not a number: {argument}\n"));
        host::exit(1)
    })
}

fn print_usage() {
    host::print("harness [benchmark] [num-iterations [inner-iter]]\n");
    host::print("\n");
    host::print("  benchmark      - benchmark class name\n");
    host::print("  num-iterations - number of times to execute benchmark, default: 1\n");
    host::print("  inner-iter     - number of times the benchmark is executed in an inner loop,\n");
    host::print("                   which is measured in total, default: 1\n");
}

fn main() {
    // A panic's message goes to standard error before the program aborts.
    std::panic::set_hook(Box::new(|info| host::print_error(&format!("{info}\n"))));

    let args = host::arguments();
    if args.len() < 2 {
        print_usage();
        host::exit(1);
    }

    let mut run = process_arguments(&args);
    run.run_benchmark();
    run.print_total();
}

/// The entry point of a WASI command. The `wasm32-unknown-unknown` target
/// does not make one from `main`.
#[cfg(target_arch = "wasm32")]
#[no_mangle]
pub extern "C" fn _start() {
    main();
}
