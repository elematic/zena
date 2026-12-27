# Receiver thunks

A method that overrides another starts by casting its receiver to its
own class. Wasmtime runs that cast slowly when the object is an instance
of a subclass that inherits the method. `zena build --receiver-thunks`
puts a cast that Wasmtime runs fast in its place, at the cost of one
more jump on such a call. The option is off by default. This document
describes the cast, what the option puts in its place, how the compiler
does it, and what was measured.

## Overview

### The cast

```zena
class Shape {
  side: i32;
  new(this.side);

  area(scale: i32): i32 {
    return this.side * scale;
  }
}

class Square extends Shape {
  new(side: i32) : super(side);

  area(scale: i32): i32 {
    return this.side * this.side * scale;
  }
}

class Tile extends Square {
  glaze: i32;
  new(side: i32, this.glaze) : super(side);
}
```

Each class has a method table: an immutable struct, held in a global,
with one field per method that a subclass can override. Every instance
has a reference to its class's method table. A call `shape.area(2)`,
where `shape` can be an instance of any of the three classes, reads the
method table from the instance, reads the function in the field for
`area`, and calls it.

The field for `area` has one function type in all three method tables.
A subclass's method table has to be a subtype of its superclass's, so
that the call above can read the field without knowing the class. A
function that takes only a `Square` is not a subtype of a function that
takes any `Shape`, so the field cannot have a narrower type in
`Square`'s table. The type is the one `Shape.area` has, and its first
parameter, the receiver, is a reference to a `Shape`. `Square.area`
therefore takes a `Shape` too, and starts by casting it to a `Square`,
which is what `this` is in the rest of the method:

```wat
(func $Square.area (param (ref $Shape)) (param i32) (result i32)
  local.get 0
  ref.cast (ref $Square)
  ;; ... the method, with the receiver as a Square
)
```

A method casts its receiver whenever it overrides a method of a
superclass. `Shape.area` casts nothing: its receiver already has the
type it needs.

`Tile` declares no `area`, so its method table holds `Square.area`.
When `shape` is a `Tile`, `Square.area` casts a `Tile` to a `Square`.

### What the cast costs

The cast cannot fail: only the method tables of `Square` and of its
subclasses hold `Square.area`. The engine still has to check it.

Wasmtime checks a cast to a struct type by comparing the type index in
the object's header with the index of the cast's type. For a `Square`
object in `Square.area` the two are equal, and that comparison is the
whole check. For a `Tile` they differ, and the compiled code then calls
a function of Wasmtime's runtime, `is_subtype`, to learn whether the
object's type is a subtype of `Square`
([bytecodealliance/wasmtime#13484](https://github.com/bytecodealliance/wasmtime/issues/13484);
`docs/design/struct-finality.md` describes the mechanism). The call
leaves the compiled code and costs many times what the comparison does.

So a call of `area` on a `Tile` pays for a call into the runtime, and a
call of `area` on a `Square` does not. DeltaBlue, one of the Are We
Fast Yet benchmarks that Zena has ports of, shows the cost. Its four
constraint classes that are instantiated inherit most of their methods
from two abstract classes, which override the methods of a class above
them. A build without the option spends 19% of DeltaBlue's run in
Wasmtime's subtype check ("Measurements").

V8 does not show this cost: DeltaBlue takes 9.6 ms there with the cast
in place and 9.3 ms with the option.

### What the option does

With `--receiver-thunks` the compiler adds two kinds of function.

The **body** of a method that casts its receiver is a copy of the
method that takes the receiver at the type the method casts to, and has
no cast:

```wat
(func $Square.area$body (param (ref $Square)) (param i32) (result i32)
  ;; ... the method, with the receiver as a Square
)
```

A **receiver thunk** is a function for one method in one class's method
table. It has the method's function type, casts the receiver to that
class, and jumps to the method's body with a tail call:

```wat
(func $Square.area$as$Tile (param (ref $Shape)) (param i32) (result i32)
  local.get 0
  ref.cast (ref $Tile)
  local.get 1
  return_call $Square.area$body
)
```

`Tile`'s method table holds this thunk where it held `Square.area`.
Only `Tile` objects have a reference to `Tile`'s method table, so the
receiver of the thunk is exactly a `Tile`, and its cast is the
comparison alone. Passing the `Tile` on to a function that takes a
`Square` needs no check.

A class gets a thunk for every method it inherits that casts its
receiver. `Square`'s own method table keeps `Square.area`, whose cast
is already the comparison for a `Square` object. A subclass of `Tile`
would get a thunk of its own, with a cast to that subclass.

Direct calls gain too. A direct call is one the compiler resolved to a
single function, so that it does not go through a method table. When
the function is `Square.area` and the compiler knows the receiver to be
a `Square`, as in `super.area(scale)` in a subclass of `Square`, the
call goes to the body, and no cast runs at all.

### What it costs

A call through a method table that reaches a thunk makes one more jump
than before: to the thunk, and from there to the body.

A method is in the module twice when both it and its body are used. The
compiler removes a method that nothing refers to once the thunks are in
place. That is the case for a method of an abstract class: only the
method tables of its subclasses referred to it, and they now hold
thunks. The program of the Are We Fast Yet benchmarks is 0.8% larger
with the option ("Measurements").

## Detailed design

### The option

`CompileFileOptions.receiverThunks`
(`packages/compiler/src/lib/compile-file.zena`) is a boolean, false by
default. `zena build --receiver-thunks` sets it. So does
`ZENA_RECEIVER_THUNKS=1` in the environment, for a compile that no
command line starts, such as the ones a test runner makes.
`ModuleGenerator.receiverThunks` is the field the code generator reads.

The option is separate from `--dispatch table`
(`docs/design/table-dispatch.md`), with which a method table holds
indices into one function table in place of function references. It
works with and without that option: with it, a thunk is in the function
table, as any function of a method table is. It also works with
`--custom-descriptors`, the experimental option that makes a class's
method table the descriptor of the class's struct type.

### The pass

`addReceiverThunks`
(`packages/compiler/src/lib/codegen/ir/receiver-thunks.zena`) runs in
`ModuleGenerator.compile` on the compiler's intermediate representation
of every function. It runs after the optimizer, which makes calls
direct, and after the passes that remove the method-table fields that
no call reads and the functions that nothing refers to, so that no
thunk is made for a field that is gone. It runs before table dispatch, which gives every function
in a method table its index in the function table.

The pass does not ask which functions are methods. It looks at the
code: a function casts its receiver when its first parameter has
exactly one use, and that use is a cast to a struct type that is a
subtype of the parameter's own. This is what the compiler generates at
the start of a method that overrides another. The body is then simple
to make: the parameter gets the cast's type, every use of the cast's
result uses the parameter, and the cast is deleted.

The pass has two steps.

1. For each class that has a method table, and each function in the
   table that casts its receiver: when the class is a proper subclass
   of the class the function casts to, the pass makes a thunk and puts
   it in the table in the function's place.
2. For each direct call in the program whose callee casts its receiver:
   when the type of the first argument is the type the callee casts to,
   or a subtype of it, the call is changed to call the body. The bodies
   the pass has made are looked at as well, so a method that calls
   itself on `this` calls its body from its body.

Step 2 also applies to a function that is not a method, when it has the
same form:

```zena
function describe(shape: Shape): i32 {
  let square = shape as Square;
  // ... uses `square`, and `shape` no more
}
```

A call `describe(tile)`, where `tile` is a `Tile`, calls a body of
`describe` without the cast. The program cannot tell: a cast of a
`Tile` to a `Square` always succeeds.

A body is made the first time a thunk or a call needs it, so a method
that no class inherits and no such call reaches is not copied. The
method itself is never changed. After the pass, the compiler removes
the functions that nothing refers to any more, as it does after other
passes (`pruneUnreached`). At `-O0` that step does not run, and a
method that nothing refers to stays in the module.

The function type of a body differs from the method's in its first
parameter. The module's types already have their indices when the pass
runs, so when the module has no such type, `WasmModule.getSignatureLate`
adds it after the others.

In a build with names (`-g`, or text output), a body is named after its
method with `$body` appended, and a thunk with `$as$` and the class it
belongs to, as in the examples above.

### What the option does not change

- **The cast in the adapter of an interface call.** A value of an
  interface type is a pair of the object and a method table for the
  interface, whose functions are adapters. An adapter is made for a
  class that implements the interface, and serves that class and its
  subclasses. It takes the object as a reference to any object, casts
  it, and calls the class's method. The adapter's cast is slow in
  Wasmtime whenever the object's class is not the one the adapter
  casts to, and the option leaves it as it is. What follows the cast
  depends on the adapter. When some subclass has its own version of
  the method, the adapter casts the object to its class and calls
  through the object's method table, where the option has put a thunk
  if the object's class inherits the method. When no subclass has, the
  adapter casts the object to the type of the method's first parameter
  and calls the method directly, and the method's own cast runs after
  the adapter's, slowly for an object of a subclass.
- **Direct calls with a receiver of the type of the method's
  parameter.** When `shape` is a `Shape` and the optimizer finds that
  `shape.area(2)` can only reach `Square.area`, the call is direct, the
  argument is still a `Shape`, and `Square.area`'s own cast runs.
- **Other casts and type tests the program writes**, such as
  `shape is Square`, and `shape as Square` anywhere but in the form
  described under "The pass".

## Measurements

Measured on 2026-12-27 on an idle 16-core machine, with Wasmtime 52.0.1
(run by `zena-run`) and V8 in Node 26.

### Are We Fast Yet

Zena's ports of the Are We Fast Yet benchmarks
(`benchmarks/are-we-fast-yet`) are one program with all fourteen
benchmarks. It was built at `-O2` in eight ways: for Wasmtime (the
default target) and for V8 (`zena-js`, the target that uses Zena's
JavaScript runtime), with and without `--receiver-thunks`, and with and
without `--dispatch table`. The builds ran in three rounds. In a round,
each build in turn ran every benchmark for 20 iterations. A number is
the mean of a build's 60 iterations of a benchmark, the first ones
included, in milliseconds per iteration. This table has the four builds
without table dispatch:

| benchmark  | Wasmtime | Wasmtime, thunks |   V8 | V8, thunks |
| :--------- | -------: | ---------------: | ---: | ---------: |
| CD         |     50.3 |             48.8 | 22.0 |       22.0 |
| DeltaBlue  |     29.0 |             26.9 |  9.6 |        9.3 |
| Havlak     |     69.0 |             68.5 | 33.0 |       31.1 |
| Json       |     28.5 |             28.2 | 19.4 |       19.4 |
| Richards   |     97.6 |             96.7 | 39.9 |       36.9 |
| Bounce     |     18.5 |             19.6 | 11.2 |       11.0 |
| List       |     17.8 |             17.6 |  9.7 |        8.8 |
| Mandelbrot |     26.5 |             26.7 | 27.0 |       27.0 |
| NBody      |     10.7 |             10.6 |  9.3 |        9.3 |
| Permute    |     27.9 |             27.9 | 18.9 |       16.0 |
| Queens     |     15.9 |             16.0 |  6.7 |        6.6 |
| Sieve      |     36.0 |             26.3 | 16.6 |       16.7 |
| Storage    |     66.8 |             67.9 | 25.9 |       26.5 |
| Towers     |     31.4 |             29.9 | 14.5 |       15.0 |

The program has 41 thunks. 32 are in DeltaBlue: its four constraint
classes inherit most of their methods from two abstract classes, which
override the methods of the class all constraints extend. The other
nine are for one method, the loop that runs a benchmark's work a number
of times. An abstract class declares the loop, a second abstract class
overrides it, and nine of the fourteen benchmark classes inherit it
from the second.

On Wasmtime, DeltaBlue is the benchmark the option changes. One of its
three rounds with thunks took 30.3 ms where the other two took 24.9 and
25.4 ms, so 26.9 is too high. Five more runs of the two builds on
DeltaBlue alone gave 29.1 ms without thunks and 25.1 ms with them, 14%
less. Counted with `perf stat -e instructions:u` in a separate run of
40 iterations, DeltaBlue executes 30.33 G instructions without thunks and 26.57 G with
them, 12% fewer.

The other differences of more than 2% on Wasmtime, in CD, Bounce,
Towers and Sieve, are not effects of the option. Each of the four
executes the same number of instructions in both builds, to four
digits, and so do Havlak, Json and Richards. The other six were not
counted. Sieve is the largest case: 40.81 G instructions over 40
iterations in both builds, in 7.2 G cycles without thunks and 5.2 G
with them. The same code runs at one of two speeds, depending on where
in memory a build's machine code is placed. The two builds with table
dispatch have Sieve and Bounce the other way round: Sieve takes 26.6 ms
without thunks and 36.3 ms with them, and Bounce 19.7 ms and 18.5 ms.

On V8, three benchmarks are faster with thunks: Permute by 15%, List by
9% and Richards by 8%. Each round shows it, and so do the two V8 builds
with table dispatch (Permute takes 19.1 ms there without thunks and
15.9 ms with). The three are among the nine benchmarks whose class
inherits the loop, and the loop's thunk is the only thunk they run. The
other six of the nine do not change. The thunk is not why the three are
faster ("Why V8 is faster", below). Havlak differs between rounds of
one build by
more than its two builds differ. No other benchmark differs by more
than 4% on V8, in either direction. Towers, for one, takes 14.5 ms
without thunks and 15.0 ms with them above, and 14.9 ms and 14.7 ms in
the builds with table dispatch.

### Why V8 is faster

V8 is faster because the module has more small functions, and not
because of what a thunk does when it is called.

V8 inlines WebAssembly functions into their callers up to a budget, and
it sets the budget for a whole module from the share of the module's
functions whose code is under 50 bytes (`BudgetScaleFactor` in V8's
`src/wasm/inlining-tree.h`). Its reasoning is that a module with few
small functions was already inlined by the compiler that made it. At a
share of 25% or less the budget is at its lowest, at 50% or more it is
at its highest, and between the two it rises in a straight line.

The benchmark program is between the two. Without the option, 159 of
its 410 functions are under 50 bytes, 38.8%. The thunks are a few bytes
each, and with them 202 of 453 functions are, 44.6%. V8's limit on how
large a function may grow by inlining, which `--trace-wasm-inlining`
prints, goes from 3,576 bytes to 4,831, and the factor by which a
function may grow goes from 3.7 to 4.4. In Permute, V8 then inlines the
recursive function that does the work one level deeper into itself,
and also inlines it into the loop that runs the benchmark, which it
did not before.

Three checks show that this is the whole effect:

- With `--no-wasm-inlining`, the two builds execute the same number of
  instructions in Permute, to three digits.
- So do they with `--no-liftoff`, where V8 compiles without the call
  counts that its inlining of calls through function references needs.
- A copy of the build without thunks, with 41 functions of a few bytes
  added that nothing calls, runs like the build with thunks. Counted
  with `perf stat -e instructions:u` over 40 iterations on Node:

  | benchmark | without thunks | 41 unused functions added |  thunks |
  | :-------- | -------------: | ------------------------: | ------: |
  | Permute   |        15.64 G |                   14.25 G | 14.25 G |
  | List      |        11.75 G |                   11.20 G | 11.19 G |
  | Richards  |        31.04 G |                   31.77 G | 31.77 G |

  Richards executes more instructions and takes fewer cycles, 7.4 G
  where the build without thunks takes 8.0 G.

So the V8 numbers say nothing for or against receiver thunks. They say
that V8 runs these three benchmarks 8% to 15% faster with a larger
inlining budget, and that a program compiled by Zena at `-O2`, whose
own inliner has removed small functions, can get a reduced one. Any
change to the compiler that adds or removes small functions moves V8's
times for the whole module in the same way.

### With table dispatch

The two options add up. In the builds with `--dispatch table` on
Wasmtime, DeltaBlue took 19.4 ms without thunks and 15.4 ms with them,
21% less. From the default build to both options, DeltaBlue goes from
29.0 ms to 15.4 ms.

### Where the time went

A profile of DeltaBlue on Wasmtime (`perf record -e cycles:u`) gives
the share of samples in the three functions of Wasmtime's runtime that
make up the subtype check (`is_subtype`, `is_subtype_cached` and the
entry point that compiled code calls):

| build                     | subtype check |
| :------------------------ | ------------: |
| default                   |         18.8% |
| thunks                    |          1.3% |
| table dispatch            |         25.8% |
| table dispatch and thunks |          2.5% |

What is left comes from casts the option does not change.

### The compiler

The compiler, built with the option, has no thunk: none of its classes
inherits a method that overrides another. One method has a body, which
four direct calls reach, and the module is 6 bytes larger, of 3.3 MB.

### Size

The benchmark program for Wasmtime is 106,881 bytes without the option
and 107,699 with it, 0.8% more. It has 41 thunks and 23 bodies, and the
methods of the abstract classes that have a body were removed. The
program for V8 grows by the same share.

## Testing

- `packages/compiler/src/test/receiver-thunks_test.zena` compiles
  `packages/compiler/test-files/receiver-thunks.zena` at `-O0`, `-O1`
  and `-O2` and checks the emitted text: the body without a cast, the
  thunk of each class that inherits a method, with its cast and its
  tail call, that the method tables refer to the thunks, the direct
  call of a body from a method and from a function that is not one,
  the same with table dispatch, and that a default build has none of
  it.
- `tests/language/execution/classes/inherited-override-receiver.zena`
  runs methods that read and write the object's fields on objects of
  classes that inherit them, a `super` call, a call through an
  interface, and a method that calls itself in tail position a hundred
  thousand times.
- `test:execution:table` in `packages/compiler/zena-package.json` runs
  all the execution tests at `-O2` with `ZENA_RECEIVER_THUNKS=1` and
  `ZENA_DISPATCH=table`, and is part of the compiler's `test` target.
  The two options share that run, so that the suite runs three times
  (at `-O1`, at `-O2`, and at `-O2` with both options) and not four. No
  test target runs the suite with this option alone. To do that by
  hand, set `ZENA_RECEIVER_THUNKS=1` and run `test:execution`, which
  compiles at `-O1`.

Two checks were made by hand and are not part of the tests. A build of
the benchmark program without the option, at `-O1` and at `-O2`, for
Wasmtime and for V8, is the same bytes as the compiler gave before it
had the option. And two compilers, one built with `--receiver-thunks`
and one without, give the same bytes when each compiles the compiler's
source.

## Alternatives considered

- **Make it the default.** The default code is the plain WebAssembly GC
  form of a method: one function, which casts its receiver. The cost
  this option removes is a property of one engine, and Wasmtime has an
  issue open for it. So the option is off unless asked for, like
  `--dispatch table`. On V8 no benchmark was more than 4% slower with
  it, and the three that were faster were faster for a reason that has
  nothing to do with the receiver's cast ("Why V8 is faster"), so V8
  gives no reason to turn it on.
- **Part of `--dispatch table`.** Both options exist for Wasmtime, but
  they remove different costs, and each works without the other. With
  one option for each, the effect of each on an engine can be measured
  alone, which is what someone working on Wasmtime's casts or on its
  calls through function references needs.
- **Turn the method into a thunk.** The method could keep its name and
  type and become a cast followed by a tail call of its body, with the
  thunks of the subclasses as they are now. Then no method is in the
  module twice. Objects of the method's own class, whose cast is
  already the comparison, would make one more jump on every call, to
  save bytes. The chosen design leaves those calls as they are.
- **A copy of the method for each class that inherits it.** Each copy
  would cast the receiver to its own class at the start, and there
  would be no jump. The module would grow by a whole method for each
  class and inherited method, where a thunk is a few bytes.
- **Thunks only for classes without subclasses.** A cast to a class
  without subclasses is always the comparison, because the compiler
  declares such a struct type final, so a thunk for such a class is
  certain to be fast. With that limit, an object of a class that
  inherits a method and has subclasses would keep the slow cast. The
  limit is not needed: the receiver of a thunk is exactly of the
  thunk's class, so the comparison succeeds, and Wasmtime calls the
  runtime only when it does not.
- **No cast at all.** The method tables guarantee the receiver's type,
  but WebAssembly's type system cannot express that guarantee: the
  field of a method table has one function type for a class and its
  subclasses. Some check has to stay, and the cheapest one is the
  comparison in the thunk.

## Status

Built, and off by default. The option changes class method tables and
direct calls. The casts in the adapters of interface calls are not
changed, and neither are casts the program writes.
