;; This code is derived from the SOM benchmarks, see AUTHORS.md file.
;;
;; Copyright (c) 2015-2016 Stefan Marr <git@stefan-marr.de>
;;
;; Permission is hereby granted, free of charge, to any person obtaining a copy
;; of this software and associated documentation files (the 'Software'), to deal
;; in the Software without restriction, including without limitation the rights
;; to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
;; copies of the Software, and to permit persons to whom the Software is
;; furnished to do so, subject to the following conditions:
;;
;; The above copyright notice and this permission notice shall be included in
;; all copies or substantial portions of the Software.
;;
;; THE SOFTWARE IS PROVIDED 'AS IS', WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
;; IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
;; FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
;; AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
;; LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
;; OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
;; THE SOFTWARE.
;;
;; Hand-written WebAssembly text, following the JavaScript version of the
;; Are We Fast Yet benchmarks: benchmark.js.

;; class Benchmark. Its one field is the benchmark's innerBenchmarkLoop
;; method: the timing loop in harness.wat calls the method through it, as
;; the JavaScript version calls it through the object. A benchmark that
;; has fields of its own is a subtype with those fields after this one.
;;
;; The JavaScript class has one innerBenchmarkLoop for most benchmarks,
;; which calls `benchmark` and `verifyResult` through the object. Here
;; each benchmark has that loop itself and calls its two functions
;; directly.
(rec
  (type $Benchmark
    (sub
      (struct
        (field $innerBenchmarkLoop (ref $Benchmark.innerBenchmarkLoop)))))
  (type $Benchmark.innerBenchmarkLoop
    (func
      (param $this (ref $Benchmark)) (param $innerIterations i32)
      (result i32))))

;; The type of each benchmark's newInstance function.
(type $Benchmark.newInstance (func (result (ref $Benchmark))))
