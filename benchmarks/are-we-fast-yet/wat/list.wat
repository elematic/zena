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
;; Are We Fast Yet benchmarks: list.js.

;; class Element
(type $Element
  (struct
    (field $val i32)
    (field $next (ref null $Element))))

;; class List
(type $List
  (sub final $Benchmark
    (struct
      (field $innerBenchmarkLoop (ref $Benchmark.innerBenchmarkLoop))
      (field $takCount (mut i32)))))

(elem declare func $List.innerBenchmarkLoop)

;; Element.sum
(func $Element.sum (param $this (ref $Element)) (result i32)
  (block $nextIsNull
    (return
      (i32.add
        (struct.get $Element $val (local.get $this))
        (call $Element.sum
          (br_on_null $nextIsNull
            (struct.get $Element $next (local.get $this)))))))
  (struct.get $Element $val (local.get $this)))

;; Element.length
(func $Element.length (param $this (ref $Element)) (result i32)
  (block $nextIsNull
    (return
      (i32.add
        (i32.const 1)
        (call $Element.length
          (br_on_null $nextIsNull
            (struct.get $Element $next (local.get $this)))))))
  (i32.const 1))

;; List.benchmark
(func $List.benchmark (param $this (ref $List)) (result i32)
  (local $result (ref $Element))
  (struct.set $List $takCount (local.get $this) (i32.const 0))
  (local.set $result
    (ref.as_non_null
      (call $List.tak
        (local.get $this)
        (call $List.makeList (i32.const 15))
        (call $List.makeList (i32.const 10))
        (call $List.makeList (i32.const 6)))))
  (i32.add
    (call $Element.length (local.get $result))
    (call $Element.sum (local.get $result))))

;; List.makeList
(func $List.makeList (param $length i32) (result (ref null $Element))
  (if (i32.eqz (local.get $length))
    (then (return (ref.null $Element))))
  (struct.new $Element
    (local.get $length)
    (call $List.makeList (i32.sub (local.get $length) (i32.const 1)))))

;; List.isShorterThan
(func $List.isShorterThan
  (param $x (ref null $Element)) (param $y (ref null $Element)) (result i32)
  (local $xTail (ref null $Element))
  (local $yTail (ref null $Element))
  (local $yElement (ref $Element))
  (local.set $xTail (local.get $x))
  (local.set $yTail (local.get $y))

  (block $yTailIsNull
    (block $xTailIsNull
      (loop $while
        (local.set $yElement (br_on_null $yTailIsNull (local.get $yTail)))
        (local.set $xTail
          (struct.get $Element $next
            (br_on_null $xTailIsNull (local.get $xTail))))
        (local.set $yTail (struct.get $Element $next (local.get $yElement)))
        (br $while)))
    (return (i32.const 1)))
  (i32.const 0))

;; List.tak
(func $List.tak
  (param $this (ref $List))
  (param $x (ref null $Element))
  (param $y (ref null $Element))
  (param $z (ref null $Element))
  (result (ref null $Element))
  (struct.set $List $takCount (local.get $this)
    (i32.add (struct.get $List $takCount (local.get $this)) (i32.const 1)))
  (if (call $List.isShorterThan (local.get $y) (local.get $x))
    (then
      (return
        (call $List.tak
          (local.get $this)
          (call $List.tak
            (local.get $this)
            (struct.get $Element $next (local.get $x))
            (local.get $y)
            (local.get $z))
          (call $List.tak
            (local.get $this)
            (struct.get $Element $next (local.get $y))
            (local.get $z)
            (local.get $x))
          (call $List.tak
            (local.get $this)
            (struct.get $Element $next (local.get $z))
            (local.get $x)
            (local.get $y))))))
  (local.get $z))

;; List.verifyResult
(func $List.verifyResult
  (param $this (ref $List)) (param $result i32) (result i32)
  (if (result i32) (i32.eq (i32.const 65) (local.get $result))
    (then
      (i32.eq (i32.const 2809) (struct.get $List $takCount (local.get $this))))
    (else (i32.const 0))))

;; Benchmark.innerBenchmarkLoop, for List
(func $List.innerBenchmarkLoop (type $Benchmark.innerBenchmarkLoop)
  (param $this (ref $Benchmark)) (param $innerIterations i32) (result i32)
  (local $list (ref $List))
  (local $i i32)
  (local.set $list (ref.cast (ref $List) (local.get $this)))
  (block $done
    (loop $for
      (br_if $done (i32.ge_s (local.get $i) (local.get $innerIterations)))
      (if
        (i32.eqz
          (call $List.verifyResult
            (local.get $list)
            (call $List.benchmark (local.get $list))))
        (then (return (i32.const 0))))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for)))
  (i32.const 1))

;; exports.newInstance
(func $List.newInstance (type $Benchmark.newInstance)
  (result (ref $Benchmark))
  (struct.new $List (ref.func $List.innerBenchmarkLoop) (i32.const 0)))
