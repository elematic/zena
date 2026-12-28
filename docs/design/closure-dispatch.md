# Closure dispatch

At `-O2`, when the compiler knows the two to four functions that a call
of a function value can call, it compiles the call as tests of which
function the value was made with, and a direct call of each function.
Built, and on by default at `-O2`.

## Overview

The scheduler of the Richards benchmark
(`benchmarks/are-we-fast-yet/richards.zena`) keeps a function in each
task and calls it once per scheduling step:

```zena
type ProcessFunction = (work: Packet?, word: RBObject) => TaskControlBlock?;

class TaskControlBlock {
  #block: ProcessFunction;
  // ...
  runTask(): TaskControlBlock? {
    // ...
    return this.#block(message, this.#handle);
  }
}
```

The program stores four lambdas in `#block`, one per kind of task, and
nothing else.

A function value is a **closure**: a struct with two fields, the
function (`func`) and the variables it captured (`ctx`). All closures
with one signature have the same struct type, the **closure struct** of
that signature. A top-level function used as a value is a closure too,
with nothing captured. A call reads both fields and calls the function
with `call_ref`:

```wat
local.get $closure
struct.get $Closure 1     ;; ctx
;; ... the arguments ...
local.get $closure
struct.get $Closure 0     ;; func
call_ref $Function
```

Neither Wasmtime nor V8 knows, when it compiles the module, which
function a `call_ref` calls. Wasmtime does not inline through one. V8 inlines the functions it has
seen there, after the program has run for a while.

The compiler knows more. Its type propagation
(`docs/design/type-propagation.md`) follows every closure from where it
is made to where it is called, and finds that the call in `runTask`
only ever gets a closure of one of those four lambdas. With that, the
call becomes:

```wat
local.get $closure
ref.test (ref $ClosureOfLambda1)
if
  ;; ... ctx and the arguments ...
  call $lambda1
else
  local.get $closure
  ref.test (ref $ClosureOfLambda2)
  if
    call $lambda2
  else
    local.get $closure
    ref.test (ref $ClosureOfLambda3)
    if
      call $lambda3
    else
      call $lambda4
    end
  end
end
```

`$ClosureOfLambda1` is a subtype of `$Closure` that the closures of the
first lambda, and no others, are allocated as ("Closure subtypes"
below). The fourth lambda needs no test, because no other closure can
arrive. Each call is direct, so the compiler's own inliner and both
engines can inline it.

With this, Richards takes 42% less time on Wasmtime and 15% less on V8.
No other benchmark of that suite changes by more than two runs of one
build differ, and the module is 105 bytes larger. "Measurements" has
the numbers.

## Detailed design

The rewrite of a call is in
`packages/compiler/src/lib/codegen/ir/closure-dispatch.zena`. The
analysis it reads, and the function that decides which calls to
rewrite, are in `ir/propagate.zena`.

The compiler's intermediate representation, ZIR, names its instructions
after WebAssembly's, with an underscore: `struct_new`, `ref_func` and
`ref_test` below are ZIR's names for `struct.new`, `ref.func` and
`ref.test`. A function body in ZIR is a graph of basic blocks. A block
can have parameters, and each jump to the block gives a value for each
one.

### The functions a call can call

Type propagation gives every value a set of **atoms**. An atom is one
thing the value can be at run time, as far as the analysis tells values
apart: an instance of one struct type, one method table, one function.
Before this change every closure had the atom of its closure struct, so
the analysis could not tell two lambdas with one signature apart. The
read of a closure's `func` field gave every function that any closure
of that struct holds.

Now there is one atom per function `f`, "a closure of `f`". A
`struct_new` of a closure struct whose `func` operand is a `ref_func`
of `f` makes that atom. The read of `func` from a closure looks at the
atoms of the closure, and gives `f` for each atom "a closure of `f`".

Two kinds of closure still get the old answer, every function that some
closure of the struct holds:

- A closure allocated with a `func` operand that is not a `ref_func`,
  for example a parameter of the allocation's block. The analysis
  cannot name its function, so it keeps the closure struct's atom.
- A closure the analysis has marked as unknown, for example one that
  passed through an instruction it does not model.

A call that such a closure can arrive at is never rewritten.

A reference that is null has no atom. A call of a null function value
traps before it reaches the function, with or without this change.

This change alone makes more calls direct, with no test. Suppose two
lambdas have the same signature, one is only ever stored in a field
`a`, and the other in a field `b`. A call of `a`'s value used to have
both lambdas as possible functions. Now it has one, and type
propagation already makes a `call_ref` with one possible function a
direct call. In the compiler's own module, which is a Zena program, 40
more calls become direct this way: `ZENA_ZIR_STATS=1` prints the number
of calls type propagation makes direct, and it went from 3,066 to
3,106.

### The calls that are rewritten

At `-O2` the optimizer runs inlining, devirtualization and constant
propagation over the whole module in rounds, the module loop
(`docs/design/optimization-pipeline.md`). After those rounds type
propagation runs once, in `runPropagationDevirt`. It makes every
`call_ref` with one possible function a direct call. With this change
it also rewrites a `call_ref` when all of these hold:

- The function that the `call_ref` calls is the value of a read of a
  closure's `func` field, which is how a call of a function value is
  lowered.
- The analysis has not marked the closure as unknown, and every atom of
  the closure is "a closure of `f`" for some `f`.
- There are two to four such functions (`maxClosureTargets`).
- Every function has exactly the signature the `call_ref` names. For
  closures that always holds today. A direct call is only valid with
  it, so `runPropagationDevirt` checks it before it makes any call
  direct, and leaves alone a call that fails it.

Each function a call is tested for costs a test at run time and a copy
of the call in the module. Four is the number of lambdas in Richards. A
higher limit was not measured.

### The rewrite

`dispatchByClosure` ends the call's block before the call. For each
function but the last it adds a `ref_test` of the closure and a branch:
to a block that calls the function directly, or on to the next test.
The last function is called without a test. The functions are tested in
the order in which the analysis first met their closures, which is the
same in every compile of a program. The compiler does not know which
function is called most often, so the order does not follow that.

Every block with a direct call jumps to one new block, the join. The
join takes the call's results as its parameters and holds the
instructions that followed the call. A value in ZIR is the number of
the instruction that makes it. The call's instruction is turned into
the join's parameter and keeps its number, so no use of the result has
to change. A call with two or more results is followed by one
instruction per result that picks the result out (`mv_get`). Each
direct call gets new ones, and the original ones are turned into the
join's parameters.

The read of `func` is now unused. Dead code elimination does not remove
a read from a reference that can be null, because the read traps on
null. So `dropFunctionLoad` makes the read a `ref_as_non_null` of the
closure, which traps the same way and reads nothing. It does not look
for another instruction that would trap first, as the read of `ctx`
often does. The read of `ctx` stays as it was: the captured variables
are the first argument of every direct call.

Two more rounds of the module loop then run, as they already did when
type propagation made a call direct. They inline the functions that are
small enough into the blocks that call them.

### Closure subtypes

A test needs something that says which function a closure was made
with. WebAssembly cannot compare two function references, so the test
cannot read `func` and compare it. The closure's type says it instead.

For each function that some call tests for,
`WasmModule.closureSubtype` declares a struct type with the same two
fields as the function's closure struct and that struct as its
supertype. The closures of that function are allocated as the subtype,
and the test is a `ref.test` against it. Nothing else changes for such
a closure: it is still a value of the closure struct, and every read
and call of it works as before. A function that is the last one at
every call that can call it is never tested for, and has no subtype.

The subtypes of one closure struct have the same fields and the same
supertype. WebAssembly treats two such declarations as one type, unless
they are declared together in one recursion group, where each type is
told apart by its position. `WasmModule.layoutTypes` puts identical
declarations in one group for that reason, as it did before this
change for other types that happen to be identical.

Each subtype is `final`, since no type extends it. Wasmtime compiles a
`ref.test` against a final type to a comparison of two type indices
(`docs/design/struct-finality.md`).

A closure struct that has subtypes is no longer final. A cast or a type
test to that closure struct, of a closure that was allocated as one of
its subtypes, is then a call into Wasmtime's runtime (the same
document). Such a cast is there when a function value is held as a
wider type, for example in a union with a class. It was not measured:
neither the benchmark program of "Measurements" nor the compiler's own
module has a cast to a closure struct that has subtypes.

### Allocations

Every closure of a function with a subtype has to be allocated as the
subtype. A closure of the first lambda above, allocated as the plain
closure struct, would fail every test and arrive at the direct call of
the fourth lambda.

`retypeClosureAllocations` goes over every function body and makes each
`struct_new` of a closure struct, whose `func` operand is a `ref_func`
of a function with a subtype, a `struct_new` of the subtype. It runs
once, after the last round of the module loop. The rounds between the
rewrite and that point then see every closure allocation as they did
before this change, and an allocation that one of them copies or makes
is changed with the others.

This relies on one property of the passes that run in between. An
allocation whose `func` operand was a `ref_func` of `f` when the
analysis ran must still have a `ref_func` of `f` there at the end. No
pass replaces that operand with a value chosen at run time, which a
pass would do if it merged two allocations that differ only in the
function. Nothing asserts the property. With a pass that broke it, a
program would call the wrong function. The tests below would catch that
only in a program of theirs that the pass changed this way.

With `--dispatch table` (`docs/design/table-dispatch.md`) the `func`
field holds an index into a function table. The pass that changes the
field runs after `retypeClosureAllocations`. A subtype's fields are the
same field objects in the compiler as its closure struct's, so the pass
changes both at once.

### The option

`ModuleGenerator.closureDispatch` is on by default and has an effect
only at `-O2`, where type propagation runs. `ZENA_CLOSURE_DISPATCH=0`
turns it off, in `zena build` and in the execution test runner, to
measure it. There is no command-line flag.

With it off, calls are not rewritten and no subtype is declared. The
analysis still tells the closures of different functions apart, so the
direct calls described under "The functions a call can call" are still
made.

`ZENA_ZIR_STATS=1` prints, beside its other counts, how many calls were
rewritten, how many allocations were changed and how many subtypes were
declared.

## Measurements

Measured on 2026-12-28 on an idle 16-core machine, with Wasmtime 52.0.1
(run by `zena-run`) and V8 in Node 26.

### Are We Fast Yet

Zena's ports of the Are We Fast Yet benchmarks
(`benchmarks/are-we-fast-yet`) are one program with all fourteen
benchmarks, the benchmark harness. It was built at `-O2` with the
option on and off, for Wasmtime and for V8. The four builds ran one
after another, each running every benchmark for 10 iterations, and
then all four ran again. A number is the mean of the 20 iterations of a
build, the first ones included, in milliseconds per iteration.

| benchmark  | Wasmtime, off | Wasmtime, on | V8, off | V8, on |
| :--------- | ------------: | -----------: | ------: | -----: |
| CD         |          50.2 |         49.8 |    23.5 |   23.3 |
| DeltaBlue  |          29.4 |         29.2 |    11.2 |   11.0 |
| Havlak     |          68.7 |         67.8 |    33.6 |   33.0 |
| Json       |          28.5 |         28.3 |    20.4 |   20.9 |
| Richards   |          96.2 |         55.7 |    40.0 |   34.0 |
| Bounce     |          18.7 |         18.6 |    11.3 |   11.3 |
| List       |          17.6 |         18.0 |     9.9 |    9.9 |
| Mandelbrot |          26.6 |         26.7 |    27.6 |   27.6 |
| NBody      |          10.7 |         10.7 |     9.4 |    9.3 |
| Permute    |          28.0 |         28.3 |    19.4 |   19.1 |
| Queens     |          16.1 |         16.0 |     6.7 |    6.6 |
| Sieve      |          36.0 |         36.4 |    17.7 |   17.9 |
| Storage    |          67.0 |         67.3 |    25.8 |   25.8 |
| Towers     |          30.6 |         30.6 |    15.0 |   15.1 |

The call in `runTask` is the only call in the harness that is
rewritten, so Richards is the only benchmark whose functions change.
The differences in the other rows are what two runs of one build give:
the two builds with the option on, run again the same way later that
day, were within 4% of their first runs on every other benchmark on
Wasmtime and within 7% on V8, and Richards took 58.5 ms on Wasmtime.

How much of Richards's gain is the direct call and how much is what the
inliner then does with it was not measured separately.

The JavaScript version of Richards
(`benchmarks/are-we-fast-yet/compare`) runs in 54.0 ms on V8, measured
the same way. Zena on V8 was already faster than that. Zena on Wasmtime
was 78% slower and is now 3% to 8% slower.

On Wasmtime, `perf stat` counts 32.4 billion CPU instructions for
Richards with the option on and 50.9 billion with it off, for the same
number of iterations.

The harness built for Wasmtime is 107,074 bytes with the option on and
106,969 with it off. With the option off, both builds are the same
bytes as the compiler emitted before this change: the harness has no
call that the per-function atoms alone make direct.

### Blocks that throw, in the inliner's size limit

The inliner compares the number of instructions in a function with a
limit (`inlinableSize` in `ir/inline.zena`). Richards's `findTask`
looks a task up in an array and throws when there is none:

```zena
findTask(identity: i32): TaskControlBlock {
  let t = this.#taskTable[identity];
  if (t == null) {
    throw new Error('findTask failed');
  }
  return t;
}
```

`queuePacket` calls it on most scheduling steps, and the block that
makes the error put it over the limit. The inliner now leaves out of
the count a block that ends in `throw`, which runs at most once per
call that fails. A function that always throws is still counted in
full.

Without closure dispatch this rule made Richards 2% faster on Wasmtime.
With closure dispatch it gains more. Why was not looked into. The
harness was built with closure dispatch, with and without the rule, and
the builds ran as above:

| benchmark | Wasmtime, all blocks counted | Wasmtime, without blocks that throw | V8, all | V8, without |
| :-------- | ---------------------------: | ----------------------------------: | ------: | ----------: |
| Richards  |                         58.5 |                                51.2 |    33.9 |        33.5 |

Three more runs of 20 iterations each on Wasmtime gave 54.7 to 57.2 ms
with all blocks counted and 51.4 to 51.6 ms without the blocks that
throw. That is less than the 54.0 ms of the JavaScript version on V8.
The other thirteen benchmarks did not change by more than two runs of
one build differ.

The copies cost bytes. The harness is 107,983 bytes with the rule and
107,074 without, 0.85% more. The compiler's module is 1.17% larger, and
compiles itself in the same time.

### The compiler

Built at `-O2`, the compiler's module has 178 rewritten calls, 16
closure subtypes and 43 allocations of them. It is 3,282,426 bytes with
the option on and 3,277,788 with it off, 0.14% more.

The rewritten calls do not make the compiler faster. Built with the
option on, it compiles itself on Wasmtime with 335.8 billion CPU
instructions, against 336.0 billion built with the option off, and the
wall-clock times differ by less than their spread over four runs.

## Testing

- `packages/compiler/src/test/closure-dispatch_test.zena` compiles
  small programs at `-O2` and checks the emitted text: a call that gets
  one of three lambdas has two `ref.test`s and no `call_ref`, a call
  that gets one of five keeps its `call_ref`, a call with two results
  is rewritten, and with the option off the first program keeps its
  `call_ref`.
- `tests/language/execution/closures/dispatch_*.zena` are programs
  whose result is wrong if a call runs the wrong lambda: three lambdas
  at one call; lambdas with two results and with none; one lambda that
  two calls can get, one of them with five possible functions; and a
  field that holds null, then a top-level function, then a lambda. The
  execution suite runs them at `-O1`, at `-O2` and at `-O2` with table
  dispatch.
- The fixpoint test (`test:fixpoint`) has the compiler compile itself,
  then has the result compile itself again, and requires the same bytes
  both times. Both are built with the option on.

## Alternatives considered

**A number in the closure, and a `br_table`.** Each closure would hold
an `i32` that says which function it was made with, and a call would
branch on it. That is one branch for any number of functions, where the
chain of tests is up to three. It adds a field to every closure of the
struct, which each allocation has to fill, and the compiler would have
to number the functions of each closure struct. The type test reads the
type index that every object already has, and changes no closure's
fields. Worth building if calls with more than four functions turn out
to matter.

**A test for every function, and `call_ref` when all fail.** This
would guard against an analysis that misses a function. A call is
rewritten only when the analysis knows the function of every closure
that can arrive, so the fourth test and the `call_ref` would be code
that never runs. The direct calls that type propagation already makes
rest on the same analysis with no guard.

**The set of functions per closure struct.** Without the per-function
atoms, the analysis gives every call of a closure struct the same set:
all functions with that signature that are ever made into closures. A
common signature such as `(i32) => i32` then has many functions at
every call, and few calls would be under the limit.

**Leaving it to the engine.** V8 already inlines the functions it sees
at a `call_ref`, and Wasmtime may do so one day. With the rewrite V8
still takes 15% less time on Richards. The rewrite is not shaped for
one engine: it replaces an indirect call with a type test and direct
calls, and both engines measured here run that faster.

**A copy of the function that makes the call, per closure.** Suppose
`each(items, action)` calls `action` in a loop. A copy of `each` for
one lambda has a direct call of that lambda in the loop, with no test.
The inliner already does this for small functions. It does not help
Richards, where the closure is read from a field of the task being
run.

## Possible extensions

Not built.

- **Method calls with few possible methods.** A call through a class's
  method table or through an interface could be rewritten the same way.
  A method table is a global, and two references to structs can be
  compared with `ref.eq`, so the test would compare the object's method
  table with each class's global and need no new type.
  `docs/design/type-propagation.md`, "The sites with several targets",
  counts those calls in the compiler.
- **Removing the `func` field.** When every call of a closure struct is
  direct or rewritten, nothing reads `func`, and the field and the
  `ref_func` at each allocation could go.
