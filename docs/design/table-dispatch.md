# Table dispatch

`zena build --dispatch table` changes how a call that is resolved at run
time reaches its function: a method call on a class or through an
interface, the call that reads a field of a record whose type names only
some of its fields, and a call of a function value. The default,
`--dispatch ref`, is unchanged. This document describes both forms, why
the second one exists, how the compiler produces it, and what was
measured.

## Overview

Two kinds of struct in a compiled program hold functions: method tables
and closures.

A **method table** is an immutable struct with one field per function.
The compiler's code calls it a vtable. There are three sorts:

- A class with methods that a subclass can override has one, held in a
  global, with one field per method. Every instance has a reference to
  its class's method table in its first field.
- A class that implements an interface has a second one with the
  interface's methods. A value of the interface's type is a pair: the
  instance, and a reference to that method table.
- A record that is read through a type that names only some of its
  fields, such as `{width: i32, ...}`, is a pair of the same kind. Its
  method table has a function per field, which reads the field from the
  record.

These method tables are held in globals as well.

A function value is a **closure**: a struct with the function and the
variables it captured.

A field of one of these structs that holds a function is a **function
field** in this document. A call such as `shape.area(scale)`, where
`shape` can be an instance of several classes, reads the method table
from the instance, reads the function field from the method table, and
calls what it finds. A call through an interface and a call of a
function value do the same with their structs. The code examples below
are for a class; `$Shape_VTable` is the type of the method table of a
class `Shape`.

What a function field holds is the choice this document is about.

**By function reference** (`ref`, the default). A function field holds
a reference to the function. In a class's method table the field is a
`funcref`, and the call casts it to the method's signature. In the other
structs the field has the signature's type, `(ref $sig)`, and there is
no cast. The call is a `call_ref`:

```wat
(type $Shape_VTable (sub (struct (field funcref))))
(global $Square.vtable (ref $Square_VTable)
  (struct.new $Square_VTable (ref.func $Square.area)))

local.get $shape
struct.get $Shape 0            ;; the method table
struct.get $Shape_VTable 0     ;; funcref
ref.cast (ref $area_sig)
local.set $callee
local.get $shape
local.get $scale
local.get $callee
call_ref $area_sig
```

**By table index** (`table`). The module has one function table, and a
function field is the `i32` index of the function in it. The call reads
the index and calls with `call_indirect`, which names the signature
itself:

```wat
(type $Shape_VTable (sub (struct (field i32))))
(table 3 3 funcref)
(elem (table 0) (i32.const 0) func $Shape.area $Square.area $Strip.area)
(global $Square.vtable (ref $Square_VTable)
  (struct.new $Square_VTable (i32.const 1)))

local.get $shape
struct.get $Shape 0            ;; the method table
struct.get $Shape_VTable 0     ;; i32
local.set $index
local.get $shape
local.get $scale
local.get $index
call_indirect 0 (type $area_sig)
```

The two forms do the same thing. They differ in what an engine has to do
for them. Wasmtime compiles the read of a function reference out of a
struct to a call into its runtime, a libcall
([bytecodealliance/wasmtime#9347](https://github.com/bytecodealliance/wasmtime/issues/9347)).
It compiles the read of an `i32` field, a `call_indirect` and a
`table.get` to machine code with no libcall. V8 compiles both forms to
machine code.

Function references are the form WebAssembly GC was designed for, and
the form an engine can be expected to make fast, so they stay the
default. Table dispatch is an option for a program that runs on Wasmtime
today, and a way to measure what the function-reference form costs
there.

### A call in a loop

One kind of call keeps its `call_ref` under table dispatch. When the
receiver of a call is the same on every turn of a loop, the optimizer
moves the read of the function field to before the loop
(`ir/licm.zena`), and the loop only calls. Here `Coded` is an interface:

```zena
function codeSum(one: Coded, count: i32): i32 {
  var total = 0;
  for (let turn in 0..count) {
    total += one.code();
  }
  return total;
}
```

A `call_indirect` in that loop would read the function table and check
the signature on every turn, which the default build does not do. So
for a call that is in a loop when the read of its function field is not,
the compiler reads the function reference from the function table once,
after the read of the field, and the call stays a `call_ref`:

```wat
struct.get $Coded_VTable 0     ;; i32
table.get 0                    ;; funcref
ref.cast (ref $code_sig)
local.set $callee
loop
  ...
  local.get $instance
  local.get $callee
  call_ref $code_sig
  ...
end
```

"Alternatives considered" has the measurements of `call_indirect` used
for every call, and of `table.get` with `call_ref` used for every call.

## Detailed design

### The option

`Dispatch` (`packages/compiler/src/lib/codegen/dispatch.zena`) has two
values, `FunctionReference` and `Table`. A build gets one from:

- `zena build --dispatch <ref|table>`. `zc`, the compiler's standalone
  command (`packages/compiler/src/cli/main.zena`), has the same flag.
- `CompileFileOptions.dispatch`, for a program that calls the compiler.
- The environment variable `ZENA_DISPATCH`, when neither is given.
  `compile-file.zena` reads it. The runner of the execution tests
  (`tests/language/execution`: programs that are compiled, run, and
  checked for their result) calls the code generator directly, so that
  runner reads the variable as well.

`zena run` and `zena test` have no flag. Their compile cache has the
value of `ZENA_DISPATCH` in its key.

Table dispatch is refused together with `--custom-descriptors` or
`--js-prototypes`. Those two options
rewrite class method tables as well
(`docs/design/custom-descriptors.md`), and their rewrite has not been
made to work with this one.

### The pass

The compiler turns each function into ZIR, its intermediate
representation (`docs/design/ir.md`): a control-flow graph of basic
blocks. The code that makes ZIR from the syntax tree and every
optimizing pass know one form of a call through a function field: the
function-reference form above. Devirtualization,
type propagation, the removal of function fields that nothing reads and
the move of a read out of a loop (`ir/devirt.zena`, `ir/propagate.zena`,
`ir/deadslots.zena`, `ir/licm.zena`) all look for it. So table dispatch
is a rewrite at the end.
`lowerTableDispatch` (`packages/compiler/src/lib/codegen/ir/table-dispatch.zena`)
runs in `ModuleGenerator.compile` after those passes, and after the
compiler has removed the functions, globals and function fields that the
program cannot reach. It runs before the compiler removes the types
that nothing uses (`ir/typeprune.zena`) and gives the rest their
indices. With `--dispatch ref` it does not run, and the module is the
same bytes as before the option existed.

The pass does four things.

1. It finds the function fields: in every struct type of the module,
   each field whose type is `funcref` or a reference to a function
   signature. It changes each one's type to `i32`. No other struct of a
   compiled program has a field of those types, so the pass does not
   need a list of the method tables and closures.
2. For each global that holds a method table of any of the three sorts,
   it gives every function
   that the global's initializer names an index in the function table
   (`WasmModule.dispatchTable`, `WasmFunction.tableIndex`), and sets
   `VTableInit.storesTableIndices` on the initializer. The code that writes the module then
   writes `i32.const <index>` where it wrote `ref.func`. A function that
   several method tables name, such as a method a subclass inherits,
   gets one index.
3. In each function body, it finds each read of a function field. The
   read now gives an `i32`. A `call_ref` of the value read, or of a cast
   of it, becomes a `call_indirect` of the index. The `call_indirect`
   names the signature the cast named or, without a cast, the signature
   that was the field's type. A cast that is left without a use is
   removed. A `return_call_ref`, which is what a `tail return` statement
   compiles to, becomes a `return_call_indirect` in the same way.

   The rule for which calls change is a count. The pass counts, for
   each basic block of the function, how many loops the block is in. A
   call becomes a `call_indirect` when it is in the same block as the
   read, or in a block that is in no more loops than the read's block.
   The calls that are left are in more loops than the read, which is
   the case under "A call in a loop". (A call in a later loop than the
   read's, at the same depth, counts as in no more loops and becomes a
   `call_indirect`.) A call that is left gets a function reference in
   place of the value read: the pass puts a `table.get` after the read,
   and after that a cast to the field's old type when that type was a
   signature's. A use of the value read that is neither a call nor a
   store into a function field would get the same reference. No code
   the compiler generates today has such a use.

4. It makes each function field of a new struct get an index. A body
   makes a struct with function fields in two places. A closure is made
   with a reference to its function, `ref.func`, which becomes the
   constant index of that function; the function gets an index in the
   function table if it had none. And when a value of an interface
   `Ranked` is converted to `Coded`, an interface that `Ranked` extends,
   the code makes a new method table for `Coded`, the one method table
   that is not in a global, from fields it reads from the value's method
   table for `Ranked`. What it reads is an index after step 3, and goes
   into the new struct as it is. If a body puts anything else in a
   function field, the pass throws.

The pass adds three instructions to ZIR. `IrOp.call_indirect` and
`IrOp.ret_call_indirect` each have the operands of a `call_ref`, with
the index where `call_ref` has the function reference, and name their
signature. `IrOp.table_get` takes an index and gives a `funcref`. Only
this pass makes them. The only code that reads them is the code that
writes the module (the emitter), the code that prints ZIR, and the
removal of unused types.

The host never sees an index. A function value that a program hands to
the host is the closure struct, which the host cannot look into, and no
function reference is passed to an imported function.

### The function table

The module declares one table of `funcref` with the same minimum and
maximum size, and fills it with one active element segment at offset 0.
The pass visits the method table globals in the module's order, and each
global's functions in the order of its fields, and then the function
bodies in the module's order. A function gets the next index the first
time the pass meets it, so the same program gives the same table.

A `ref.func` needs its function to be declared in an element segment,
and the active segment counts. Before this option every function whose
reference is taken was listed in a declarative element segment; with
table dispatch that segment lists only the ones that are not in the
function table.

The module declares the function table whenever some struct has a
function field (`WasmModule.hasDispatchTable`), also when the table is
empty. For example, a program can call a method on a value of a class it
never makes an instance of. The module then has no method table global
for the class. The call is still in the module, cannot run, and names
table 0.

### The signature check

`call_ref` needs a value of the signature's type. `call_indirect` does
the check itself: it traps unless the function in the table has the
signature it names. So a `call_indirect` has no cast in front of it.
The check is a subtype check in general, and an equality comparison
here, because the compiler declares every function signature final and
without a supertype.

A function reference read with `table.get` is a `funcref`, and the
`call_ref` that uses it needs the cast. For a class's method table the
default build has that cast as well. For the other structs it is one
cast more than the default build has, once per `table.get`.

The removal of unused types keeps a signature when a function has it or
a cast names it. A `call_indirect` can name a signature that no function
in the module has, in the same kind of program as the empty table above,
so the removal also keeps the signature of each `call_indirect`.

### Types that become equal

Changing a field's type can make two struct types structurally the same
that were different before. A method table with one method becomes
`(struct (field i32))`, which another struct with one `i32` field
already is, and the closures of two function types become the same pair
of an `i32` and the captured variables. WebAssembly treats two such
types as one type, and a type test for one would then pass for the
other, unless they are declared in the same recursion group.
`WasmModule.layoutTypes` puts the types that would otherwise be equal
into one group. `ModuleGenerator.compile` runs it after the pass: at
`-O1` and `-O2` it ran at that point already, and at `-O0` it runs there
when the pass changed a field.

## Measurements

Measured on 2026-12-26 on an idle 16-core machine, with Wasmtime 52.0.1
(run by `zena-run`) and V8 in Node 26.

### Are We Fast Yet

Zena's ports of the Are We Fast Yet benchmarks
(`benchmarks/are-we-fast-yet`) are one program with all fourteen
benchmarks, the benchmark harness. It was built at `-O2` with and
without `--dispatch table`, for the default target for Wasmtime and for
V8 for `zena-js`, the target that uses Zena's JavaScript runtime. Each
of the four builds ran every benchmark for 20 iterations, three times,
one build after another. A number is the mean of all the iterations of
a build, the first ones included, in milliseconds per iteration.

| benchmark  | Wasmtime, `ref` | Wasmtime, `table` | V8, `ref` | V8, `table` |
| :--------- | --------------: | ----------------: | --------: | ----------: |
| CD         |            51.0 |              50.8 |      21.7 |        21.7 |
| DeltaBlue  |            28.7 |              19.6 |      11.2 |        11.6 |
| Havlak     |            67.7 |              58.4 |      32.9 |        32.5 |
| Json       |            28.2 |              28.0 |      19.4 |        19.4 |
| Richards   |            96.3 |              83.5 |      39.9 |        40.2 |
| Bounce     |            19.8 |              18.5 |      11.2 |        11.1 |
| List       |            18.4 |              17.7 |       9.7 |         9.6 |
| Mandelbrot |            26.8 |              26.6 |      27.1 |        27.0 |
| NBody      |            10.6 |              10.6 |       9.3 |         9.3 |
| Permute    |            27.9 |              27.9 |      18.8 |        18.8 |
| Queens     |            16.0 |              16.2 |       6.6 |         6.6 |
| Sieve      |            32.6 |              27.2 |      16.1 |        16.0 |
| Storage    |            67.1 |              67.9 |      24.8 |        24.8 |
| Towers     |            30.5 |              29.9 |      17.8 |        17.9 |

On Wasmtime, DeltaBlue is 32% faster, Havlak 14% and Richards 13%. On
V8 the largest change is DeltaBlue, 4% slower.

The structs contribute differently. The option was built in three
stages, and the run above also timed the benchmark harness as the
compiler of each stage built it. On Wasmtime, with table dispatch for
class method tables alone,
DeltaBlue took 21.2 ms, Havlak 58.3 ms and Richards 96.0 ms. Adding the
method tables of interfaces and records changed no benchmark. Adding
closures gave the rest. Richards calls the function of each task as a
function value.

Sieve also moves on Wasmtime, and that is not an effect of dispatch. The
function that does its work has no call through a function field.
Counted with `perf stat -e instructions:u,cycles:u`, Sieve executes the
same number of instructions in both builds to within 0.1%, and 18% fewer
cycles with table dispatch. So the same code runs at a different speed,
which is an effect of where the machine code and data land. Bounce is
the same case, with 6% fewer cycles.

Instructions executed on Wasmtime, counted the same way over 40
iterations of each benchmark:

| benchmark | `ref`   | `table` | change |
| :-------- | :------ | :------ | -----: |
| DeltaBlue | 30.25 G | 20.60 G |   -32% |
| Havlak    | 74.28 G | 66.70 G |   -10% |
| Richards  | 101.7 G | 67.23 G |   -34% |

Richards' time falls by less than its instructions: it takes 17% fewer
cycles. In the default build 41% of its cycles are in Wasmtime's runtime
and 59% in the compiled program. With table dispatch the runtime's share
is under 1%, and the compiled program takes more cycles than it did:
16.5 G over the 40 iterations where it took 11.8 G. Why the compiled
program takes more has not been looked into.

A profile of the Wasmtime runs (`perf record -e cycles:u`) shows which
cost went. The share of samples in the libcall that reads a function
reference from a struct (`get_interned_func_ref` and what it calls), and
in the subtype check that Wasmtime calls for some casts (`is_subtype`
and `is_subtype_cached`; "Possible extensions" says which casts):

| benchmark | dispatch | reading a function reference | subtype check |
| :-------- | :------- | ---------------------------: | ------------: |
| DeltaBlue | `ref`    |                          17% |           19% |
| DeltaBlue | `table`  |                           0% |           26% |
| Havlak    | `ref`    |                           5% |            0% |
| Havlak    | `table`  |                           0% |            0% |
| Richards  | `ref`    |                          40% |            0% |
| Richards  | `table`  |                           0% |            0% |

DeltaBlue's subtype checks take about the same time in both builds,
which is a larger share of a shorter run. Havlak's time falls by more
than the share of its libcall. The profile does not show where the rest
went. A likely part is in the functions that make the libcall: such a
function saves what it holds in registers around it, and the profile
counts that as the function's own time.

### A call in a loop

`benchmarks/workloads/poly-param` calls a method through an interface in
a loop, with the same receiver on every turn, so the read of the
function field is outside the loop. The time of one call of its `main`
function in milliseconds: on Wasmtime with `zena bench` (1,290 samples
of each build), and on V8 as the mean of 2,000 calls, built for `js`,
the target that needs no runtime. The third row is a build by the
compiler before it had the rule for loops:

| build                               | Wasmtime |   V8 |
| :---------------------------------- | -------: | ---: |
| `ref`                               |     9.76 | 2.18 |
| `table`                             |     9.69 | 2.20 |
| `table`, every call `call_indirect` |    11.42 | 2.53 |

None of the Are We Fast Yet benchmarks has such a call: all 44 calls
through a function field in the benchmark harness are `call_indirect`.

### The compiler

The compiler compiling itself at `-O2`, as a module built with and
without the option, on Wasmtime: 718.2 G instructions with table
dispatch and 726.3 G without, 1.1% fewer. The number of cycles fell by
about as much, which is less than it varies from one run to the next.
The module has 976 calls through a function field. 748 of them are
`call_indirect`, and 228 are `call_ref`s in loops, of references that
154 `table.get`s give.

Both modules compile the compiler to the same bytes.

### Size

The benchmark harness is 106,862 bytes with table dispatch and 107,278 without. The compiler's
module is 4,052 bytes smaller of 3.5 MB. What is removed is the cast in
front of each call through a class's method table.

## Testing

- `packages/compiler/src/test/table-dispatch_test.zena` compiles
  `packages/compiler/test-files/table-dispatch.zena` at `-O0`, `-O1` and
  `-O2` and checks the emitted text: the table, its element segment, the
  `i32` function fields, the `call_indirect` of each kind of call and a
  `return_call_indirect`, the `table.get` and `call_ref` of the call in
  a loop at `-O2`, and that a default build has none of it. It also
  checks that the option is refused with `--custom-descriptors`.
- `test:execution:table` in `packages/compiler/zena-package.json` runs
  all the execution tests at `-O2` with `ZENA_DISPATCH=table`, and is
  part of the compiler's `test` target. `ZENA_DISPATCH=table` with
  `test:execution` runs them at `-O1`.

Two checks were made by hand and are not part of the tests. A default
build of the benchmark harness is the same bytes as the compiler gave
before it had this option for interfaces, records and closures. And the
compiler built with `--dispatch table` compiles itself to the same bytes
as the compiler built without it.

## Alternatives considered

**`call_indirect` for every call.** Simpler: the pass would need no
count of loops and no `table.get`. It makes a call in a loop slower than
the default build on both engines, by 17% on Wasmtime and 16% on V8 in
the workload under "A call in a loop". The default build reads the
function reference once before the loop, and a `call_indirect` reads the
table and checks the signature at each call.

**`table.get` and `call_ref` for every call.** The pass would change
only where a function reference comes from, and no call. On Wasmtime the
times of DeltaBlue, Havlak and Richards are within 5% of the ones above,
and the call in a loop is as fast as in the default build. On V8 it is
slower than the default build where the read is not moved out of a loop:
DeltaBlue by 20%, Richards by 11% and Havlak by 5%.

**Typed function fields in class method tables.** A field of type
`(ref $sig)` would remove the cast and keep `call_ref`. On Wasmtime that
is slower, not faster: the libcall that reads a typed field also asks
the engine for the index of the field's type, which the read of a
`funcref` field does not. Rewriting the compiled benchmark harness so
that the typed function fields of its closures and interface tables are
`funcref`, with a cast after each read, took Richards from 96.8 ms to
91.4 ms. Whether those fields should be untyped in the default build is
a separate question, which this document does not decide.

**An index in the object.** Each instance could hold an `i32` that is
the index of its class's first method in the function table, and a call
would add the method's number to it. That removes the method table
struct and one load per call. It also changes every object's layout and
everything that reads the method table for another purpose, such as
interface type tests (`docs/design/interface-type-tests.md`), so it is a
much larger change than this one, and it would not be an option that
leaves the default build untouched.

**A `br_table` over a class number.** For a call with few possible
classes, the compiler could branch on a number in the object and call
each method directly. The optimizer already makes a call direct when
one function can be its target (`ir/devirt.zena`); doing so for a few
targets is an optimization of its own, with or without table dispatch.

**Replacing the function-reference form.** Rejected. It is the form the
type system of WebAssembly GC describes, and V8 is as fast with it.
Engine developers also optimize the code that compilers emit. If Zena
emitted the table form by default, Wasmtime would have one program
fewer that shows what reading a function reference from a struct costs.

## Possible extensions

Not built.

- **Receiver casts.** Every override of a method takes its receiver at
  the type of the class that first declared the method, and starts by
  casting it to its own class. Wasmtime compiles a cast to a comparison
  of two type indices, and calls `is_subtype` when they differ, which
  they do when the object is an instance of a subclass of the cast's
  target
  ([bytecodealliance/wasmtime#13484](https://github.com/bytecodealliance/wasmtime/issues/13484);
  `docs/design/struct-finality.md` has the mechanism). Such casts are
  among DeltaBlue's subtype checks above. A class without subclasses
  could have, in its method table, a small function for each method it
  inherits: the function casts the receiver to that class, which is the
  comparison alone, and tail-calls a version of the method without the
  cast at its start. This cost is separate from the one table dispatch
  removes, and is there with either form of dispatch.
