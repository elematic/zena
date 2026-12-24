# Table dispatch

`zena build --dispatch table` changes how a method call that is resolved
at run time reaches its function. The default, `--dispatch ref`, is
unchanged. This document describes both forms, why the second one
exists, how the compiler produces it, and what was measured.

## Overview

A class with methods that a subclass can override has a **method table**:
one immutable struct per class, held in a global, with one field per
method (a **method field**). Every instance has a reference to its
class's method table in its first field. A call such as
`shape.area(scale)`, where `shape` can be an instance of several
classes, reads the method table from the instance, reads the method
field from the method table, and calls what it finds.

What a method field holds is the choice this document is about.

**By function reference** (`ref`, the default). A method field is a
`funcref`. The call reads it, casts it to the method's signature, and
calls it with `call_ref`:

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
method field is the `i32` index of the function in it. The call reads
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
for them. Wasmtime compiles the read of a `funcref` out of a struct to a
call into its runtime, a libcall
([bytecodealliance/wasmtime#9347](https://github.com/bytecodealliance/wasmtime/issues/9347)).
It compiles the read of an `i32` field and a `call_indirect` to machine
code with no libcall. V8 compiles both forms to machine code.

Function references are the form WebAssembly GC was designed for, and
the form an engine can be expected to make fast, so they stay the
default. Table dispatch is an option for a program that runs on Wasmtime
today, and a way to measure what the function-reference form costs
there.

## Scope

Table dispatch changes calls through **class method tables** only. Two
other kinds of call also read a function reference from a struct, and
they are unchanged:

- A call through an interface reads the function from a struct that
  holds the class's implementation of the interface's methods. Its
  fields are typed function references, `(ref $sig)`.
- A call of a function value reads the function from the closure.

"Possible extensions" below says what each would take.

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
`--js-prototypes`, however each was asked for. Those two options
rewrite class method tables as well
(`docs/design/custom-descriptors.md`), and their rewrite has not been
made to work with this one.

### The pass

Lowering and every optimizing pass know one form of a virtual call: the
function-reference form above. Devirtualization, type propagation and
the removal of method fields that nothing reads (`ir/devirt.zena`,
`ir/propagate.zena`, `ir/deadslots.zena`) all look for it. So table
dispatch is a rewrite at the end.
`lowerTableDispatch` (`packages/compiler/src/lib/codegen/ir/table-dispatch.zena`)
runs in `ModuleGenerator.compile` after those passes, and after the
compiler has removed the functions, globals and method fields that the
program cannot reach. It runs before the compiler removes the types
that nothing uses (`ir/typeprune.zena`) and gives the rest their
indices. With `--dispatch ref` it does not run, and the module is the
same bytes as before the option existed.

The pass does three things.

1. It finds the class method table structs
   (`ClassCodegenInfo.vtableStructType`, and any struct that extends
   one), and changes each of their `funcref` fields to `i32`.
2. For each global that holds a method table, it gives every function
   that the global's initializer names an index in the function table
   (`WasmModule.dispatchTable`, `WasmFunction.tableIndex`), and sets
   `VTableInit.storesTableIndices` on the initializer. The emitter then
   writes `i32.const <index>` where it wrote `ref.func`. A function that
   several method tables name, such as a method a subclass inherits,
   gets one index.
3. In each function body, it finds each read of a method field. The
   read now gives an `i32`. In the function-reference form the value
   went through a cast to the method's signature and was then the
   callee of a `call_ref`. The pass removes the cast and makes the
   `call_ref` a `call_indirect` that names the signature the cast
   named. A `return_call_ref`, which
   is what a `tail return` statement compiles to, becomes a
   `return_call_indirect` in the same way.

The pass adds two instructions to ZIR, the compiler's intermediate
representation (`docs/design/ir.md`): `IrOp.call_indirect` and
`IrOp.ret_call_indirect`. Each has the operands of a `call_ref`, with
the index where `call_ref` has the function reference, and names its
signature. Only this pass makes them, and the only code that reads
them is the emitter, the printer and the removal of unused types.

If the value read from a method field is used in any other way (stored,
passed as an argument, compared), the pass throws, because an index is
not a function reference. No code the compiler generates today does
that: the execution tests and the compiler's own source compile without
reaching the error.

### The function table

The module declares one table of `funcref` with the same minimum and
maximum size, and fills it with one active element segment at offset 0.
The pass visits the method table globals in the module's order, and each
global's functions in the order of its fields, so the same program gives
the same table.

A function in an active element segment counts as declared for
`ref.func`. Before this option every function whose reference is taken
was listed in a declarative element segment; with table dispatch that
segment lists only the ones that are not in the table.

The module declares the table whenever some method table has a method
field (`WasmModule.hasDispatchTable`), also when the table is empty.
That happens when a program calls a method on a value of a class it
never makes an instance of. The module then has no method table global
for the class. The call is still in the module, cannot run, and names
table 0.

### The signature check

`call_ref` needs a value of the signature's type, which is why the
function-reference form has a `ref.cast` in front of the call.
`call_indirect` does the check itself: it traps unless the function in
the table has the signature it names. The check is a subtype check in
general, and an equality comparison here, because the compiler declares
every function signature final and without a supertype. So the cast is
not replaced by anything in the emitted code.

The removal of unused types keeps a signature when a function has it or
a cast names it. A `call_indirect` can name a signature that no function
in the module has, in the same kind of program as the empty table above,
so the removal also keeps the signature of each `call_indirect`.

### Types that become equal

Changing a field's type can make two struct types structurally the same
that were different before. A method table with one method becomes
`(struct (field i32))`, which another struct with one `i32` field
already is. WebAssembly treats two such types as one type, and a type
test for one would then pass for the other, unless they are declared in
the same recursion group. `WasmModule.layoutTypes` puts the types that
would otherwise be equal into one group. `ModuleGenerator.compile` runs
it after the pass: at `-O1` and `-O2` it ran at that point already, and
at `-O0` it runs there when the pass changed a field.

## Measurements

Zena's ports of the Are We Fast Yet benchmarks
(`benchmarks/are-we-fast-yet`), built at `-O2` with and without
`--dispatch table`, for Wasmtime 52.0.1 (run by `zena-run`) and, as a
`zena-js` module, for V8 in Node 26. Each of the four builds ran every
benchmark for 20 iterations, three times, the builds taking turns. A
number is the mean of all the iterations of a build, the first ones
included, in milliseconds per iteration. Measured on 2026-12-24 on an
idle 16-core machine.

| benchmark  | Wasmtime, `ref` | Wasmtime, `table` | V8, `ref` | V8, `table` |
| :--------- | --------------: | ----------------: | --------: | ----------: |
| CD         |            46.4 |              46.4 |      20.2 |        20.2 |
| DeltaBlue  |            29.0 |              21.4 |      11.3 |        11.3 |
| Havlak     |            67.7 |              57.9 |      34.0 |        32.6 |
| Json       |            28.8 |              28.6 |      21.0 |        20.9 |
| Richards   |            98.3 |              97.8 |      40.6 |        40.8 |
| Bounce     |            18.3 |              19.7 |      11.1 |        11.2 |
| List       |            17.7 |              18.0 |       9.7 |         9.8 |
| Mandelbrot |            32.4 |              32.1 |      27.0 |        26.9 |
| NBody      |            10.6 |              10.8 |       9.3 |         9.5 |
| Permute    |            28.0 |              28.1 |      19.2 |        19.0 |
| Queens     |            18.9 |              19.2 |       6.8 |         6.8 |
| Sieve      |            36.1 |              26.4 |      16.5 |        16.4 |
| Storage    |            67.7 |              67.5 |      24.9 |        25.3 |
| Towers     |            30.7 |              30.7 |      17.6 |        17.4 |

On Wasmtime, DeltaBlue is 26% faster and Havlak 14% faster. On V8
nothing changes by more than the 4% of Havlak.

Two more rows move on Wasmtime, Sieve down and Bounce up, and neither is
an effect of dispatch. The functions that do their work have no call
through a method table, and are the same instructions in both builds
(Sieve's differ in one type index). Counted with
`perf stat -e instructions:u,cycles:u`, each benchmark executes the same
number of instructions in both builds to within 0.1%, and a different
number of cycles: 26% fewer for Sieve, 7% more for Bounce. So the same
code runs at a different speed, which is an effect of where the machine
code and data land.

A profile of the Wasmtime runs (`perf record -e cycles:u`) shows which
cost went. The share of samples in the libcall that reads a function
reference from a struct (`get_interned_func_ref` and what it calls), and
in the subtype check that Wasmtime calls for some casts (`is_subtype`
and `is_subtype_cached`; "Possible extensions" says which casts):

| benchmark | dispatch | reading a function reference | subtype check |
| :-------- | :------- | ---------------------------: | ------------: |
| DeltaBlue | `ref`    |                          17% |           19% |
| DeltaBlue | `table`  |                           0% |           24% |
| Havlak    | `ref`    |                           5% |            0% |
| Havlak    | `table`  |                           0% |            0% |
| Richards  | `ref`    |                          33% |            0% |
| Richards  | `table`  |                          33% |            0% |

The times of DeltaBlue and Havlak fell by 9 points more than these
shares. The profile does not show where that went. A likely part is in
the calling functions: a function that makes a libcall has to save what
it holds in registers around it, and the profile counts that as the
function's own time.

Richards does not change because its function references are read from
closures and for interface calls, which this option leaves alone.

Size: the benchmark harness, one module with all fourteen benchmarks,
is 107,170 bytes with table dispatch and 107,537 without. The `zena`
command's own module (`packages/cli/out/zena.wasm`, which contains the
compiler) is 3,713 bytes smaller of 6.5 MB. What is removed is the cast
in front of each call.

The compiler's own speed was not measured. It cannot change much with
this option as built: at `-O1` the `zena` command's module has about
8,470 calls through a function reference, and about 490 of them go
through a class method table. The rest go through interfaces and
closures.

## Testing

- `packages/compiler/src/test/table-dispatch_test.zena` compiles
  `packages/compiler/test-files/table-dispatch.zena` at `-O0`, `-O1` and
  `-O2` and checks the emitted text: the table, its element segment, the
  `i32` method fields, `call_indirect` and `return_call_indirect`, the
  interface call that is still a `call_ref`, and that a default build
  has none of it. It also checks that the option is refused with
  `--custom-descriptors`.
- `test:execution:table` in `packages/compiler/zena-package.json` runs
  all the execution tests at `-O2` with `ZENA_DISPATCH=table`, and is
  part of the compiler's `test` target. `ZENA_DISPATCH=table` with
  `test:execution` runs them at `-O1`.

One check was made by hand and is not part of the tests: the `zena`
command's module built with `--dispatch table` compiles the benchmark
harness to the same bytes as the module built without it.

## Alternatives considered

**Typed method fields.** A method field of type `(ref $sig)` would
remove the cast and keep `call_ref`. On Wasmtime that is slower, not
faster: the libcall that reads a typed field also looks up the type in
the engine. The benchmark harness has 15 typed function fields, in
closures and in the structs for interface calls. Rewriting the compiled
module so that those fields are `funcref` and each read is followed by a
cast took Richards from 96.8 ms to 91.4 ms. Whether those fields should
be untyped is a separate question, which this document does not decide.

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

None of these is built.

- **Interface calls.** The same rewrite, for the typed function fields
  of the structs that interface calls read. Those calls have no cast
  today, so the pass would take the signature from the field's type.
- **Closures.** A closure's function field would hold an index. Whether
  a function value ever has to be a function reference, for example
  when it is handed to the host, has not been looked at.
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
  comparison alone, and tail-calls the method's body with the receiver
  already typed. This cost is separate from the one table dispatch
  removes, and is there with either form of dispatch.
