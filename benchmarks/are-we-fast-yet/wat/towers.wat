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
;; Are We Fast Yet benchmarks: towers.js.

;; class TowersDisk
(type $TowersDisk
  (struct
    (field $size i32)
    (field $next (mut (ref null $TowersDisk)))))

(type $towers.Piles (array (mut (ref null $TowersDisk))))

;; class Towers. `piles` is null in the JavaScript version until
;; `benchmark` first runs. Here it starts as an empty array, so that the
;; field cannot be null and reading it needs no check.
(type $Towers
  (sub final $Benchmark
    (struct
      (field $innerBenchmarkLoop (ref $Benchmark.innerBenchmarkLoop))
      (field $piles (mut (ref $towers.Piles)))
      (field $movesDone (mut i32)))))

(elem declare func $Towers.innerBenchmarkLoop)

(data (i32.const 0x500) "Cannot put a big disk on a smaller one\n\00")
(data (i32.const 0x540) "Attempting to remove a disk from an empty pile\n\00")

;; TowersDisk.pileSize
(func $TowersDisk.pileSize (param $this (ref $TowersDisk)) (result i32)
  (block $nextIsNull
    (return
      (i32.add
        (i32.const 1)
        (call $TowersDisk.pileSize
          (br_on_null $nextIsNull
            (struct.get $TowersDisk $next (local.get $this)))))))
  (i32.const 1))

;; Towers.benchmark
(func $Towers.benchmark (param $this (ref $Towers)) (result i32)
  (struct.set $Towers $piles (local.get $this)
    (array.new_default $towers.Piles (i32.const 3)))
  (call $Towers.buildTowerAt (local.get $this) (i32.const 0) (i32.const 13))
  (struct.set $Towers $movesDone (local.get $this) (i32.const 0))
  (call $Towers.moveDisks
    (local.get $this) (i32.const 13) (i32.const 0) (i32.const 1))
  (struct.get $Towers $movesDone (local.get $this)))

;; Towers.verifyResult
(func $Towers.verifyResult
  (param $this (ref $Towers)) (param $result i32) (result i32)
  (local $piles (ref $towers.Piles))
  (local.set $piles (struct.get $Towers $piles (local.get $this)))
  (block $false
    (br_if $false (i32.ne (local.get $result) (i32.const 8191)))
    (br_if $false
      (i32.eqz
        (ref.is_null
          (array.get $towers.Piles (local.get $piles) (i32.const 0)))))
    (br_if $false
      (i32.ne
        (call $TowersDisk.pileSize
          (br_on_null $false
            (array.get $towers.Piles (local.get $piles) (i32.const 1))))
        (i32.const 13)))
    (return
      (ref.is_null
        (array.get $towers.Piles (local.get $piles) (i32.const 2)))))
  (i32.const 0))

;; Towers.pushDisk
(func $Towers.pushDisk
  (param $this (ref $Towers)) (param $disk (ref $TowersDisk)) (param $pile i32)
  (local $piles (ref $towers.Piles))
  (local $top (ref null $TowersDisk))
  (local.set $piles (struct.get $Towers $piles (local.get $this)))
  (local.set $top
    (array.get $towers.Piles (local.get $piles) (local.get $pile)))
  (block $allowed
    ;; `top` is null, or `disk` is smaller than `top`.
    (br_if $allowed
      (i32.gt_s
        (struct.get $TowersDisk $size (br_on_null $allowed (local.get $top)))
        (struct.get $TowersDisk $size (local.get $disk))))
    (call $harness.throw (i32.const 0x500)))

  (struct.set $TowersDisk $next (local.get $disk) (local.get $top))
  (array.set $towers.Piles (local.get $piles) (local.get $pile)
    (local.get $disk)))

;; Towers.popDiskFrom
(func $Towers.popDiskFrom
  (param $this (ref $Towers)) (param $pile i32) (result (ref $TowersDisk))
  (local $piles (ref $towers.Piles))
  (local $top (ref $TowersDisk))
  (local.set $piles (struct.get $Towers $piles (local.get $this)))
  (local.set $top
    (block $found (result (ref $TowersDisk))
      (br_on_non_null $found
        (array.get $towers.Piles (local.get $piles) (local.get $pile)))
      (call $harness.throw (i32.const 0x540))
      (unreachable)))

  (array.set $towers.Piles (local.get $piles) (local.get $pile)
    (struct.get $TowersDisk $next (local.get $top)))
  (struct.set $TowersDisk $next (local.get $top) (ref.null $TowersDisk))
  (local.get $top))

;; Towers.moveTopDisk
(func $Towers.moveTopDisk
  (param $this (ref $Towers)) (param $fromPile i32) (param $toPile i32)
  (call $Towers.pushDisk
    (local.get $this)
    (call $Towers.popDiskFrom (local.get $this) (local.get $fromPile))
    (local.get $toPile))
  (struct.set $Towers $movesDone (local.get $this)
    (i32.add (struct.get $Towers $movesDone (local.get $this)) (i32.const 1))))

;; Towers.buildTowerAt
(func $Towers.buildTowerAt
  (param $this (ref $Towers)) (param $pile i32) (param $disks i32)
  (local $i i32)
  (local.set $i (local.get $disks))
  (if (i32.gt_s (local.get $i) (i32.const 0))
    (then
      (loop $for
        (call $Towers.pushDisk
          (local.get $this)
          (struct.new $TowersDisk (local.get $i) (ref.null $TowersDisk))
          (local.get $pile))
        (br_if $for
          (i32.gt_s
            (local.tee $i (i32.sub (local.get $i) (i32.const 1)))
            (i32.const 0)))))))

;; Towers.moveDisks
(func $Towers.moveDisks
  (param $this (ref $Towers))
  (param $disks i32) (param $fromPile i32) (param $toPile i32)
  (local $otherPile i32)
  (if (i32.eq (local.get $disks) (i32.const 1))
    (then
      (call $Towers.moveTopDisk
        (local.get $this) (local.get $fromPile) (local.get $toPile)))
    (else
      (local.set $otherPile
        (i32.sub
          (i32.sub (i32.const 3) (local.get $fromPile))
          (local.get $toPile)))
      (call $Towers.moveDisks
        (local.get $this)
        (i32.sub (local.get $disks) (i32.const 1))
        (local.get $fromPile)
        (local.get $otherPile))
      (call $Towers.moveTopDisk
        (local.get $this) (local.get $fromPile) (local.get $toPile))
      (call $Towers.moveDisks
        (local.get $this)
        (i32.sub (local.get $disks) (i32.const 1))
        (local.get $otherPile)
        (local.get $toPile)))))

;; Benchmark.innerBenchmarkLoop, for Towers
(func $Towers.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $towers (ref $Towers))
  (local $i i32)
  (local.set $towers (ref.cast (ref $Towers) (local.get $this)))
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if
        (i32.eqz
          (call $Towers.verifyResult
            (local.get $towers)
            (call $Towers.benchmark (local.get $towers))))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $Towers.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Towers
    (ref.func $Towers.innerBenchmarkLoop)
    (array.new_fixed $towers.Piles 0)
    (i32.const 0)))
