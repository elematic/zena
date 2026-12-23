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
;; Are We Fast Yet benchmarks: permute.js.

(type $permute.Integers (array (mut i32)))

;; class Permute. `v` is null in the JavaScript version until `benchmark`
;; first runs. Here it starts as an empty array, so that the field cannot
;; be null and reading it needs no check.
(type $Permute
  (sub final $Benchmark
    (struct
      (field $innerBenchmarkLoop (ref $Benchmark.innerBenchmarkLoop))
      (field $count (mut i32))
      (field $checksum (mut i32))
      (field $v (mut (ref $permute.Integers))))))

(elem declare func $Permute.innerBenchmarkLoop)

;; Permute.benchmark
(func $Permute.benchmark (param $this (ref $Permute)) (result i32)
  (struct.set $Permute $count (local.get $this) (i32.const 0))
  (struct.set $Permute $checksum (local.get $this) (i32.const 0))
  (struct.set $Permute $v (local.get $this)
    (array.new_fixed $permute.Integers 7
      (i32.const 0) (i32.const 1) (i32.const 2) (i32.const 3)
      (i32.const 4) (i32.const 5) (i32.const 6)))
  (call $Permute.permute (local.get $this) (i32.const 7))
  (struct.get $Permute $checksum (local.get $this)))

;; Permute.verifyResult
(func $Permute.verifyResult
  (param $this (ref $Permute)) (param $result i32) (result i32)
  (if (result i32) (i32.eq (local.get $result) (i32.const 720))
    (then
      (i32.eq (struct.get $Permute $count (local.get $this)) (i32.const 8660)))
    (else (i32.const 0))))

;; Permute.permute
(func $Permute.permute (param $this (ref $Permute)) (param $n i32)
  (local $i i32)
  (struct.set $Permute $count (local.get $this)
    (i32.add (struct.get $Permute $count (local.get $this)) (i32.const 1)))
  (if (i32.ne (local.get $n) (i32.const 1))
    (then
      (call $Permute.permute
        (local.get $this)
        (i32.sub (local.get $n) (i32.const 1)))
      (local.set $i (i32.sub (local.get $n) (i32.const 2)))
      (if (i32.ge_s (local.get $i) (i32.const 0))
        (then
          (loop $for
            (call $Permute.swap
              (local.get $this)
              (i32.sub (local.get $n) (i32.const 1))
              (local.get $i))
            (call $Permute.permute
              (local.get $this)
              (i32.sub (local.get $n) (i32.const 1)))
            (call $Permute.swap
              (local.get $this)
              (i32.sub (local.get $n) (i32.const 1))
              (local.get $i))
            (br_if $for
              (i32.ge_s
                (local.tee $i (i32.sub (local.get $i) (i32.const 1)))
                (i32.const 0)))))))
    (else
      (struct.set $Permute $checksum (local.get $this)
        (i32.and
          (i32.add
            (i32.mul
              (struct.get $Permute $checksum (local.get $this))
              (i32.const 31))
            (array.get $permute.Integers
              (struct.get $Permute $v (local.get $this))
              (i32.const 0)))
          (i32.const 65535))))))

;; Permute.swap
(func $Permute.swap (param $this (ref $Permute)) (param $i i32) (param $j i32)
  (local $v (ref $permute.Integers))
  (local $tmp i32)
  (local.set $v (struct.get $Permute $v (local.get $this)))
  (local.set $tmp
    (array.get $permute.Integers (local.get $v) (local.get $i)))
  (array.set $permute.Integers (local.get $v) (local.get $i)
    (array.get $permute.Integers (local.get $v) (local.get $j)))
  (array.set $permute.Integers (local.get $v) (local.get $j)
    (local.get $tmp)))

;; Benchmark.innerBenchmarkLoop, for Permute
(func $Permute.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $permute (ref $Permute))
  (local $i i32)
  (local.set $permute (ref.cast (ref $Permute) (local.get $this)))
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if
        (i32.eqz
          (call $Permute.verifyResult
            (local.get $permute)
            (call $Permute.benchmark (local.get $permute))))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $Permute.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Permute
    (ref.func $Permute.innerBenchmarkLoop)
    (i32.const 0)
    (i32.const 0)
    (array.new_fixed $permute.Integers 0)))
