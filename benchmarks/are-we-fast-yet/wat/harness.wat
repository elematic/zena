;; This code is derived from the SOM benchmarks, see AUTHORS.md file.
;;
;; Copyright (c) 2015-2022 Stefan Marr <git@stefan-marr.de>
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
;; Are We Fast Yet benchmarks: harness.js and run.js.
;;
;; The module is a WASI preview 1 command:
;;
;;   wasmtime run wat.wasm <benchmark> [num-iterations [inner-iter]]
;;
;; The source is benchmark.wat, this file, som.wat and one file for each
;; benchmark. None of them has a `(module ...)` wrapper, so the files
;; concatenated are one module:
;;
;;   cat benchmark.wat harness.wat som.wat bounce.wat list.wat \
;;     mandelbrot.wat nbody.wat permute.wat queens.wat sieve.wat \
;;     storage.wat towers.wat | wasm-tools parse -o wat.wasm
;;
;; benchmark.wat comes first because a type can refer only to types defined
;; before it, and the types here and in the benchmarks refer to its types.
;; This file comes next because imports must precede the other functions.
;; The files after it can be in any order.
;;
;; The benchmarks keep their data in WasmGC structs and arrays. The linear
;; memory is only for talking to WASI. Its layout:
;;
;;   0x000  the buffer descriptor (address, length) that fd_write reads
;;   0x008  the number of bytes fd_write wrote
;;   0x010  the time clock_time_get wrote (u64 nanoseconds)
;;   0x018  the argument count, then the size of the argument strings
;;   0x020  32 bytes for the digits of a number being printed
;;   0x040  the texts of this file
;;   0x1e0  18 bytes for the point and the digits after it of a float
;;          being printed
;;   0x400  the texts of mandelbrot.wat
;;   0x480  the texts of nbody.wat
;;   0x500  the texts of towers.wat
;;   0x800  the argument pointers, then the argument strings
;;
;; Every text ends with a zero byte, as the arguments do.

(import "wasi_snapshot_preview1" "args_sizes_get"
  (func $wasi.args_sizes_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "args_get"
  (func $wasi.args_get (param i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "fd_write"
  (func $wasi.fd_write (param i32 i32 i32 i32) (result i32)))
(import "wasi_snapshot_preview1" "clock_time_get"
  (func $wasi.clock_time_get (param i32 i64 i32) (result i32)))
(import "wasi_snapshot_preview1" "proc_exit"
  (func $wasi.proc_exit (param i32)))

(memory (export "memory") 1)

(data (i32.const 0x040) "Starting \00")
(data (i32.const 0x050) " benchmark ...\n\00")
(data (i32.const 0x060) ": iterations=\00")
(data (i32.const 0x070) " runtime: \00")
(data (i32.const 0x080) " average: \00")
(data (i32.const 0x090) "us total: \00")
(data (i32.const 0x0a0) "us\n\00")
(data (i32.const 0x0a8) "\n\00")
(data (i32.const 0x0b0) "Total Runtime: \00")
(data (i32.const 0x0c0) "Benchmark failed with incorrect result\n\00")
(data (i32.const 0x0f0) "No benchmark found with the name: \00")
(data (i32.const 0x120) "Not a number: \00")
(data (i32.const 0x130) "NaN\00")
(data (i32.const 0x138) "-\00")

(data (i32.const 0x140) "Bounce\00")
(data (i32.const 0x150) "List\00")
(data (i32.const 0x160) "Mandelbrot\00")
(data (i32.const 0x170) "NBody\00")
(data (i32.const 0x180) "Permute\00")
(data (i32.const 0x190) "Queens\00")
(data (i32.const 0x1a0) "Sieve\00")
(data (i32.const 0x1b0) "Storage\00")
(data (i32.const 0x1c0) "Towers\00")

(data (i32.const 0x200)
  "harness [benchmark] [num-iterations [inner-iter]]\n"
  "\n"
  "  benchmark      - benchmark class name\n"
  "  num-iterations - number of times to execute benchmark, default: 1\n"
  "  inner-iter     - number of times the benchmark is executed in an"
  " inner loop,\n"
  "                   which is measured in total, default: 1\n\00")

;; ---------------------------------------------------------------------
;; What the JavaScript version gets from Node: output, a clock, an exit
;; status, and conversions between numbers and text.

;; Writes `length` bytes at `text` to the file descriptor `fd`.
(func $harness.write (param $fd i32) (param $text i32) (param $length i32)
  (local $written i32)
  (block $done
    (loop $more
      (br_if $done (i32.eqz (local.get $length)))
      (i32.store (i32.const 0x000) (local.get $text))
      (i32.store (i32.const 0x004) (local.get $length))
      (br_if $done
        (call $wasi.fd_write
          (local.get $fd) (i32.const 0x000) (i32.const 1) (i32.const 0x008)))
      (local.set $written (i32.load (i32.const 0x008)))
      (br_if $done (i32.eqz (local.get $written)))
      (local.set $text (i32.add (local.get $text) (local.get $written)))
      (local.set $length (i32.sub (local.get $length) (local.get $written)))
      (br $more))))

;; The number of bytes before the zero byte that ends `text`.
(func $harness.length (param $text i32) (result i32)
  (local $end i32)
  (local.set $end (local.get $text))
  (block $done
    (loop $next
      (br_if $done (i32.eqz (i32.load8_u (local.get $end))))
      (local.set $end (i32.add (local.get $end) (i32.const 1)))
      (br $next)))
  (i32.sub (local.get $end) (local.get $text)))

;; process.stdout.write(text)
(func $harness.print (param $text i32)
  (call $harness.write
    (i32.const 1) (local.get $text) (call $harness.length (local.get $text))))

;; process.stderr.write(text)
(func $harness.printError (param $text i32)
  (call $harness.write
    (i32.const 2) (local.get $text) (call $harness.length (local.get $text))))

;; process.exit(status)
(func $harness.exit (param $status i32)
  (call $wasi.proc_exit (local.get $status))
  (unreachable))

;; throw new Error(message). The JavaScript version's errors are never
;; caught, so the program ends: the message goes to standard error and
;; the exit status is 1. `message` ends with a line feed.
(func $harness.throw (param $message i32)
  (call $harness.printError (local.get $message))
  (call $harness.exit (i32.const 1)))

;; Prints an integer in decimal.
(func $harness.printInteger (param $value i64)
  (local $rest i64)
  (local $at i32)
  ;; The digits are written backwards from the end of their buffer. The
  ;; divisions are unsigned so that the lowest i64, whose negation is
  ;; itself, prints correctly.
  (local.set $at (i32.const 0x040))
  (local.set $rest
    (select
      (i64.sub (i64.const 0) (local.get $value))
      (local.get $value)
      (i64.lt_s (local.get $value) (i64.const 0))))
  (loop $digits
    (local.set $at (i32.sub (local.get $at) (i32.const 1)))
    (i32.store8 (local.get $at)
      (i32.add
        (i32.const 48)
        (i32.wrap_i64 (i64.rem_u (local.get $rest) (i64.const 10)))))
    (local.set $rest (i64.div_u (local.get $rest) (i64.const 10)))
    (br_if $digits (i64.ne (local.get $rest) (i64.const 0))))
  (if (i64.lt_s (local.get $value) (i64.const 0))
    (then
      (local.set $at (i32.sub (local.get $at) (i32.const 1)))
      (i32.store8 (local.get $at) (i32.const 45))))
  (call $harness.write
    (i32.const 1) (local.get $at) (i32.sub (i32.const 0x040) (local.get $at))))

;; Prints a float in decimal, rounded to 17 digits after the point, with
;; no zeros at the end. Only NBody's energy is printed with it, when a
;; problem size has no expected value. That number is about -0.169, and
;; 17 digits after the point identify it. JavaScript prints the shortest
;; digits that identify the number, which can be fewer than these.
;;
;; The digits are exact for a number whose part after the point is 2^-8
;; or more. The function is wrong for a number of 2^63 or more.
(func $harness.printFloat (param $value f64)
  (local $whole i64)
  (local $fraction i64)
  (local $at i32)
  (local $end i32)
  (if (f64.ne (local.get $value) (local.get $value))
    (then
      (call $harness.print (i32.const 0x130))
      (return)))
  (if (f64.lt (local.get $value) (f64.const 0))
    (then
      (call $harness.print (i32.const 0x138))
      (local.set $value (f64.neg (local.get $value)))))
  (local.set $whole (i64.trunc_sat_f64_u (local.get $value)))
  ;; The part after the point, as a multiple of 2^-60.
  (local.set $fraction
    (i64.trunc_sat_f64_u
      (f64.mul
        (f64.sub (local.get $value) (f64.convert_i64_u (local.get $whole)))
        (f64.const 0x1p60))))

  ;; The point goes to 0x1e0 and the 17 digits to 0x1e1..0x1f1.
  (i32.store8 (i32.const 0x1e0) (i32.const 46))
  (local.set $at (i32.const 0x1e1))
  (loop $digits
    (local.set $fraction (i64.mul (local.get $fraction) (i64.const 10)))
    (i32.store8 (local.get $at)
      (i32.add
        (i32.const 48)
        (i32.wrap_i64 (i64.shr_u (local.get $fraction) (i64.const 60)))))
    (local.set $fraction
      (i64.and (local.get $fraction) (i64.const 0x0fffffffffffffff)))
    (br_if $digits
      (i32.lt_u
        (local.tee $at (i32.add (local.get $at) (i32.const 1)))
        (i32.const 0x1f2))))

  ;; Round up when what is left is a half or more: add one to the last
  ;; digit, carrying into the digits before it and into the whole part.
  (if (i64.ge_u (local.get $fraction) (i64.const 0x0800000000000000))
    (then
      (block $carried
        (loop $carry
          (local.set $at (i32.sub (local.get $at) (i32.const 1)))
          (if (i32.eq (local.get $at) (i32.const 0x1e0))
            (then
              (local.set $whole (i64.add (local.get $whole) (i64.const 1)))
              (br $carried)))
          (if (i32.ne (i32.load8_u (local.get $at)) (i32.const 57))
            (then
              (i32.store8 (local.get $at)
                (i32.add (i32.load8_u (local.get $at)) (i32.const 1)))
              (br $carried)))
          (i32.store8 (local.get $at) (i32.const 48))
          (br $carry)))))

  (call $harness.printInteger (local.get $whole))
  ;; `end` is one past the last digit that is not zero, or one past the
  ;; point when every digit is zero, in which case nothing more is printed.
  (local.set $end (i32.const 0x1f2))
  (block $found
    (loop $zeros
      (br_if $found
        (i32.ne
          (i32.load8_u (i32.sub (local.get $end) (i32.const 1)))
          (i32.const 48)))
      (local.set $end (i32.sub (local.get $end) (i32.const 1)))
      (br $zeros)))
  (if (i32.gt_u (local.get $end) (i32.const 0x1e1))
    (then
      (call $harness.write
        (i32.const 1)
        (i32.const 0x1e0)
        (i32.sub (local.get $end) (i32.const 0x1e0))))))

;; Whether the texts at `a` and `b` are the same.
(func $harness.equals (param $a i32) (param $b i32) (result i32)
  (local $byte i32)
  (loop $next
    (local.set $byte (i32.load8_u (local.get $a)))
    (if (i32.ne (local.get $byte) (i32.load8_u (local.get $b)))
      (then (return (i32.const 0))))
    (if (i32.eqz (local.get $byte))
      (then (return (i32.const 1))))
    (local.set $a (i32.add (local.get $a) (i32.const 1)))
    (local.set $b (i32.add (local.get $b) (i32.const 1)))
    (br $next))
  (unreachable))

;; parseInt(text, 10), for a text that is an i32 in decimal. Any other
;; text ends the program, where parseInt reads the digits a text starts
;; with and gives NaN when there are none.
(func $harness.parseInteger (param $text i32) (result i32)
  (local $at i32)
  (local $negative i32)
  (local $digit i32)
  (local $value i64)
  (local.set $at (local.get $text))
  (if (i32.eq (i32.load8_u (local.get $at)) (i32.const 45))
    (then
      (local.set $negative (i32.const 1))
      (local.set $at (i32.add (local.get $at) (i32.const 1)))))
  (block $notANumber
    ;; A sign with no digit after it, or an empty text.
    (br_if $notANumber (i32.eqz (i32.load8_u (local.get $at))))
    (block $end
      (loop $digits
        (br_if $end (i32.eqz (i32.load8_u (local.get $at))))
        (local.set $digit
          (i32.sub (i32.load8_u (local.get $at)) (i32.const 48)))
        (br_if $notANumber (i32.gt_u (local.get $digit) (i32.const 9)))
        (local.set $value
          (i64.add
            (i64.mul (local.get $value) (i64.const 10))
            (i64.extend_i32_u (local.get $digit))))
        (br_if $notANumber (i64.gt_s (local.get $value) (i64.const 0x80000000)))
        (local.set $at (i32.add (local.get $at) (i32.const 1)))
        (br $digits)))
    (if (local.get $negative)
      (then (return (i32.wrap_i64 (i64.sub (i64.const 0) (local.get $value))))))
    (br_if $notANumber (i64.gt_s (local.get $value) (i64.const 0x7fffffff)))
    (return (i32.wrap_i64 (local.get $value))))
  (call $harness.printError (i32.const 0x120))
  (call $harness.printError (local.get $text))
  (call $harness.printError (i32.const 0x0a8))
  (call $harness.exit (i32.const 1))
  (unreachable))

;; The monotonic clock, in nanoseconds: process.hrtime().
(func $harness.monotonicNanoseconds (result i64)
  (drop
    (call $wasi.clock_time_get (i32.const 1) (i64.const 1) (i32.const 0x010)))
  (i64.load (i32.const 0x010)))

;; ---------------------------------------------------------------------
;; run.js

;; class Run. `name` is the address of the first argument. `benchmarkSuite`
;; is the benchmark's newInstance function, where the JavaScript version
;; has the benchmark's file as an object. It is null when no benchmark has
;; the name, as the JavaScript version's is undefined.
(type $Run
  (struct
    (field $name i32)
    (field $benchmarkSuite (ref null $Benchmark.newInstance))
    (field $numIterations (mut i32))
    (field $innerIterations (mut i32))
    (field $total (mut i64))))

(elem declare func
  $Bounce.newInstance $List.newInstance $Mandelbrot.newInstance
  $NBody.newInstance $Permute.newInstance $Queens.newInstance
  $Sieve.newInstance $Storage.newInstance $Towers.newInstance)

;; new Run(name)
(func $Run.new (param $name i32) (result (ref $Run))
  (struct.new $Run
    (local.get $name)
    (call $Run.loadBenchmark (local.get $name))
    (i32.const 1)
    (i32.const 1)
    (i64.const 0)))

;; Run.loadBenchmark. The JavaScript version looks the name up in an
;; object that has all fourteen benchmarks. This module has nine.
(func $Run.loadBenchmark
  (param $name i32) (result (ref null $Benchmark.newInstance))
  (if (call $harness.equals (local.get $name) (i32.const 0x140))
    (then (return (ref.func $Bounce.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x150))
    (then (return (ref.func $List.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x160))
    (then (return (ref.func $Mandelbrot.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x170))
    (then (return (ref.func $NBody.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x180))
    (then (return (ref.func $Permute.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x190))
    (then (return (ref.func $Queens.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x1a0))
    (then (return (ref.func $Sieve.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x1b0))
    (then (return (ref.func $Storage.newInstance))))
  (if (call $harness.equals (local.get $name) (i32.const 0x1c0))
    (then (return (ref.func $Towers.newInstance))))
  (ref.null $Benchmark.newInstance))

;; Run.reportBenchmark
(func $Run.reportBenchmark (param $this (ref $Run))
  (local $numIterations i64)
  (local.set $numIterations
    (i64.extend_i32_s (struct.get $Run $numIterations (local.get $this))))
  (call $harness.print (struct.get $Run $name (local.get $this)))
  (call $harness.print (i32.const 0x060))
  (call $harness.printInteger (local.get $numIterations))
  (call $harness.print (i32.const 0x080))
  ;; Math.round(total / numIterations), in integers: the total is not
  ;; negative, and is 0 when the number of iterations is negative. With
  ;; no iterations the JavaScript version divides 0 by 0 and prints NaN.
  (if (i64.eqz (local.get $numIterations))
    (then (call $harness.print (i32.const 0x130)))
    (else
      (call $harness.printInteger
        (i64.div_s
          (i64.add
            (i64.shl (struct.get $Run $total (local.get $this)) (i64.const 1))
            (local.get $numIterations))
          (i64.shl (local.get $numIterations) (i64.const 1))))))
  (call $harness.print (i32.const 0x090))
  (call $harness.printInteger (struct.get $Run $total (local.get $this)))
  (call $harness.print (i32.const 0x0a0))
  (call $harness.print (i32.const 0x0a8)))

;; Run.printResult
(func $Run.printResult (param $this (ref $Run)) (param $runTime i64)
  (call $harness.print (struct.get $Run $name (local.get $this)))
  (call $harness.print (i32.const 0x060))
  (call $harness.printInteger (i64.const 1))
  (call $harness.print (i32.const 0x070))
  (call $harness.printInteger (local.get $runTime))
  (call $harness.print (i32.const 0x0a0)))

;; Run.measure
(func $Run.measure (param $this (ref $Run)) (param $bench (ref $Benchmark))
  (local $startTime i64)
  (local $runTime i64)
  (local.set $startTime (call $harness.monotonicNanoseconds))
  (if
    (i32.eqz
      (call_ref $Benchmark.innerBenchmarkLoop
        (local.get $bench)
        (struct.get $Run $innerIterations (local.get $this))
        (struct.get $Benchmark $innerBenchmarkLoop (local.get $bench))))
    (then (call $harness.throw (i32.const 0x0c0))))
  ;; Microseconds, with the rest cut off.
  (local.set $runTime
    (i64.div_u
      (i64.sub (call $harness.monotonicNanoseconds) (local.get $startTime))
      (i64.const 1000)))
  (call $Run.printResult (local.get $this) (local.get $runTime))
  (struct.set $Run $total (local.get $this)
    (i64.add (struct.get $Run $total (local.get $this)) (local.get $runTime))))

;; Run.doRuns
(func $Run.doRuns (param $this (ref $Run)) (param $bench (ref $Benchmark))
  (local $i i32)
  (block $done
    (loop $for
      (br_if $done
        (i32.ge_s
          (local.get $i)
          (struct.get $Run $numIterations (local.get $this))))
      (call $Run.measure (local.get $this) (local.get $bench))
      (local.set $i (i32.add (local.get $i) (i32.const 1)))
      (br $for))))

;; Run.printTotal
(func $Run.printTotal (param $this (ref $Run))
  (call $harness.print (i32.const 0x0b0))
  (call $harness.printInteger (struct.get $Run $total (local.get $this)))
  (call $harness.print (i32.const 0x0a0)))

;; Run.runBenchmark
(func $Run.runBenchmark (param $this (ref $Run))
  (call $harness.print (i32.const 0x040))
  (call $harness.print (struct.get $Run $name (local.get $this)))
  (call $harness.print (i32.const 0x050))

  (call $Run.doRuns
    (local.get $this)
    (call_ref $Benchmark.newInstance
      (block $found (result (ref $Benchmark.newInstance))
        (br_on_non_null $found
          (struct.get $Run $benchmarkSuite (local.get $this)))
        ;; The JavaScript version fails here with a TypeError, because
        ;; `benchmarkSuite` is undefined.
        (call $harness.printError (i32.const 0x0f0))
        (call $harness.printError (struct.get $Run $name (local.get $this)))
        (call $harness.printError (i32.const 0x0a8))
        (call $harness.exit (i32.const 1))
        (unreachable))))

  (call $Run.reportBenchmark (local.get $this))
  (call $harness.print (i32.const 0x0a8)))

;; ---------------------------------------------------------------------
;; harness.js

;; processArguments. `arguments` is the address of the argument pointers,
;; of which the first is the program's name.
(func $harness.processArguments
  (param $count i32) (param $arguments i32) (result (ref $Run))
  (local $run (ref $Run))
  (local.set $run (call $Run.new (i32.load offset=4 (local.get $arguments))))
  (if (i32.gt_s (local.get $count) (i32.const 2))
    (then
      (struct.set $Run $numIterations (local.get $run)
        (call $harness.parseInteger
          (i32.load offset=8 (local.get $arguments))))
      (if (i32.gt_s (local.get $count) (i32.const 3))
        (then
          (struct.set $Run $innerIterations (local.get $run)
            (call $harness.parseInteger
              (i32.load offset=12 (local.get $arguments))))))))
  (local.get $run))

;; printUsage
(func $harness.printUsage
  (call $harness.print (i32.const 0x200)))

;; The statements at the end of harness.js.
(func $harness.main (export "_start")
  (local $count i32)
  (local $end i32)
  (local $run (ref $Run))
  (drop (call $wasi.args_sizes_get (i32.const 0x018) (i32.const 0x01c)))
  (local.set $count (i32.load (i32.const 0x018)))
  ;; The pointers start at 0x800 and the strings follow them. Grow the
  ;; memory when they end beyond its one page.
  (local.set $end
    (i32.add
      (i32.add (i32.const 0x800) (i32.shl (local.get $count) (i32.const 2)))
      (i32.load (i32.const 0x01c))))
  (if (i32.gt_u (local.get $end) (i32.const 0x10000))
    (then
      (drop
        (memory.grow (i32.shr_u (local.get $end) (i32.const 16))))))
  (drop
    (call $wasi.args_get
      (i32.const 0x800)
      (i32.add (i32.const 0x800) (i32.shl (local.get $count) (i32.const 2)))))

  (if (i32.lt_s (local.get $count) (i32.const 2))
    (then
      (call $harness.printUsage)
      (call $harness.exit (i32.const 1))))

  (local.set $run
    (call $harness.processArguments (local.get $count) (i32.const 0x800)))
  (call $Run.runBenchmark (local.get $run))
  (call $Run.printTotal (local.get $run)))
