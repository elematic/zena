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
;; Are We Fast Yet benchmarks: queens.js.

;; An array of booleans, a byte for each.
(type $queens.Booleans (array (mut i8)))

(type $queens.Integers (array (mut i32)))

;; class Queens. The four arrays are null in the JavaScript version until
;; `queens` first runs. Here they start as empty arrays, so that the
;; fields cannot be null and reading them needs no check.
(type $Queens
  (sub final $Benchmark
    (struct
      (field $innerBenchmarkLoop (ref $Benchmark.innerBenchmarkLoop))
      (field $freeMaxs (mut (ref $queens.Booleans)))
      (field $freeRows (mut (ref $queens.Booleans)))
      (field $freeMins (mut (ref $queens.Booleans)))
      (field $queenRows (mut (ref $queens.Integers)))
      (field $count (mut i32))
      (field $checksum (mut i32)))))

(elem declare func $Queens.innerBenchmarkLoop)

;; Queens.benchmark
(func $Queens.benchmark (param $this (ref $Queens)) (result i32)
  (local $result i32)
  (local $i i32)
  (struct.set $Queens $count (local.get $this) (i32.const 0))
  (struct.set $Queens $checksum (local.get $this) (i32.const 0))
  (local.set $result (i32.const 1))
  (loop $for
    ;; result = result && this.queens()
    (if (local.get $result)
      (then (local.set $result (call $Queens.queens (local.get $this)))))
    (br_if $for
      (i32.lt_s
        (local.tee $i (i32.add (local.get $i) (i32.const 1)))
        (i32.const 10))))
  (local.get $result))

;; Queens.verifyResult
(func $Queens.verifyResult
  (param $this (ref $Queens)) (param $result i32) (result i32)
  (if (i32.eqz (local.get $result))
    (then (return (i32.const 0))))
  (if (i32.ne (struct.get $Queens $count (local.get $this)) (i32.const 1130))
    (then (return (i32.const 0))))
  (i32.eq (struct.get $Queens $checksum (local.get $this)) (i32.const 20884)))

;; Queens.queens
(func $Queens.queens (param $this (ref $Queens)) (result i32)
  (local $result i32)
  (local $queenRows (ref $queens.Integers))
  (struct.set $Queens $freeRows (local.get $this)
    (array.new $queens.Booleans (i32.const 1) (i32.const 8)))
  (struct.set $Queens $freeMaxs (local.get $this)
    (array.new $queens.Booleans (i32.const 1) (i32.const 16)))
  (struct.set $Queens $freeMins (local.get $this)
    (array.new $queens.Booleans (i32.const 1) (i32.const 16)))
  (struct.set $Queens $queenRows (local.get $this)
    (array.new $queens.Integers (i32.const -1) (i32.const 8)))

  (local.set $result (call $Queens.placeQueen (local.get $this) (i32.const 0)))
  (local.set $queenRows (struct.get $Queens $queenRows (local.get $this)))
  (struct.set $Queens $checksum (local.get $this)
    (i32.and
      (i32.add
        (i32.mul
          (i32.add
            (i32.mul
              (struct.get $Queens $checksum (local.get $this))
              (i32.const 31))
            (array.get $queens.Integers (local.get $queenRows) (i32.const 0)))
          (i32.const 31))
        (array.get $queens.Integers (local.get $queenRows) (i32.const 7)))
      (i32.const 65535)))
  (local.get $result))

;; Queens.placeQueen
(func $Queens.placeQueen (param $this (ref $Queens)) (param $c i32) (result i32)
  (local $r i32)
  (struct.set $Queens $count (local.get $this)
    (i32.add (struct.get $Queens $count (local.get $this)) (i32.const 1)))
  (loop $for
    (if
      (call $Queens.getRowColumn
        (local.get $this) (local.get $r) (local.get $c))
      (then
        (array.set $queens.Integers
          (struct.get $Queens $queenRows (local.get $this))
          (local.get $r)
          (local.get $c))
        (call $Queens.setRowColumn
          (local.get $this) (local.get $r) (local.get $c) (i32.const 0))

        (if (i32.eq (local.get $c) (i32.const 7))
          (then (return (i32.const 1))))

        (if
          (call $Queens.placeQueen
            (local.get $this)
            (i32.add (local.get $c) (i32.const 1)))
          (then (return (i32.const 1))))
        (call $Queens.setRowColumn
          (local.get $this) (local.get $r) (local.get $c) (i32.const 1))))
    (br_if $for
      (i32.lt_s
        (local.tee $r (i32.add (local.get $r) (i32.const 1)))
        (i32.const 8))))
  (i32.const 0))

;; Queens.getRowColumn
(func $Queens.getRowColumn
  (param $this (ref $Queens)) (param $r i32) (param $c i32) (result i32)
  (if
    (i32.eqz
      (array.get_u $queens.Booleans
        (struct.get $Queens $freeRows (local.get $this))
        (local.get $r)))
    (then (return (i32.const 0))))
  (if
    (i32.eqz
      (array.get_u $queens.Booleans
        (struct.get $Queens $freeMaxs (local.get $this))
        (i32.add (local.get $c) (local.get $r))))
    (then (return (i32.const 0))))
  (array.get_u $queens.Booleans
    (struct.get $Queens $freeMins (local.get $this))
    (i32.add (i32.sub (local.get $c) (local.get $r)) (i32.const 7))))

;; Queens.setRowColumn
(func $Queens.setRowColumn
  (param $this (ref $Queens)) (param $r i32) (param $c i32) (param $v i32)
  (array.set $queens.Booleans
    (struct.get $Queens $freeRows (local.get $this))
    (local.get $r)
    (local.get $v))
  (array.set $queens.Booleans
    (struct.get $Queens $freeMaxs (local.get $this))
    (i32.add (local.get $c) (local.get $r))
    (local.get $v))
  (array.set $queens.Booleans
    (struct.get $Queens $freeMins (local.get $this))
    (i32.add (i32.sub (local.get $c) (local.get $r)) (i32.const 7))
    (local.get $v)))

;; Benchmark.innerBenchmarkLoop, for Queens
(func $Queens.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $queens (ref $Queens))
  (local $i i32)
  (local.set $queens (ref.cast (ref $Queens) (local.get $this)))
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if
        (i32.eqz
          (call $Queens.verifyResult
            (local.get $queens)
            (call $Queens.benchmark (local.get $queens))))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $Queens.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Queens
    (ref.func $Queens.innerBenchmarkLoop)
    (array.new_fixed $queens.Booleans 0)
    (array.new_fixed $queens.Booleans 0)
    (array.new_fixed $queens.Booleans 0)
    (array.new_fixed $queens.Integers 0)
    (i32.const 0)
    (i32.const 0)))
