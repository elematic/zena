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
;; Are We Fast Yet benchmarks: storage.js.

;; A node of the tree is an array of four nodes. A leaf is an array of
;; one to ten empty slots.
(type $storage.Array (array (mut anyref)))

;; class Storage
(type $Storage
  (sub final $Benchmark
    (struct
      (field $innerBenchmarkLoop (ref $Benchmark.innerBenchmarkLoop))
      (field $count (mut i32))
      (field $leafSum (mut i32)))))

(elem declare func $Storage.innerBenchmarkLoop)

;; Storage.benchmark
(func $Storage.benchmark (param $this (ref $Storage)) (result i32)
  (local $random (ref $Random))
  (local.set $random (call $Random.new))
  (struct.set $Storage $count (local.get $this) (i32.const 0))
  (struct.set $Storage $leafSum (local.get $this) (i32.const 0))
  (drop
    (call $Storage.buildTreeDepth
      (local.get $this) (i32.const 7) (local.get $random)))
  (struct.get $Storage $leafSum (local.get $this)))

;; Storage.verifyResult
(func $Storage.verifyResult
  (param $this (ref $Storage)) (param $result i32) (result i32)
  (if (result i32) (i32.eq (local.get $result) (i32.const 22420))
    (then
      (i32.eq (struct.get $Storage $count (local.get $this)) (i32.const 5461)))
    (else (i32.const 0))))

;; Storage.buildTreeDepth
(func $Storage.buildTreeDepth
  (param $this (ref $Storage)) (param $depth i32) (param $random (ref $Random))
  (result (ref $storage.Array))
  (local $leaf (ref $storage.Array))
  (local $arr (ref $storage.Array))
  (local $i i32)
  (struct.set $Storage $count (local.get $this)
    (i32.add (struct.get $Storage $count (local.get $this)) (i32.const 1)))
  (if (i32.eq (local.get $depth) (i32.const 1))
    (then
      (local.set $leaf
        (array.new_default $storage.Array
          (i32.add
            (i32.rem_s (call $Random.next (local.get $random)) (i32.const 10))
            (i32.const 1))))
      (struct.set $Storage $leafSum (local.get $this)
        (i32.add
          (struct.get $Storage $leafSum (local.get $this))
          (array.len (local.get $leaf))))
      (return (local.get $leaf))))
  (local.set $arr (array.new_default $storage.Array (i32.const 4)))
  (loop $for
    (array.set $storage.Array (local.get $arr) (local.get $i)
      (call $Storage.buildTreeDepth
        (local.get $this)
        (i32.sub (local.get $depth) (i32.const 1))
        (local.get $random)))
    (br_if $for
      (i32.lt_s
        (local.tee $i (i32.add (local.get $i) (i32.const 1)))
        (i32.const 4))))
  (local.get $arr))

;; Benchmark.innerBenchmarkLoop, for Storage
(func $Storage.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $storage (ref $Storage))
  (local $i i32)
  (local.set $storage (ref.cast (ref $Storage) (local.get $this)))
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if
        (i32.eqz
          (call $Storage.verifyResult
            (local.get $storage)
            (call $Storage.benchmark (local.get $storage))))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $Storage.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Storage
    (ref.func $Storage.innerBenchmarkLoop)
    (i32.const 0)
    (i32.const 0)))
