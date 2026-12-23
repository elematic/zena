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
;; Are We Fast Yet benchmarks: bounce.js.

;; class Ball. The four numbers are always integers.
(type $Ball
  (struct
    (field $x (mut i32))
    (field $y (mut i32))
    (field $xVel (mut i32))
    (field $yVel (mut i32))))

;; The array of balls. `new Array(ballCount)` has empty slots until the
;; balls are stored, so the elements can be null.
(type $bounce.Balls (array (mut (ref null $Ball))))

(elem declare func $Bounce.innerBenchmarkLoop)

;; Math.abs
(func $bounce.abs (param $value i32) (result i32)
  (select
    (local.get $value)
    (i32.sub (i32.const 0) (local.get $value))
    (i32.ge_s (local.get $value) (i32.const 0))))

;; new Ball(random)
(func $Ball.new (param $random (ref $Random)) (result (ref $Ball))
  (struct.new $Ball
    (i32.rem_s (call $Random.next (local.get $random)) (i32.const 500))
    (i32.rem_s (call $Random.next (local.get $random)) (i32.const 500))
    (i32.sub
      (i32.rem_s (call $Random.next (local.get $random)) (i32.const 300))
      (i32.const 150))
    (i32.sub
      (i32.rem_s (call $Random.next (local.get $random)) (i32.const 300))
      (i32.const 150))))

;; Ball.bounce. xLimit and yLimit are the constant 500.
(func $Ball.bounce (param $this (ref $Ball)) (result i32)
  (local $x i32)
  (local $y i32)
  (local $bounced i32)

  (struct.set $Ball $x (local.get $this)
    (local.tee $x
      (i32.add
        (struct.get $Ball $x (local.get $this))
        (struct.get $Ball $xVel (local.get $this)))))
  (struct.set $Ball $y (local.get $this)
    (local.tee $y
      (i32.add
        (struct.get $Ball $y (local.get $this))
        (struct.get $Ball $yVel (local.get $this)))))

  (if (i32.gt_s (local.get $x) (i32.const 500))
    (then
      (struct.set $Ball $x (local.get $this) (local.tee $x (i32.const 500)))
      (struct.set $Ball $xVel (local.get $this)
        (i32.sub
          (i32.const 0)
          (call $bounce.abs (struct.get $Ball $xVel (local.get $this)))))
      (local.set $bounced (i32.const 1))))

  (if (i32.lt_s (local.get $x) (i32.const 0))
    (then
      (struct.set $Ball $x (local.get $this) (i32.const 0))
      (struct.set $Ball $xVel (local.get $this)
        (call $bounce.abs (struct.get $Ball $xVel (local.get $this))))
      (local.set $bounced (i32.const 1))))

  (if (i32.gt_s (local.get $y) (i32.const 500))
    (then
      (struct.set $Ball $y (local.get $this) (local.tee $y (i32.const 500)))
      (struct.set $Ball $yVel (local.get $this)
        (i32.sub
          (i32.const 0)
          (call $bounce.abs (struct.get $Ball $yVel (local.get $this)))))
      (local.set $bounced (i32.const 1))))

  (if (i32.lt_s (local.get $y) (i32.const 0))
    (then
      (struct.set $Ball $y (local.get $this) (i32.const 0))
      (struct.set $Ball $yVel (local.get $this)
        (call $bounce.abs (struct.get $Ball $yVel (local.get $this))))
      (local.set $bounced (i32.const 1))))

  (local.get $bounced))

;; Bounce.benchmark
(func $Bounce.benchmark (result i32)
  (local $random (ref $Random))
  (local $ballCount i32)
  (local $bounces i32)
  (local $balls (ref $bounce.Balls))
  (local $length i32)
  (local $i i32)
  (local $j i32)
  (local.set $random (call $Random.new))
  (local.set $ballCount (i32.const 100))
  (local.set $balls
    (array.new_default $bounce.Balls (local.get $ballCount)))

  (loop $for
    (array.set $bounce.Balls (local.get $balls) (local.get $i)
      (call $Ball.new (local.get $random)))
    (br_if $for
      (i32.lt_s
        (local.tee $i (i32.add (local.get $i) (i32.const 1)))
        (local.get $ballCount))))

  (local.set $i (i32.const 0))
  (loop $for
    ;; for (const ball of balls)
    (local.set $length (array.len (local.get $balls)))
    (local.set $j (i32.const 0))
    (loop $forOf
      (if
        (call $Ball.bounce
          (ref.as_non_null
            (array.get $bounce.Balls (local.get $balls) (local.get $j))))
        (then
          (local.set $bounces (i32.add (local.get $bounces) (i32.const 1)))))
      (br_if $forOf
        (i32.lt_s
          (local.tee $j (i32.add (local.get $j) (i32.const 1)))
          (local.get $length))))
    (br_if $for
      (i32.lt_s
        (local.tee $i (i32.add (local.get $i) (i32.const 1)))
        (i32.const 50))))
  (local.get $bounces))

;; Bounce.verifyResult
(func $Bounce.verifyResult (param $result i32) (result i32)
  (i32.eq (local.get $result) (i32.const 1331)))

;; Benchmark.innerBenchmarkLoop, for Bounce
(func $Bounce.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $i i32)
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if (i32.eqz (call $Bounce.verifyResult (call $Bounce.benchmark)))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $Bounce.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Benchmark (ref.func $Bounce.innerBenchmarkLoop)))
