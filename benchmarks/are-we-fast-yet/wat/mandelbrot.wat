;; This benchmark is adapted to match the SOM version.
;;
;; Copyright © 2004-2013 Brent Fulgham
;;
;; All rights reserved.
;;
;; Redistribution and use in source and binary forms, with or without
;; modification, are permitted provided that the following conditions are met:
;;
;;   * Redistributions of source code must retain the above copyright notice,
;;     this list of conditions and the following disclaimer.
;;
;;   * Redistributions in binary form must reproduce the above copyright notice,
;;     this list of conditions and the following disclaimer in the documentation
;;     and/or other materials provided with the distribution.
;;
;;   * Neither the name of "The Computer Language Benchmarks Game" nor the name
;;     of "The Computer Language Shootout Benchmarks" nor the names of its
;;     contributors may be used to endorse or promote products derived from this
;;     software without specific prior written permission.
;;
;; THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
;; AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
;; IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
;; DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE LIABLE
;; FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
;; DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
;; SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
;; CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
;; OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
;; OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
;;
;; The Computer Language Benchmarks Game
;; http://benchmarksgame.alioth.debian.org
;;
;;  contributed by Karl von Laudermann
;;  modified by Jeremy Echols
;;  modified by Detlef Reichl
;;  modified by Joseph LaFata
;;  modified by Peter Zotov
;;
;; http://benchmarksgame.alioth.debian.org/u64q/program.php?test=mandelbrot&lang=yarv&id=3
;;
;; Hand-written WebAssembly text, following the JavaScript version of the
;; Are We Fast Yet benchmarks: mandelbrot.js.

(elem declare func $Mandelbrot.innerBenchmarkLoop)

(data (i32.const 0x400) "No verification result for \00")
(data (i32.const 0x420) " found\n\00")
(data (i32.const 0x430) "Result is: \00")
(data (i32.const 0x440) "\n\00")

;; Mandelbrot.verifyResult
(func $Mandelbrot.verifyResult
  (param $result i32) (param $innerIterations i32) (result i32)
  (if (i32.eq (local.get $innerIterations) (i32.const 1))
    (then (return (i32.eq (local.get $result) (i32.const 128)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 30))
    (then (return (i32.eq (local.get $result) (i32.const 13243)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 50))
    (then (return (i32.eq (local.get $result) (i32.const 37233)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 80))
    (then (return (i32.eq (local.get $result) (i32.const 84972)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 130))
    (then (return (i32.eq (local.get $result) (i32.const 232154)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 220))
    (then (return (i32.eq (local.get $result) (i32.const 639352)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 370))
    (then (return (i32.eq (local.get $result) (i32.const 1785368)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 500))
    (then (return (i32.eq (local.get $result) (i32.const 3233055)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 600))
    (then (return (i32.eq (local.get $result) (i32.const 4605659)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 750))
    (then (return (i32.eq (local.get $result) (i32.const 7201862)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 1000))
    (then (return (i32.eq (local.get $result) (i32.const 12761391)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 1700))
    (then (return (i32.eq (local.get $result) (i32.const 36933170)))))
  (if (i32.eq (local.get $innerIterations) (i32.const 2800))
    (then (return (i32.eq (local.get $result) (i32.const 99817673)))))

  (call $harness.print (i32.const 0x400))
  (call $harness.printInteger (i64.extend_i32_s (local.get $innerIterations)))
  (call $harness.print (i32.const 0x420))
  (call $harness.print (i32.const 0x430))
  (call $harness.printInteger (i64.extend_i32_s (local.get $result)))
  (call $harness.print (i32.const 0x440))
  (i32.const 0))

;; Mandelbrot.mandelbrot
(func $Mandelbrot.mandelbrot (param $size i32) (result i32)
  (local $sum i32)
  (local $byteAcc i32)
  (local $bitNum i32)
  (local $y i32)
  (local $x i32)
  (local $z i32)
  (local $notDone i32)
  (local $escape i32)
  (local $ci f64)
  (local $cr f64)
  (local $zr f64)
  (local $zi f64)
  (local $zrzr f64)
  (local $zizi f64)

  (if (i32.lt_s (local.get $y) (local.get $size))
    (then
      (loop $whileY
        (local.set $ci
          (f64.sub
            (f64.div
              (f64.mul (f64.const 2.0) (f64.convert_i32_s (local.get $y)))
              (f64.convert_i32_s (local.get $size)))
            (f64.const 1.0)))
        (local.set $x (i32.const 0))

        ;; `size` is above `y`, which is 0 or more, so the loop over `x`
        ;; runs at least once.
        (loop $whileX
          (local.set $zrzr (f64.const 0.0))
          (local.set $zi (f64.const 0.0))
          (local.set $zizi (f64.const 0.0))
          (local.set $cr
            (f64.sub
              (f64.div
                (f64.mul (f64.const 2.0) (f64.convert_i32_s (local.get $x)))
                (f64.convert_i32_s (local.get $size)))
              (f64.const 1.5)))

          (local.set $z (i32.const 0))
          (local.set $notDone (i32.const 1))
          (local.set $escape (i32.const 0))
          ;; while (notDone && z < 50), which is true the first time.
          (loop $whileZ
            (local.set $zr
              (f64.add
                (f64.sub (local.get $zrzr) (local.get $zizi))
                (local.get $cr)))
            (local.set $zi
              (f64.add
                (f64.mul
                  (f64.mul (f64.const 2.0) (local.get $zr))
                  (local.get $zi))
                (local.get $ci)))

            ;; preserve recalculation
            (local.set $zrzr (f64.mul (local.get $zr) (local.get $zr)))
            (local.set $zizi (f64.mul (local.get $zi) (local.get $zi)))

            (if
              (f64.gt
                (f64.add (local.get $zrzr) (local.get $zizi))
                (f64.const 4.0))
              (then
                (local.set $notDone (i32.const 0))
                (local.set $escape (i32.const 1))))
            (local.set $z (i32.add (local.get $z) (i32.const 1)))
            (br_if $whileZ
              (i32.and
                (local.get $notDone)
                (i32.lt_s (local.get $z) (i32.const 50)))))

          (local.set $byteAcc
            (i32.add
              (i32.shl (local.get $byteAcc) (i32.const 1))
              (local.get $escape)))
          (local.set $bitNum (i32.add (local.get $bitNum) (i32.const 1)))

          ;; Code is very similar for these cases, but using separate
          ;; blocks ensures we skip the shifting when it's unnecessary,
          ;; which is most cases.
          (if (i32.eq (local.get $bitNum) (i32.const 8))
            (then
              (local.set $sum (i32.add (local.get $sum) (local.get $byteAcc)))
              (local.set $byteAcc (i32.const 0))
              (local.set $bitNum (i32.const 0)))
            (else
              (if
                (i32.eq
                  (local.get $x)
                  (i32.sub (local.get $size) (i32.const 1)))
                (then
                  (local.set $byteAcc
                    (i32.shl
                      (local.get $byteAcc)
                      (i32.sub (i32.const 8) (local.get $bitNum))))
                  (local.set $sum
                    (i32.add (local.get $sum) (local.get $byteAcc)))
                  (local.set $byteAcc (i32.const 0))
                  (local.set $bitNum (i32.const 0))))))
          (br_if $whileX
            (i32.lt_s
              (local.tee $x (i32.add (local.get $x) (i32.const 1)))
              (local.get $size))))
        (br_if $whileY
          (i32.lt_s
            (local.tee $y (i32.add (local.get $y) (i32.const 1)))
            (local.get $size))))))
  (local.get $sum))

;; Mandelbrot.innerBenchmarkLoop
(func $Mandelbrot.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (call $Mandelbrot.verifyResult
    (call $Mandelbrot.mandelbrot (local.get $innerIterations))
    (local.get $innerIterations)))

;; exports.newInstance
(func $Mandelbrot.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $Benchmark (ref.func $Mandelbrot.innerBenchmarkLoop)))
