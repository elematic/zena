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
- `test/` runs every benchmark once and tests `som.zena`:
  `./target/release/zena test benchmarks/are-we-fast-yet/test` from the
  repository's root.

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
- **Strings.** A Zena `String` has no integer index. The Json parser keeps
  a `StringIndex` where the Java parser keeps an `int`, and reads the text
  one grapheme at a time. All of the input is ASCII, so it reads the same
  characters.
- **`Comparable`.** CD's red-black tree needs keys it can compare. The
  standard library has no such interface, so `cd.zena` declares one.

Where the Java version throws `NotImplemented`, so does this one: in the
`swap` that `Vector.sort` calls to exchange two elements, and in one path of
`JsonObject`'s lookup. No benchmark gets there.

`json-input.zena` holds the Json benchmark's input, a single line of 25,820
characters. It was copied from the JavaScript version by a command, not
typed.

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
