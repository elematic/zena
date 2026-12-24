# Are We Fast Yet, in Zena

The 14 benchmarks of
[Are We Fast Yet](https://github.com/smarr/are-we-fast-yet), ported to
Zena. The suite exists to compare language implementations: each benchmark
is written the same way in every language, with only the features most
languages share (objects, closures, arrays, strings), so a difference in
time is a difference between compilers and runtimes and not between
programs.

```sh
cd benchmarks/are-we-fast-yet
../../target/release/zena -O2 run harness.zena Richards 3 100
```

```
Starting Richards benchmark ...
Richards: iterations=1 runtime: 100968us
Richards: iterations=1 runtime: 99632us
Richards: iterations=1 runtime: 99751us
Richards: iterations=3 average: 100117us total: 300351us


Total Runtime: 300351us
```

The arguments are the suite's own: `harness.zena <benchmark> [num-iterations
[inner-iter]]`. Each of the `num-iterations` iterations is timed and printed
in the format [ReBench](https://github.com/smarr/ReBench) reads. An
iteration runs the benchmark `inner-iter` times, or for some benchmarks at a
problem size of `inner-iter`, and checks the result. The program exits with
1 when a result is wrong.

## The benchmarks

`inner-iter` is the value the suite's `rebench.conf` runs each benchmark
with.

| Benchmark  | File              | `inner-iter` | What it does                                       |
| :--------- | :---------------- | -----------: | :------------------------------------------------- |
| CD         | `cd.zena`         |          250 | Aircraft collision detection over a red-black tree |
| DeltaBlue  | `deltablue.zena`  |        12000 | A constraint solver                                |
| Havlak     | `havlak.zena`     |         1500 | Loop recognition in a control flow graph           |
| Json       | `json.zena`       |          100 | A JSON parser, on the text in `json-input.zena`    |
| Richards   | `richards.zena`   |          100 | An operating system kernel's task scheduler        |
| Bounce     | `bounce.zena`     |         1500 | Balls bouncing in a box                            |
| List       | `list.zena`       |         1500 | Recursive creation and traversal of linked lists   |
| Mandelbrot | `mandelbrot.zena` |          500 | The Mandelbrot set, as a checksum of its bits      |
| NBody      | `nbody.zena`      |       250000 | The orbits of the Sun and the four outer planets   |
| Permute    | `permute.zena`    |         1000 | The permutations of an array                       |
| Queens     | `queens.zena`     |         1000 | The eight queens problem                           |
| Sieve      | `sieve.zena`      |         3000 | The sieve of Eratosthenes                          |
| Storage    | `storage.zena`    |         1000 | A tree of arrays, to load the garbage collector    |
| Towers     | `towers.zena`     |          600 | The towers of Hanoi                                |

The other files:

- `harness.zena` reads the command line, and `run.zena` holds the list of
  benchmarks and the timing loop.
- `benchmark.zena` has the class every benchmark extends.
- `som.zena` is the suite's own collection library: `Vector`, `Set`,
  `Dictionary`, their identity variants, and `Random`. The suite's rules
  have every port use it in place of the language's standard collections,
  so that all ports run the same collection code.
- `test/` runs every benchmark once, and tests `som.zena` and the reading of a
  harness's output:
  `./target/release/zena test benchmarks/are-we-fast-yet/test` from the
  repository's root.

## Comparing implementations

```sh
npm run bench:awfy -- --implementations js-v8,zena-wasmtime,zena-v8 Richards Sieve
```

```
| Benchmark      |                    js-v8 |            zena-wasmtime |                  zena-v8 |
| :------------- | -----------------------: | -----------------------: | -----------------------: |
| Richards       |              54.02 ±0.9% |     100.75 ±2.1% (1.86x) |      40.03 ±0.9% (0.74x) |
| Sieve          |              34.85 ±3.8% |      42.05 ±0.3% (1.21x) |      17.14 ±0.6% (0.49x) |
| geometric mean |                    1.00x |                    1.50x |                    0.60x |

Standard deviation as a percentage of the mean: of the iterations within a process, then of the processes' means.

| Benchmark      |                    js-v8 |            zena-wasmtime |                  zena-v8 |
| :------------- | -----------------------: | -----------------------: | -----------------------: |
| Richards       |              3.1% / 1.2% |              2.1% / 2.9% |              0.5% / 1.2% |
| Sieve          |              5.6% / 5.3% |              1.0% / 0.4% |              5.5% / 0.8% |
```

`compare/compare.zena` runs the benchmarks on several implementations. A
cell is the mean time of an iteration in milliseconds, half the width of
that mean's 95% confidence interval and, in parentheses, the mean relative
to one implementation's. With no benchmark named it runs all 14, and with
no `--implementations` it runs every implementation. Run it from the
repository's root, on a machine that is doing nothing else: it prints the
load average it started at.

| Implementation            | What runs                                                                   |
| :------------------------ | :-------------------------------------------------------------------------- |
| `js-v8`                   | The suite's JavaScript version, on Node                                     |
| `zena-wasmtime`           | This port at `-O2`, on Wasmtime (`zena run`)                                |
| `zena-v8`                 | This port at `-O2` for the `zena-js` target (`harness-js.zena`), Node       |
| `rust-wasmtime`           | The Rust version in `rust/` at `opt-level=3`, on `wasmtime run`             |
| `rust-v8`                 | The same module, on Node                                                    |
| `assemblyscript-wasmtime` | The AssemblyScript version in `assemblyscript/` at `-O3`, on `wasmtime run` |
| `assemblyscript-v8`       | The same module, on Node                                                    |
| `wat-wasmtime`            | Nine of the benchmarks written in Wasm text in `wat/`, on `wasmtime run`    |
| `wat-v8`                  | The same module, on Node                                                    |

An implementation that does not have a benchmark gets a `-` in that
benchmark's row and in the row of the geometric mean, which is over all
the benchmarks that ran. When some implementation lacks a benchmark, a
last row has the geometric mean over the benchmarks that every
implementation has, so that its numbers can be compared along the row.

How a time is taken:

- **The program times itself.** Each implementation is a command that takes
  the harness's arguments and prints the harness's lines. It reads a
  monotonic clock before and after each iteration, so the time to start the
  process and the engine, and to compile and instantiate a Wasm module, is
  in no iteration.
- **A process warms up.** A process runs 20 iterations, with the
  `inner-iter` of the table above, and the tool leaves out the first 10, in
  which V8 is still compiling the code it runs. Wasmtime compiles the whole
  module before the first iteration, so its first iterations are like its
  last.
- **A sample is one process**: the mean of the iterations that are left.
  Iterations of one process share its heap and its compiled code, so they
  are not independent measurements, and processes are.
- **Samples are taken in rounds.** A round starts one process of each
  implementation in turn, and a benchmark gets 10 rounds, so a change in
  the machine's load falls on every implementation.
- **`zena:bench` does the statistics**, as it does for `zena bench`: the
  mean and its 95% confidence interval for each implementation, and the
  interval of the difference between each pair. A `~` before a ratio says
  that the interval of the difference from the baseline includes zero, so
  the samples do not show which of the two is faster. `--details` prints
  every pair.
- **The second table is the spread.** Its first number is the standard
  deviation of an iteration's time within a process, after the warm-up: it
  is high where some iterations stop for a collection, or where the engine
  is still compiling after the warm-up. Its second number is the standard
  deviation of the samples, which is how much one process differs from the
  next.

The tool takes a fixed number of samples. It does not keep sampling until
every difference is resolved, as `zena bench` does.

| Option                      | Default | Meaning                                             |
| :-------------------------- | :------ | :-------------------------------------------------- |
| `--implementations <names>` | all     | The implementations to run, separated by commas     |
| `--samples <n>`             | 10      | Processes for each benchmark on each implementation |
| `--iterations <n>`          | 20      | Iterations of a benchmark in one process            |
| `--warmup <n>`              | 10      | Leading iterations of a process left out            |
| `--baseline <name>`         | `js-v8` | The implementation the other times are relative to  |
| `--details`                 |         | Also print the difference between each pair         |
| `--json <path>`             |         | Also write every statistic and iteration to a file  |

The suite's versions in other languages are not in this repository. The
tool fetches the suite at the commit `upstreamCommit` names into
`benchmarks/out/are-we-fast-yet/`, once.

`zena-v8` runs through `compare/run-on-node.js`, which instantiates the
module with `@zena-lang/runtime` and passes the three arguments to `main`.

## How the port follows the suite's rules

The port was made from the Java version, with the JavaScript and C++
versions for the places where Java differs from Zena. It keeps the
structure of each benchmark: the same classes, methods and loops, in the
same order. Where Zena has no equivalent of what Java does, it does what
the suite's guidelines say and uses the nearest idiomatic form:

- **A typed result.** In Java, `benchmark()` returns an `Object` that
  `verifyResult` casts. Zena has no top type that holds an `i32`, so
  `ResultBenchmark<T>` in `benchmark.zena` gives both methods the type of
  the result. A benchmark whose check also needs the problem size (CD,
  DeltaBlue, Havlak, Mandelbrot, NBody) extends `Benchmark` and overrides
  `innerBenchmarkLoop`, as it does in Java.
- **Empty slots.** Java's collections store `null` in a slot of any type.
  `som.zena` stores `WithDefault<T>`: `null` for a reference type and zero
  for a number. `RedBlackTree.put` in CD returns the same for a key that
  had no value.
- **Fields.** Java's getters and setters that only read or write a field
  are plain fields.
- **`null` for "no direction".** DeltaBlue's `Direction` is an enum, and
  `Direction.None` stands for Java's `null`, as in the C++ port.
- **Two results.** Havlak's check takes two numbers, which Java returns in
  an array. Here they are an inline tuple, `inline (i32, i32)`.
- **Strings.** A Zena `String` has no integer index, and a parser in Zena
  reads its text through a `StringReader`. So the Json parser keeps a
  reader where the Java parser keeps the text and an `int`, and its
  current character is a code point, where Java's is a string of one
  character that it compares with other strings. Its methods are the
  Java parser's, one for each rule of the grammar. Kept as strings, the
  benchmark takes five times as long on both engines: a `String` object
  for each character, and a call of `==` for each comparison.
- **Records.** A Java class with `final` fields and no methods is a record
  type: CD's `Entry`, `InsertResult`, `Collision` and `Aircraft`.
- **`Comparable`.** CD's red-black tree needs keys it can compare. The
  standard library has no such interface, so `cd.zena` declares one.

Where the Java version throws `NotImplemented`, so does this one: in the
`swap` that `Vector.sort` calls to exchange two elements, and in one path of
`JsonObject`'s lookup. No benchmark gets there.

`json-input.zena` holds the Json benchmark's input, a single line of 25,820
characters. It was copied from the JavaScript version by a command, not
typed.

## The Rust version

The suite has no version in Rust, so `rust/` holds one, ported from the
JavaScript version file by file. It is one crate with no dependencies, and
`rustc` builds it without Cargo:

```sh
rustc --edition 2021 --target wasm32-unknown-unknown --crate-type cdylib \
  -C opt-level=3 -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols \
  benchmarks/are-we-fast-yet/rust/harness.rs -o benchmarks/out/are-we-fast-yet/rust.wasm
wasmtime run benchmarks/out/are-we-fast-yet/rust.wasm Richards 3 100
```

**How it reaches the system.** Rust's standard library for
`wasm32-unknown-unknown` has no arguments, no clock and no output.
`rust/host.rs` imports the five functions of WASI preview 1 that the
harness needs (`args_sizes_get`, `args_get`, `fd_write`, `clock_time_get`
and `proc_exit`), and the module exports `_start` and `memory`, which makes
it a WASI command. It runs under `wasmtime run`, and on Node through
`compare/run-wasi-on-node.js`, which uses `node:wasi`. `zena run` cannot
run it, because `zena` gives a core module no imports. So `rust-wasmtime`
runs on the `wasmtime` command of the development shell and
`zena-wasmtime` on the Wasmtime that `zena` embeds. The repository's flake
pins both to one version; check `wasmtime --version` against the
`wasmtime` entry of `Cargo.lock` when the command comes from elsewhere.

**How it holds objects.** Rust has no garbage collector, so each kind of
object is held the way a Rust program would hold it:

- An object with one owner is owned by it. Towers' disks, Richards'
  packets and Storage's tree are in a `Box`, and Bounce's balls, NBody's
  bodies and Queens' boards are inline in an array.
- An object that several others refer to is reference-counted (`Rc`), with
  a `Cell` or `RefCell` around each field that changes: List's elements,
  DeltaBlue's variables and constraints, and Havlak's blocks, loops and
  union-find nodes.
- Reference counting never frees a cycle, so the port breaks each one.
  Havlak's graph empties its blocks' edge lists when it is dropped, and
  DeltaBlue empties its variables' constraint lists at the end of a run,
  where the suite's C++ version deletes the objects it has tracked. A
  loop's reference to its parent is a weak one.
- Richards' tasks are in the scheduler's table, and refer to each other by
  their index in it.
- CD's red-black tree holds its nodes by raw pointer, in `unsafe` code, as
  the standard library's linked list does: a node points to its parent and
  its children. Apart from that tree and the WASI calls of `host.rs`, the
  port is safe Rust.
- A small value is copied where the other versions share an object: CD's
  vectors and call signs, and DeltaBlue's strengths.
- Where the other versions have subclasses of one class, or a field of any
  type, there is an `enum`: the kinds of JSON value, and the data of a
  Richards task.

An object is freed when its owner is dropped, so an iteration's time has
the freeing of everything it allocated in it. Storage shows this most: it
allocates 5.5 million small arrays in an iteration and frees each one.

## The AssemblyScript version

`assemblyscript/` holds a version in
[AssemblyScript](https://www.assemblyscript.org), also ported from the
JavaScript version file by file. `asc` is one of the repository's npm
dependencies:

```sh
./node_modules/.bin/asc benchmarks/are-we-fast-yet/assemblyscript/harness.ts \
  -o benchmarks/out/are-we-fast-yet/assemblyscript.wasm -O3 --runtime incremental \
  --use abort=benchmarks/are-we-fast-yet/assemblyscript/harness/onAbort
wasmtime run benchmarks/out/are-we-fast-yet/assemblyscript.wasm Richards 3 100
```

- **It is a WASI command**, like the Rust version, with the same five
  imports. AssemblyScript names the module of an import after the file
  that declares the function, so the declarations are in a file called
  `wasi_snapshot_preview1.ts`.
- **Its garbage collector is its own.** AssemblyScript does not use Wasm's
  garbage-collected types. Objects are in linear memory, and the collector
  is compiled into the module: `--runtime incremental`, which is `asc`'s
  default.
- **A `throw` ends the program.** AssemblyScript has no `catch`, and
  compiles `throw` to a call of an `abort` function that it imports from
  the host. `--use abort=…` gives it `onAbort` in `harness.ts` in its place,
  which prints the error and exits with status 1.
- **It has no closures.** A function expression cannot use the variables
  around it. Each method of `som.ts` that takes a function has a second
  form, such as `forEachWith`, that also takes a context object and passes
  it to the function, and a caller puts the variables its function needs
  in the context. Richards' task functions take the scheduler as a
  parameter.
- **A typed result**, as in the Zena port: `ResultBenchmark<T>` in
  `benchmark.ts`.
- **Arrays of a fixed size are `StaticArray<T>`**, the storage of `Vector`
  and the buckets of `Dictionary` included. Index checks are on: the port
  does not use `unchecked()`.

## The Wasm text version

`wat/` holds nine of the benchmarks written by hand in WebAssembly text,
following the JavaScript version: Bounce, List, Mandelbrot, NBody, Permute,
Queens, Sieve, Storage and Towers. It uses the instructions that Zena
compiles to, so its times on an engine are times that Zena's output could
have on that engine. CD, DeltaBlue, Havlak, Json and Richards are not
written.

```sh
(cd benchmarks/are-we-fast-yet/wat && cat benchmark.wat harness.wat som.wat \
  bounce.wat list.wat mandelbrot.wat nbody.wat permute.wat queens.wat \
  sieve.wat storage.wat towers.wat) > benchmarks/out/are-we-fast-yet/wat.wat
wasm-tools parse benchmarks/out/are-we-fast-yet/wat.wat -o benchmarks/out/are-we-fast-yet/wat.wasm
wasmtime run benchmarks/out/are-we-fast-yet/wat.wasm Sieve 3 3000
```

- **Its files are joined into one module.** The text format cannot import
  another file, so no file has `(module …)` around it, and the build
  concatenates them. `benchmark.wat` is first, because a type can refer
  only to the types before it, and `harness.wat` second, because imports
  come before the other functions.
- **Objects are Wasm's garbage-collected structs and arrays**, as in Zena's
  output, and the engine collects them. The linear memory holds only what
  the harness passes to WASI: the arguments and the text it prints.
- **A method is a function**, named as in the JavaScript version
  (`$Towers.moveDisks`), and a caller calls it: nothing is inlined by
  hand. The one call through an object is the timing loop's call of
  `innerBenchmarkLoop`, through a function reference in the benchmark's
  struct. A function that the JavaScript version passes to `forEach` is
  the body of a loop.
- **Numbers have the type the values need.** A JavaScript number that is
  always an integer is an `i32`, as in the Zena and Rust versions: a ball's
  position and speed in Bounce, for one. Sieve's flags are bytes; Zena's
  `FixedArray<boolean>` has an `i32` for each element (#1952).
- **It is a WASI command**, like the Rust and AssemblyScript versions, with
  the same five imports.

The module runs with the engine's default settings, as the other
implementations do. Two things about Wasmtime's defaults decide more of
the difference between this version and Zena's than the code does:

- **Wasmtime does not inline one Wasm function into another** unless it is
  asked to (`wasmtime run -C inlining=y`, or `ZENA_CRANELIFT_INLINING=1`
  for `zena run`), so each call of a small method is a call. Zena at `-O2`
  has inlined some of those calls itself, and is faster than this version
  on Towers, Queens, Permute and Bounce. With Wasmtime's inlining on, both
  versions take about half the time on Towers and two thirds on Bounce
  (#1953).
- **Storage's time depends on the size of the heap.** Every tree that
  Storage builds is the same size, and Wasmtime's collector keeps the heap
  just above what is live, so each collection falls at the same place in
  the building of a tree, and how much it copies is decided by the heap's
  size. This module takes between 36 and 119 ms as
  `-O gc-heap-initial-size` goes from 256 KiB to 1.5 MiB. Zena's version
  takes 66 ms, and 34 ms with `ZENA_GC_RESERVE_MB=16` (#1954). A
  difference between two versions on Storage on Wasmtime is first a
  difference in where their heaps happened to start.

## Workarounds

- An arrow function in an arm of a `match` expression needs its return type
  written out when it returns a subclass of the expected type: without it
  the program traps (#1932). `getSuiteFromName` in `run.zena` writes
  `(): Benchmark => new Bounce()` for that reason.
- Zena has no exponent literals yet (#884), so NBody's constants are written
  out in full.

## Licenses

The benchmarks come from several sources and keep their licenses. Each file
starts with the notice of the version it was ported from; `LICENSE.md` and
`AUTHORS.md` are the suite's own.
