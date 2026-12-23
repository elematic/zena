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
;; Are We Fast Yet benchmarks: sieve.js.

;; The array of flags, a byte for each.
(type $sieve.Flags (array (mut i8)))

(elem declare func $Sieve.innerBenchmarkLoop)

;; Sieve.sieve
(func $Sieve.sieve
  (param $flags (ref $sieve.Flags)) (param $size i32) (result i32)
  (local $primeCount i32)
  (local $i i32)
  (local $k i32)
  (local.set $i (i32.const 2))
  (if (i32.le_s (local.get $i) (local.get $size))
    (then
      (loop $for
        (if
          (array.get_u $sieve.Flags
            (local.get $flags)
            (i32.sub (local.get $i) (i32.const 1)))
          (then
            (local.set $primeCount
              (i32.add (local.get $primeCount) (i32.const 1)))
            (local.set $k (i32.add (local.get $i) (local.get $i)))
            (if (i32.le_s (local.get $k) (local.get $size))
              (then
                (loop $while
                  (array.set $sieve.Flags
                    (local.get $flags)
                    (i32.sub (local.get $k) (i32.const 1))
                    (i32.const 0))
                  (br_if $while
                    (i32.le_s
                      (local.tee $k (i32.add (local.get $k) (local.get $i)))
                      (local.get $size))))))))
        (br_if $for
          (i32.le_s
            (local.tee $i (i32.add (local.get $i) (i32.const 1)))
            (local.get $size))))))
  (local.get $primeCount))

;; Sieve.benchmark
(func $Sieve.benchmark (result i32)
  (call $Sieve.sieve
    (array.new $sieve.Flags (i32.const 1) (i32.const 5000))
    (i32.const 5000)))

;; Sieve.verifyResult
(func $Sieve.verifyResult (param $result i32) (result i32)
  (i32.eq (i32.const 669) (local.get $result)))

;; Benchmark.innerBenchmarkLoop, for Sieve
(func $Sieve.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $i i32)
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if (i32.eqz (call $Sieve.verifyResult (call $Sieve.benchmark)))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $Sieve.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Benchmark (ref.func $Sieve.innerBenchmarkLoop)))
