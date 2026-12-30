# AI Agent Context: Zena Self-Hosted Compiler

For the broader architecture, see [self-hosted-compiler.md](../../docs/design/self-hosted-compiler.md).
For the current progress and roadmap of codegen, see the new [IR design doc](../../docs/design/ir.md).
For what a compile keeps in the GC heap and how to measure it
(`ZENA_CENSUS=1`), see [compiler-memory.md](../../docs/design/compiler-memory.md);
sizing rules that decide what pays are there too — a wasm GC object is
`ceil16(16 + 4 * fields)` bytes, so removing a field helps only across a
16-byte boundary and removing an object always does.

## Checking Waits for Reachability

A module outside the local project — one the entry point reaches only
across a package specifier, so the whole standard library for an
ordinary program — registers every signature when it is checked and
leaves its function and class member bodies for something to reach.
Reachability asks for one through `SemanticModel.deferredBodies`, just
before it reads node types the body check is what writes. So a body
nothing reaches is never checked, while every file of the local project
is checked in full, reached or not, because its diagnostics are the
author's to see.

That makes checking re-entrant from the reachability walk, which is the
thing to keep in mind when adding a pass that reads
`model.getNodeType`: if it can run on a dependency's body before the
queue walk dequeues it, it has to ask for the body first. See
[lazy-body-checking.md](../../docs/design/lazy-body-checking.md), which
lists the call sites that ask today. `ZENA_CHECK_ALL_BODIES=1` turns
the deferral off — the way to tell a compiler bug apart from a deferral
bug, and the way to see diagnostics in standard library source.

## Purity Is Decided After the Check

`src/lib/codegen/ir/open-writes.zena` (`OpenWriteBounds`) and
`src/lib/codegen/ir/open-effects.zena` (`OpenPurityChecker`, `OpenEffects`)
answer what a function's body or contract expression does to the program's
state directly on pre-reachability Open ZIR: four facts (effect, state read,
write, mutable read), each with the instruction and call chain (`OpenCause`)
that caused it. The rule and its limits are in
[pure-functions.md](../../docs/design/pure-functions.md). `OpenProgram` reuses
each module's `OpenZirCache` and triggers deferred body checking on demand
before lowering referenced callees.

The checker does not call it. A `spec` clause's condition, a `where` predicate,
a class invariant call, and the argument of `old` must be pure or effect-free,
and whether they are depends on bodies that may be in a library checked later.
So the checker records a `PurityObligation` on the `SemanticModel`
(`checker/contracts.zena`), and `checkPurityObligations` in `compiler.zena`
settles them after the check loop, adding its diagnostics to the library's
result. A library that already has errors is passed over.

A body that must change nothing is recorded the same way, as a
`ReadOnlyObligation`: a function or method declared `readonly`
(`checker/statements.zena`, `checkMethodBody`), a `@transparent` or module
getter, and a method that overrides a `readonly` method or implements one of an
interface (`readOnlyPromiseOf` in `checker/classes.zena`, which reads
`MethodInfo.isReadonly` up the superclasses and through the interfaces each
implements). The checker has to be the one to record it, and not the analysis
to find it afterwards, for the reason in the next paragraph.

A verdict depends on bodies, and an export signature says nothing about
a body. So every check settles the obligations of every library, the
ones whose results it carries from the check before included
(`SemanticModel.hasPurityObligations`). A carried library is not checked
again for that: its obligations are on its model, and
`checkPurityObligations` first takes out what the settling before
reported (`DiagnosticCode.ImpureExpression`, which nothing else
reports). Checking such a library again would cost a check of each one
whenever anything changed, the standard library's collections among
them, and would check a member of an import cycle by itself.

Where a member is used through an interface, `OpenPurityChecker` sets
`OpenWriteOptions.trustInterfaceSignatures = true` so interface calls rely only
on the interface's declaration (`interfaceMemberPromisesReadOnly`): a `readonly`
method, a non-`mutating` getter, or a field. Across package boundaries
(`peekCrossPackageBodies = false`), non-`@transparent` calls rely on declared
`readonly` / non-`mutating` contracts, built-in read-only rules (`operator ==`,
`hashCode`, built-in immutable `String`/`BigInt` types), and `@intrinsic`
semantics without peeking into foreign bodies.

`src/test/purity_test.zena` and `src/test/open-effects_test.zena` ask for
verdicts directly, and `tests/language/semantics/contracts/static-*.zena` and
`readonly.zena` are the programs.

## So Is What a Worker Does With Module State

A function that is sent to a worker may not read or assign a module
variable or `static` field that can change, in its body or in anything
the body leads to, unless the declaration is `local`
([sendable-functions.md](../../docs/design/sendable-functions.md)).
`checkWorkerReach` in `compiler.zena` settles that after the purity
check, for the same reason: the answer depends on bodies in every
library. It runs when the program loads a library of `zena:worker` or
a checked library gives a function a `sendable` type
(`SemanticModel.hasSendableFunctions`), first takes out what the
settling before reported
(`DiagnosticCode.WorkerModuleState`), and starts from the libraries
being checked that have no errors. The walk is `workerStateUses` in
`src/lib/codegen/ir/open-worker-reach.zena`, on the purity check's
`OpenAnalysisSession` when there is one.

The walk asks for the deferred bodies it comes to, as reachability does
in a build, so a check of a program that uses workers checks and lowers
the standard library bodies its workers' code leads to. On
`examples/workers/mandelbrot.zena` the walk takes about as long as the
type check before it. A build pays less than that: the bodies are
lowered into the libraries' `OpenZirCache`, where reachability and code
generation find them.

`checkWorkerReach` settles a second rule at the same crossing points
(`workerCrossings`): a closure that crosses may not write to an object
it reached from a variable it captured, because the worker has a copy
of the variable's value. `workerCapturedWrites` asks
`OpenCapturedWrites`
(`src/lib/codegen/ir/open-captured-writes.zena`) about each closure
that captured something, and reports
`DiagnosticCode.WorkerCapturedWrite` at the closure. The analysis
follows an object from the captured variable to the write, through
reads, calls and the closures a body creates, and reports only a write
it followed the whole way. The header of the file lists the writes it
does not see, and
`tests/language/semantics/sendable-functions/captured_writes.zena`
marks two of them `@missing-error:`. It reads only the bodies that
those closures lead to, which the walk before it has lowered, and on a
program with such closures it is a small part of the time of the walk
(the phase `captured-writes` of `--time`).

`tests/language/semantics/workers/` has the programs. They have
`// @compileTarget: zena-component`, which the ones that import
`zena:worker` need: the library is for the component targets only.
`tests/language/semantics/sendable-functions/module_state.zena` is a
program without the directive, since a `sendable` function type needs
no library.

## A Rule Only a Build Asks

`src/lib/analysis/host-boundary.zena` (`refinementsAtHostBoundary`)
reports a refinement type in a signature the host sees: an export of the
entry library, or an `@external` function
([refinement-types.md](../../docs/design/refinement-types.md), "The
host"). `CompileSession.compile` calls it after the check, with
`CompileFileOptions.hostRefinements`: `Refuse` reports every such type,
`Check` only one inside another type, `Trust` none. Under `Check` the
module runs the conditions where the host hands a value in
(`WasmModule.checksHostRefinements`; the reachability and ZIR notes say
where). It is not part of
`checkCompilation`, because whether a library is the entry of a build is
not something a check knows: the language service checks every open
library as an entry, and a library that programs import is right to
export a function that takes a refinement type. So `zena check`,
`zena lint`, `zena check --verify` and the editor do not report it.

## WebAssembly Code Generation

Code generation separates semantic discovery from lowering and emission
(all paths under `src/lib/codegen/`):

- **`reachability/`**: `ReachabilityAnalysis` (RTA). Decides what exists —
  reached functions, generic instantiations, vtable membership — and
  populates the `WasmModule` structural model (`wasm-module.zena`).
- **`module-generator.zena`**: `ModuleGenerator`. Drives the module pass —
  per reached function: AST → ZIR → GVN → verify → emit — and iterates
  `WasmModule` fields calling section hooks on `WasmEmitter`.
- **`ir/`**: the ZIR backend — the compiler's only backend; see
  [ir/CONTEXT.md](src/lib/codegen/ir/CONTEXT.md) for the file map,
  invariants, and verification workflow, and `docs/design/ir.md` for
  the design. `ir.zena` (instruction set + flat encoding),
  `builder.zena`, `cfg.zena`, `lowering.zena` + `lowering-context.zena`
  - per-construct modules (control-flow, patterns, operators, equality,
    templates, intrinsics, scaffold), `gvn.zena`, `verifier.zena`,
    `emit.zena` (SSA destruction, stack scheduling, local coalescing),
    `printer.zena` for WAT-comment dumps.
- **`ir/open-program.zena` / `packages/verifier`**: Pre-reachability
  verification runs directly on Open ZIR (`collectOpenProgramUnits`,
  `collectReachableOpenProgram`) without running reachability or Wasm
  module layout (`docs/design/open-zir.md`). `Compiler.checkPackage`
  checks a package on each of its targets, and `CompileSession.compile`
  accepts pre-verified `ProvedChecks` to strip proved runtime clauses
  during codegen.
- **`wasm-emitter.zena`**: `WasmEmitter` interface. The required hooks for
  generating Wasm modules and instructions.
- **`../simd.zena`** (outside `codegen/`): the fixed-width SIMD instruction
  table — opcode, operand shape, result type and natural alignment for all 236. Both the `@intrinsic` name validator and the ZIR lowering router read
  it, so a name that type-checks is a name that lowers. Rows were read back
  out of an assembled module rather than transcribed; see
  `docs/design/simd.md`.
- **`binary-emitter.zena`**: `BinaryEmitter`. Implements `WasmEmitter` to output
  binary `.wasm` format natively.
- **`wat-emitter.zena`**: `WatEmitter`. Implements `WasmEmitter` to output
  string `.wat` format representation.

## One Compiler, Several Targets

Terminology, which older code and prose do not yet follow: a **library**
is a `.zena` file, a **module** is a Wasm module the compiler emits, and
a **component** is a WASI component. Write new code and comments this
way even where the surrounding text is mixed.

The target is a property of a compile, not of a compiler.
`Compiler.compile` takes a `CompileOptions` record — entry point and
target — and returns a `Future`: every read goes through the
asynchronous `CompilerHost`, a library's imports read together and
parsed in import order, and a
compiler runs one `compile`, `invalidate` or `refreshCache` at a time
(a second call while one is in flight throws). Checking and code
generation are synchronous. See `docs/design/async-compiler.md`.
The compiler keeps a `CompilerTarget` per target
(`src/lib/compiler-target.zena`): a `ModuleResolver` bound to it, the
`LibraryLoader` whose cache is that target's library set, the symbol and
node id generators, and the scope building and import wiring over it.

The library sets are separate because a specifier does not name one
library. `zena:memory` is the free-list allocator on `core` and
the library that delegates to the component's memory on `component`, so
a library importing it has a different dependency on each target, and
therefore a different wiring and a different check. What one compiler
saves is the second compiler, plus everything a repeat compile on the
same target would reload; nothing is shared between two targets yet
(see below).

What a compiler holds (`CompilerOptions`) is the standard library root,
the package map, and the flags that change what parsing and checking
**produce**: `recoverFromParseErrors`, `emitLocations`,
`warnUnnecessaryCasts`. Those are deliberately not per-compile — a
`CheckResult` carried forward from a compile that set them differently
answers a different question. `ProgramCheckResult.settings` records them
along with the target, and `checkCompilation` drops a `previous` that
disagrees rather than mixing the two. Flags that only change the emitted
bytes (`-g`, `-O`) belong to the generator and never affect sharing.

`compileComponentRuntimeModule` is the first caller to use this: a
component build's second core module is compiled at the enclosing
compiler's `core` target rather than on a compiler of its own.
`src/test/multi-target_test.zena` covers the whole arrangement.

### Nothing is shared between targets yet, and what it would take

Each target re-reads, re-parses and re-checks everything it loads. That
is correct but coarse, and it is the next thing to fix.

A library can share one `CheckResult` across two targets when every
specifier in its **transitive closure** resolves to the same library on
both. Then its AST, its dependencies' paths and its dependencies'
Symbols are the same objects, so one result is correct by construction.
Nothing weaker works: sharing a result _downstream_ of a divergence
would need the two implementations of a virtual library to agree on type
**identity**, not merely on signatures, and codegen keys on identity —
the `instantiationKeyOf` bug below is what conflating it produces.

There is one more condition. `SharedCheckerState.preludeTypes` and
`wellKnownTypes` are filled per compile from whichever standard library
libraries the compile checked, and every result reads them — an `await`
consults `Future` without importing it. So the libraries declaring
prelude and well-known names must be target-invariant too, or nothing is
shareable.

How much that buys, counting libraries in the union of two targets'
closures:

| pair                     | shareable |
| ------------------------ | --------- |
| `core` vs `component`    | 36 / 45   |
| `zena-js` vs `component` | 4 / 47    |
| `zena-js` vs `core`      | 4 / 46    |

The pair that matters for a component build — its own target and the
`core` one its runtime memory module needs — shares 80%.

The `zena-js` column collapses because of one import. `core/error.zena`
declares `Error` and imports `zena:error-stack`, which is virtual
(`stack-host` on `zena-js`, `stack-none` on `core`, `js`, and `component`).
`Error` is a prelude name and a well-known type, so every library that
mentions it inherits the divergence. `core` and `component` both
resolve `error-stack` to `stack-none`, which is why that pair is
unaffected. Moving the stack-trace dependency out from under the library
that declares `Error` would take `zena-js` vs `component` to roughly 36/46 —
worth more than the keying work itself.

## WebAssembly Code Generation Constraints

- Zena emits **WebAssembly GC** and **Exceptions** native standards. Wasm
  modules must adhere to strict orderings. For instance, the **Type Section
  (1)** must be serialized _before_ the **Function Section (3)** and **Code
  Section (10)**.
- To resolve this, codegen is multi-pass: `WasmModule.layout()` assigns
  indices for all signatures, `struct` layouts, and recursion (`rec`)
  groups before instruction bytecodes are constructed.
- `ByteBuffer` abstractions generate isolated payloads per section, then combine
  them efficiently into a parent buffer prefixed by `length`.
- A struct or array type is emitted `sub final` unless some other type in
  the module declares it as a supertype. Wasmtime's `ref.test`/`ref.cast`
  against a final type is an inline type-index comparison; against an open
  one a failing test calls the `is_subtype` libcall, which leaves JIT code.
  `ModuleGenerator.compile` decides this just before the type section,
  after `pruneTypes` — which can delete the last subtype a type had. See
  `docs/design/struct-finality.md`.

## Language Quirks & Best Practices

- Standard Zena `enum` fields are nominal and must be explicitly cast to
  integers when outputting literal bytecodes.
  - Example: `Opcode.return_ as i32` or `SectionId.Type as i32`
- Unhandled primitive parsing logic should be explicitly thrown to prevent
  silent, hard-to-track runtime fallbacks instead of safely bubbling zeroes:
  - Example: `if (!ok) { throw new Error("Parse check failed"); }`
- Prefer strongly typed Zena structures (`class FunctionSignature`) rather than
  raw byte buffers internally while traversing semantic nodes.
- **Classes, not collection interfaces, in annotations.** A field,
  parameter or return typed `Map<K, V>`, `Set<T>` or `Array<T>` makes
  the compiler wrap the class in an interface fat pointer at every
  store or call that hands it a `HashMap`, `HashSet` or
  `GrowableArray`: a 32-byte allocation per crossing and an indirect
  call per use. Annotate with the class, and let `new` infer it
  (`new Map()` is a `HashMap`). The interface is for a slot that is
  genuinely polymorphic: a public entry point other packages implement
  or call (`CompilerHost`, `CompilerOptions`), or a list that is
  assigned from several representations and never pushed into (the
  type model's `typeArguments: Array<Type>`). The checker enforces the
  consequence: narrowing a parameter fails wherever an interface-typed
  value still flows in, which is how the sweep in
  docs/design/compiler-memory.md was driven.
- **Structural Records vs Classes:** Prefer structural types/records (e.g.,
  `type CompilationUnit = {ast: Module, model: SemanticModel}`) over classes
  when identity or methods are unneeded. This reduces boilerplate and aligns
  better with data-oriented tree processing.
- **Topological Sorting & `CompilationUnit`:** Rely on the `Program.units` array
  being topologically sorted during compilation. This separation of concerns
  allows Codegen to incrementally assign deterministic WASM indices across
  multiple modules without walking the dependency graph itself.
- **Symbol Disambiguation in Wasm:** When resolving call targets during codegen,
  explicitly throw on `null` (unresolved/compilation skip), map local module
  calls via `functionMap` (lookup by symbol ID), and map cross-module calls via
  `exportMap` (lookup by the `ImportSpecifier`'s String name).

## The AST

- A node's `loc` is a byte range `[start, end)` (`SourceLocation` in
  `src/lib/ast.zena`). A binary operator's node (`BinaryExpression`,
  `&&`, `||` and `??` included, and `PipelineExpression`), an
  `AsExpression` and an `IsExpression` start at the operator: `a + b`
  starts at `+`.
- Parentheses are not nodes. `(a + b)` parses to the `BinaryExpression`
  itself, so nothing in the tree records them.
- A lint rule that needs a node's whole source text uses `RuleContext`'s
  `extent`, `start` and `end` (`packages/lint/zena/lib/context.zena`),
  which span the node's descendants and widen over the parentheses
  around them.

## Debugging the compiler

- Print from the compiler with `console.log`, rebuild the CLI module
  (`./target/release/zena build ./packages/cli:build`), and compile a probe with
  `./target/release/zena build <probe>.zena -o <probe>.wasm`, which
  always compiles and prints the compiler's output. `zena run` reuses a
  cached module unless given `--no-cache`.
- To skip the CLI module rebuild, build stage A alone and compile with
  it. The probe must be inside the repository, which is where the
  compiler module reads source from:

  ```bash
  ./target/release/zena build ./packages/compiler:build:cli
  ZENA_COMPILER_WASM=packages/compiler/out/cli.wasm \
    ./target/release/zena build <probe>.zena -o <probe>.wasm
  ```

- To compare two compilers (`origin/main` and your branch, say), build
  stage A from each tree, keep both `cli.wasm` files, and compile the
  same inputs with each through `ZENA_COMPILER_WASM`. With the variable set, `zena` skips its
  compile cache.
- `typeToString` prints a class, interface or alias as its name and type
  arguments only, so two types with the same name from different
  libraries print alike. Print `declaringModuleOf(t)` (`src/lib/types.zena`)
  beside it to tell them apart.
- Read an environment toggle once per compile, as `compile-file.zena`
  does. Each `getEnv` call asks the host for the whole environment and
  searches it, so a toggle read per function or per instruction repeats
  that host call thousands of times.

## Build System (Zebra)

- Test runners and execution pipelines rely on Zebra scripts in
  `zena-package.json`.
- Treat Zebra caches as truth. If an output binary (like `cli.wasm` or
  test-specific `.wasm` payloads) is repeatedly "missing" or "deleted", check
  the manifest `output` glob intersections immediately—make sure `build:tests`
  is safely excluding `cli.wasm`.

## Portable Tests

**Portable tests** are compiler-agnostic language tests under
`tests/language/`, split into `syntax/`, `semantics/` and `execution/`.
Each category has a runner written in Zena, in `src/test/`:

| Runner                    | Checks                                                   |
| ------------------------- | -------------------------------------------------------- |
| `portable_syntax.zena`    | parse → AST vs. the `.ast.json` snapshot beside the test |
| `portable_semantics.zena` | check → diagnostics vs. `@error:` / `@warning:`          |
| `portable_execution.zena` | compile + run → vs. `@result:` / `@stdout:`              |

`@error:` is matched **on line as well as message, one-for-one, and
every error must be claimed**. A directive describes the line it sits
on when there is code in front of it (`let a = x as i32; // @error: …`)
and otherwise the next line that is neither blank nor a comment. Two
directives need two errors; an error nothing describes fails the test.
It used to match any diagnostic anywhere in the file, which let four
directives in `invalid-casts.zena` pass against two unrelated errors
while the messages they named had changed underneath them, and hid 58
unclaimed errors suite-wide.

`@missing-error:` records an error the language _should_ report and does
not. It asserts the absence, so implementing the check fails the test
and tells you to promote the directive — the marker retires itself
instead of rotting. Two are marked today: the nested-generic-union check
([#118](https://github.com/elematic/zena/issues/118)) and a borrow storage
rule.

They share `src/test/portable-harness.zena` (directory discovery,
`// @name: value` directive parsing, skip accounting). The execution
runner additionally uses `zena:process` to run each language test in its
own `zena run` worker, with a bounded pool and a 120s per-test
deadline (`waitFor`); `run-wasmtime.js` grants it `--allow-spawn` and
sets the pool size (`ZENA_TEST_PARALLELISM`, else `min(cpus, 8)`).

**The execution runner compiles in batches and runs in isolation.** It
embeds the compiler (it imports `../lib/...` directly), so it compiles
every test itself before running any, many entry points through **one**
`Compiler` with the incremental `ProgramCheckResult` threaded — the
stdlib is then parsed and checked once per batch rather than once per
test, which is where nearly all the cost was (a five-line test cost
0.385s to compile against 0.027s for a cache hit). Only _running_ is
isolated, one `zena run` process per test, because that is where
traps and hangs live.

The runner also builds its own `BinaryGenerator` (`compileOne`), so an
environment toggle that `compile-file.zena` reads does not reach it. A
toggle the suite should honour is read in `compileOne` too and declared
in the test script's Zebra `env`, as `ZENA_PROPAGATE` is.

**Sharing a compiler is worth a lot, and then worth nothing.** Compiling
all 465 tests in one process, varying only how many entry points share
one `Compiler` and timing the compile loop:

| entries per compiler | 1   | 8   | 16  | 24  | 58  | 465 |
| -------------------- | --- | --- | --- | --- | --- | --- |
| compile time (s)     | 28  | 19  | 19  | 19  | 22  | 30  |

One compiler for the whole suite is _worse than not sharing at all_, and
the whole win is in by about eight. What a compiler accumulates per
entry point — nominal types and type parameters in `SharedCheckerState`,
nodes in its `ModelIndex`, instantiations interned onto the stdlib's own
generic types — is never collected while it lives, and past a couple of
dozen entry points that outweighs the stdlib it saves re-checking. There
is nothing to dispose selectively: the instantiations are interned onto
the shared stdlib types themselves, so the shared part _is_ what the
per-entry work grows. Replacing the compiler is the disposal, and it
costs about 17ms.

So the runner caps entries per compiler (`entriesPerCompiler`, 16) rather
than letting the batch be however many tests a worker was handed —
otherwise the suite would get quietly slower per test as it grew. The
slicing across worker processes is for parallelism, and is what keeps the
compile phase at 3.7s of wall time. Whole suite: 33.6s → 21.2s with
nothing cached, 3.5s → 7.0s on a repeat run — the repeat costs more
because it genuinely recompiles all 465 rather than serving `zena`'s
cache.

`CompileSession` (`src/lib/compile-file.zena`) packages the same
arrangement for other drivers, with the same cap; `zena test` compiles
its files through it (`packages/cli/CONTEXT.md`, "Tests").

**A library is checked once, whichever programs load it.** Each check
is handed the check before and carries its results. A library can sit
out a program: the first and third programs of a batch import
`zena:json` and the second does not. The second check keeps the
library's result aside (`ProgramCheckResult.resting`), and the third
carries it from there. A check does not leave a library as it found
it: default values are spliced into the arguments of calls, and each
class has its one type object. So a second check of the same AST is
not the first check again, and before results rested, programs failed
in a batch that compile alone. `src/test/incremental-check_test.zena`
has the cases, and `src/test/session-probe_test.zena` the ones that
still differ from a compile alone.

Batching needed one compiler fix first, and it was not a codegen bug:
generic instantiations are interned on the generic source, and the key
was the type argument's _name_, so two entry points that each declared a
`class Item` shared `zena:iterator`'s `Iterable<Item>` and the second
emitted an interface trampoline that downcast to the first's struct.
`instantiationKeyOf` in `lib/types.zena` now keys nominal types by
identity; `src/test/type-instantiation_test.zena` guards it.

**A module is emitted the same bytes wherever it falls in a batch**, and
that had to be made true too. `Type.hashCode` is a process-global uid,
so a `HashSet<Type>` iterates differently depending on how many types
the process has built — and RTA walked `referencedTypes` to intern wasm
types and register function-value wrappers. Compiling one file eight
times in a process produced two modules of the same length and
different content: a permuted type section, and whichever of two
same-signature wrappers was registered first. Unlike `WasmType`'s uid
the counter cannot be reset per compile, because a long-lived compiler
interns semantic types across compiles; instead `referencedTypes` is an
`OrderedTypeSet` that iterates in insertion order.
`src/test/codegen-determinism_test.zena` guards it, and needs a _run_
of repeat compiles to do so — divergence is not monotonic in batch
position, so a two-compile version of that test passed with the bug
fully present.

Symbol and node ids are state of the same kind. A compiler numbers
symbols and nodes as it loads libraries, so a program compiled after
another one gets other ids than it gets in a compiler of its own. A
hash container keyed by an id, or by a class key, which has a symbol id
in it, then iterates in another order. Reachability registered a
library's classes, rooted the type section and queued a body's
referenced symbols in those orders, and 103 of 183 language tests were
a different module in a batch than alone. So a container that is keyed
that way and iterated is insertion-ordered (`new Map<K, V>.ordered()`):
the semantic model's declaration maps, the sets of a
`SymbolDependencies`, and the maps of `WasmModule` and reachability
that are keyed by class, interface, closure or method. A container that
is only looked up stays a plain hash map. The second test in
`codegen-determinism_test.zena` compiles a program alone and after
another program on the same compiler.

Which bodies of a dependency are already checked is state too, because
they are checked as programs reach them. A function with no return
annotation has its body checked by the first body that calls it, to
learn its type. That check used to record the function as a closure of
the calling body, and which body calls first depends on what the
programs before reached. The closure was never emitted, but its
signature was made when it was registered, so a real closure with the
same signature had its type at another place in the module. The check
of a body for its return type now records nothing for reachability
(`CheckerContext.#inferFunctionType`): the function's own statement is
checked afterwards and records it. The third test compiles a program
after one that reached such a function through another caller.

A default value is checked with its function's body, and reachability
reads its type at a call that leaves the argument out, to register a
function the default names as a function value. Without a check of the
callee's body first, the type was there only when an earlier program
had reached the callee, and the function was registered at another
place. The walk of such a call asks for the body
(`#checkBodyAround` in `reachability/visitor.zena`), and the fourth
test has the case.

The checker asks for a body as well: a condition that calls a function
with an `ensures` clause has the function's body checked first. In the
function's own library that check starts in the middle of the body
with the condition, and it used to record the function as a closure of
itself. In a compiler that had already checked the function from
another library it did not. A body that is asked for is now checked
with records of its own (`CheckerContext.checkApart`, called by
`DeferredModule`), and the fifth test has the case.

A `-g` build and a `.wat` build write names, and a name can have an id
in it: a class's key has the id of the class's symbol, a library
variable's name has the id of its symbol, and the key of a member
declared with a symbol has the id of the symbol's type. A key keeps
the compiler's id, because it is cached on a type that programs share.
So every such id is written by a function of `lib/name-ids.zena`,
after a `~`, which no identifier has: `Item~s8224`. Where a module
writes a name (`BinaryEmitter`'s name section, `WatEmitter`'s text),
`ModuleNames` writes a number counted in that module in the id's
place: `Item~3`. `ModuleGenerator` counts them over the module's types
and functions before anything is written (`namesOf`), so a `.wat` and
a `-g` build of one program have the same names. A new name that needs
an id gets it from the functions of `lib/name-ids.zena`. An id joined
into a name any other way is written as the compiler numbered it, and
the module then differs after another program. The sixth and seventh
tests compile with names.

**Discovery has no allow-list.** A test runs because the file exists.
The only way to hold one back is an explicit directive in the file:

```zena
// @skip: <why this cannot run yet>
```

Every runner prints `N tests, M skipped, K support modules` and lists
each skip with its reason, so a test that stops being collected shows up
as a number that moved. (A _support module_ is an execution-test file
with no `@result:`/`@stdout:` — a module some sibling test imports.)

Run one category, optionally filtered by path substring:

```bash
npm run test:execution -w @zena-lang/compiler-zena -- variables
```

**The execution suite runs twice**, at `-O1` (`test:execution`) and at
`-O2` (`test:execution:o2`, which sets `ZENA_TEST_OPT_LEVEL=2` and writes
to `out/test-exec-O2`). The module loop — inlining,
devirtualization, scalar replacement, type propagation — runs only at
`-O2`, and before the second run nothing but the compiler's own build
put it in front of a small program: five tests failed there unnoticed
(#526). The `-O2` run follows the `-O1` one rather than running beside
it, to keep CI's peak memory where it was.

A third run, `test:execution:table`, is the `-O2` run with the two code
generator options that are off by default. With `ZENA_DISPATCH=table`,
calls through method tables and closures are `call_indirect`s
(`docs/design/table-dispatch.md`). With `ZENA_RECEIVER_THUNKS=1`, a
class's method table reaches an inherited method through a function
that casts the receiver to the class
(`docs/design/receiver-thunks.md`). It writes to
`out/test-exec-O2-table-thunks`. A code generator option that changes
how every program is compiled needs a run like it, since no unit test
sees what the option does to a program nobody thought of. The two
options share the run, to keep the suite at three runs: when it fails
and the other two pass, run `test:execution` with one variable set to
find which option it is.
