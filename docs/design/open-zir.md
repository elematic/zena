# Open ZIR and the Two-Phase Lowering Pipeline

Status: **Implemented through pre-reachability Open ZIR lowering, SSA variable promotion, specialization, RTA summaries, borrow/move flow checks, drop-plan lowering, purity/effect analysis, value analysis, and direct Open ZIR verification; legacy AST lowerer, concrete verification pipeline, open-world stand-ins, and `ClassFlow` removed.** Per-file `.zir` disk caching and moving `explodeRecordParameters` onto Open ZIR remain follow-up work. This document specifies how
Zena moves from reachability-first concrete ZIR lowering to pre-reachability
**open ZIR** lowering and whole-program **concretization**, as outlined in
[checks-and-proofs.md](./checks-and-proofs.md#compiler-pipeline-overview) and
[ir.md](./ir.md#13-zir-as-a-disk-format-for-incremental-compilation).

## Target pipeline

```
per library      parse → bind (scopes, names)
per cycle group  check signatures → the library's interface
per function     check the body (types, inference, narrowing via flow.zena)
                 lower to open ZIR (keeping clause checks & refinement conditions)
                 flow checks (moves, await)
per package      summaries (intra-package read/write sets)
per function     value analysis → the solver (optional)
───────────────  cacheable above this line; every build below
program          reachability → lower to concrete ZIR → optimize → layout → emit
```

Today, `ModuleGenerator.compile()` runs whole-program reachability (RTA) first,
populates `WasmModule` (`WasmStruct`, `WasmFunction`, `WasmGlobal`, vtables,
record dispatch tables), and lowers only reached specializations directly into
concrete WasmGC ZIR. Post-optimize layout (`eliminateDeadSlots`,
`eliminateDeadFields`, `pruneTypes`, `wasm.layoutTypes()`) already finalizes
struct fields, vtable slots, and rec groups after optimization.

Two couplings keep lowering behind RTA today:

1. **Whole-program hierarchy queries inside lowering.** Roughly 20 call sites
   across `lowering.zena`, `lowering-context.zena`, `equality.zena`,
   `operators.zena`, `patterns.zena`, `templates.zena`, and `control-flow.zena`
   ask RTA whether subclasses override a field or method, whether a vtable slot
   exists, whether any class defines `operator ==`, or whether any class
   implements a tested interface.
2. **WasmModule-backed tables inside `IrBody`.** `IrBody.typeTable` holds
   concrete `ValType` objects pointing at RTA-built `WasmStruct`/`WasmSignature`
   instances, and `IrBody.refTable` holds `WasmFunction`/`WasmGlobal`/`WasmStruct`
   objects.

Rewriting all ~25,000 lines of lowering at once would break self-compile
fixpoint parity for weeks. The migration therefore lands in four stages, each
independently useful and gated on `packages/compiler:test:fixpoint`.

## Stage 1: Check-stripping pass and single-lowering `build --verify`

Status: **Implemented** (PR #1797).

Previously, `zena build --verify` ran RTA and lowering twice: once in
`compileForVerification` (with `lowersEveryClause = true` and `IrSources`) and
again in `CompileSession.emitChecked` with proved clauses omitted during
lowering.

Stage 1 introduces `stripClauses` (`codegen/ir/strip-clauses.zena`) and the
`BuildVerifier` hook on `ModuleGenerator`:

- `ModuleGenerator.compile()` runs RTA once and lowers every function once with
  all contract clauses, refinement facts, and `old(e)` span metadata recorded on
  `IrClauseCheck` and `IrOldValue`.
- `buildVerifier.finish()` runs verification over those lowered bodies and
  returns `ProvedChecks` (or `null` to abort emission).
- `stripClauses` removes `spec` clauses, verifier-only `isFact` checks (keeping
  `--host-refinements check` guards), non-debug `debug` clauses, proved checks
  and casts, and dead `old(e)` evaluations (both single-block and multi-block),
  followed by block cleanup and standard per-function cleanup.
- `isClauseOnly` and `isClassInvariant` verifier stubs are dropped before
  cleanup, and `-O0` harvests functions/globals stranded by stripped `spec`
  clauses.
- Suspending functions (`gen`/`async`) strip non-runtime clauses from their
  presplit body before state-machine splitting, after handing the full presplit
  body to the verifier sink.

Ordinary builds without `--verify` or `spec` clauses stay on the unchanged fast
path.

## Stage 2: Explicit open operations and concretization

Status: **Implemented.** Removes whole-program hierarchy decisions from lowering while keeping
`WasmModule`-backed `typeTable` and `refTable` intact.

### Motivation

Suppose `deposit(a: Account, amount: i32)` reads `a.balance`. Today, lowering
calls `accessorOverriddenIn` and emits either `struct_get` (if no subclass in
this compile overrides `balance`) or a virtual getter call through the vtable.
For library proofs, `lowering.zena` also records the instruction span
`[first .. last]` in `IrSources.members` so `packages/verifier` can ignore the
concrete choice. For generic classes, `template.zena` records the query answer
as a `Guard` and checks it on every sibling specialization.

Replacing these six hierarchy queries with explicit **open ZIR operations** and
lowering them in a dedicated **concretization pass** (`codegen/ir/concretize.zena`)
eliminates both the side-table audit burden and the template guards.

### Open operation set

Six new `IrOp` values cover every RTA hierarchy query currently in lowering:

| Op                 | Operands                      | `refTable` entry                                                          | Result             | Concretizes from                                              |
| :----------------- | :---------------------------- | :------------------------------------------------------------------------ | :----------------- | :------------------------------------------------------------ |
| `open_member_get`  | `a = receiver`                | `IrRefOpenMember(classType, key, fieldName, isExact)`                     | member `ValType`   | `accessorOverriddenIn`, `vtableSlotIn('get#' + key)`          |
| `open_member_set`  | `a -> [receiver, value]`      | `IrRefOpenMember(classType, key, fieldName, isExact)`                     | void               | `accessorOverriddenIn`, `vtableSlotIn('set#' + key)`          |
| `open_method_call` | `a -> [receiver, argc, arg*]` | `IrRefOpenMethod(classType, key, slotName, method, returnTypes, isExact)` | single or `mv_get` | `memberProvidedIn`, `methodOwnerIn`, `vtableSlotIn(slotName)` |
| `open_eq`          | `a = left, b = right`         | `IrRefOpenClass(operandClass)` (in `extra` or `b` via ref)                | `i32`              | `identityEqualityIn(operandClass)`                            |
| `open_type_test`   | `a = value`                   | `IrRefOpenTypeTest(targetType, isCast: false, nullable: false)`           | `i32`              | `typeTestHasSlot(targetInterface)`                            |
| `open_type_cast`   | `a = value`                   | `IrRefOpenTypeTest(targetType, isCast: true, nullable)`                   | target `ValType`   | `typeTestHasSlot(targetInterface)`                            |

Notes on operand shapes and scope:

- **`open_method_call`** covers normal method calls, operator methods (`+`,
  `compareTo`, unary `-`), template `:toString`, resource `:dispose`, class
  `hashCode`, and `Future.:subscribe`. Direct calls to `super`, `static`
  methods, final methods, and `#`-private methods continue to emit `call`
  directly.
- **Exact receivers** (`LoweringContext.exactValues`, such as freshly
  constructed objects or singletons) can either lower directly during AST
  lowering or pass `isExact = true` on `IrRefOpenMember`/`IrRefOpenMethod` so
  concretization always chooses the direct form.
- **`open_member_get` / `open_member_set`** cover non-private class field and
  accessor reads/writes where a subclass could override the accessor. Affine
  owner-field moves (`this.field` replaced with `null`) and scoped field
  replaces remain explicit in concretization (or keep their field-storage
  semantics attached to `IrRefOpenMember`).
- **`open_eq`** uses `a -> [left, right]` and `b = ref(IrRefOpenClass)` so the
  existing `InExtra` operand shape handles it with two value operands and a ref
  in slot `b`.
- **Effects and traps**: all six ops are conservative (non-removable by DCE,
  not value-numbered), and they never reach `simplify`, `gvn`, `dce`, or `emit`
  because `concretize` eliminates every one of them first.

### Concretization pass (`codegen/ir/concretize.zena`)

`runConcretize(wasm: WasmModule, func: WasmFunction, body: IrBody, scratch: IrScratch)`
runs in `ModuleGenerator.compile()`:

- In ordinary builds: right after `lowerFunction` / `lowerWithTemplates`, before
  `runPerFunctionCleanup`.
- In `buildVerifier` builds: after `buildVerifier.finish()` and `stripClauses`,
  before `runPerFunctionCleanup`.
- In verify-only builds (`compileForVerification`): does not run. The verifier
  receives bodies with `open_*` instructions intact.

For single-instruction expansions (e.g., `open_member_get` → `struct_get`,
`open_method_call` → direct `call`, `open_eq` → `ref_eq`), concretization
rewrites the instruction in place. For multi-instruction or multi-block
expansions (e.g., vtable load + `call_ref`, null-guarded virtual `operator ==`,
or interface type-info slot lookup), concretization splices the expanded blocks
at the instruction's position using the same continuation-block splitting
mechanism as `inline.zena`, preserving SSA dominance and updating `instBlock`
and `tryJoin`.

After `runConcretize`, `verifyIr` rejects any remaining `open_*` opcode. Every
downstream optimization and emission pass (`simplify`, `blockmerge`, `gvn`,
`dce`, `inline`, `devirt`, `sroa`, `sccp`, `licm`, `propagate`, `value-analysis`,
`deadslots`, `deadfields`, `emit`) requires zero changes.

### Payoffs in Stage 2

- **Verifier soundness by construction.** `packages/verifier/src/translate.zena`
  handles `open_member_get`, `open_member_set`, `open_method_call`, `open_eq`,
  `open_type_test`, and `open_type_cast` directly in its instruction switch
  instead of relying on `[first .. last]` instruction ranges in
  `IrSources.members`, `calls`, `equalities`, and `typeTests`.
- **Simpler template ZIR.** Five of the six `GuardKind` variants in
  `template.zena` (`AccessorOverridden`, `MemberProvided`, `VTableSlot`,
  `IdentityEquality`, `MethodOwner`) disappear because template bodies emit
  `open_*` ops and `runConcretize` resolves them per specialization.
- **No more stand-in workarounds for open-world hierarchy queries.**

### Verification gate (`ZENA_CONCRETIZE_CHECK=1`)

A check mode (paralleling `ZENA_TEMPLATE_CHECK=1`) asserts that lowering to
`open_*` + `runConcretize` produces valid ZIR and byte-identical emitted Wasm
compared against the baseline across the portable execution suite and
`packages/compiler:test:fixpoint`. Compile time is measured on the self-compile
at `-O1` and `-O2` (expected overhead under 3%, recovered in Stages 3–4).

## Stage 3: Decoupling Open ZIR from `WasmModule` (Pre-reachability lowering)

Status: **Implemented.** Every user-written function, method, constructor,
accessor, module accessor, closure, exploded core, clause-only stub,
presplit `gen`/`async` body, stand-in generic, and class invariant lowers once
per declaration to pre-reachability Open ZIR (`open-lower.zena`) and specializes
per monomorphized `WasmFunction` (`open-specialize.zena`). Both `template.zena`
and the legacy concrete AST lowerer (`patterns.zena`, `contracts.zena`,
`invariants.zena`, and AST lowering in `lowering.zena`/`control-flow.zena`/
`operators.zena`/`templates.zena`) have been deleted. `lowering.zena` now
retains only compiler-synthesized function builders (trampolines, wrappers,
adapters, structural eq/hash, message codecs, explosion forwarders, `__start`,
lazy globals, and synthesized default/case-class constructors).

### Symbolic tables

Open ZIR replaces `ValType` and `Wasm*` entity references with semantic
equivalents that exist at check time:

- **Symbolic type table (`OpenType`)**:
  - `OpenSemantic(type: Type)` — any interned semantic `Type` from
    `TypeInterner`, including `TypeParameterType` for generic functions,
    classes, and methods.
  - `OpenCell(inner: OpenType)` — heap cell for a mutably captured variable.
  - `OpenClosureEnv(closureNodeId: NodeId)` — closure environment struct.
  - `OpenInlineSlots(layout: InlineLayout)` — multi-value inline tuple/record
    layout.
- **Symbolic ref table (`OpenRef`)**:
  - `OpenFunc(unitPath: String, symbolId: SymbolId, typeArgs: Array<Type> | null)`
  - `OpenGlobal(unitPath: String, symbolId: SymbolId)`
  - `OpenClass(classType: ClassType)`
  - `OpenField(classType: ClassType, fieldKey: String)`
  - `OpenMember(classType: ClassType, memberKey: String, isWrite: boolean)`
  - `OpenMethod(classType: ClassType, memberKey: String, typeArgs: Array<Type> | null)`
  - `OpenInterfaceMethod(ifaceType: InterfaceType, memberKey: String, typeArgs: Array<Type> | null)`
  - `OpenRecordField(recordType: RecordType, fieldName: String)`
  - `OpenStringLit(text: String)`
  - `OpenTag(kind: OpenTagKind)` (`Exception` or `Cancellation`)

### Additional open operations for pre-RTA and generic lowering

In addition to Stage 2's six ops, pre-RTA open ZIR represents constructs whose
concrete WasmGC form depends on RTA specialization or type-argument
representation:

- **`open_new`**: allocate and initialize a class instance before struct field
  layouts and vtable globals exist.
- **`open_iface_pack` / `open_iface_repack` / `open_iface_call`**: pack a class
  into an interface fat pointer, upcast between interfaces, and call interface
  methods/accessors without pre-built pair vtable globals.
- **`open_record_new` / `open_record_get`**: construct and read records without
  pre-built `RecordDispatchInfo`.
- **Type-parameter-dependent ops (`open_zero`, `open_generic_eq`,
  `open_generic_hash`, `open_generic_to_string`, `open_array_get`,
  `open_array_set`)**: operations whose concrete opcode depends on the type
  argument's representation (`i32` vs `f64` vs nullable ref vs non-null ref vs
  `u8`/`i16` packed array element vs `void`).

### Per-function lowering and specialization via concretization

Lowering takes `(declNode, model: SemanticModel, interner: TypeInterner)` and
produces an `OpenBody` with zero `WasmModule` dependency:

- Generic functions, classes, and methods lower **once** with their
  `TypeParameterType`s preserved. This obsoletes both RTA stand-in classes
  (`library-proofs.md`) and two-representative template learning
  (`template-zir.md`), and naturally covers interface-bounded generics, generic
  methods, and nullable class type arguments.
- Suspending functions (`gen`/`async`) remain in presplit `yield_`/`await_`
  form in open ZIR. State-machine splitting moves after concretization and
  `stripClauses`, so stripped `spec` and proved clauses never affect frame
  layouts.

After whole-program RTA determines the reached specializations, concretization
specializes each `(openBody, typeArgSubst, wasm)` into a concrete `IrBody`:

1. Substitute `typeArgSubst` through `openBody.typeTable` and
   `openBody.refTable` and map each entry to `WasmModule`'s `ValType` and
   `IrRef`.
2. Drop zero-width (`void`) parameters, arguments, fields, and returns when a
   type parameter instantiates to `void` (e.g. `Completer<void>`).
3. Lower each `open_*` op into concrete WasmGC instructions using `WasmModule`'s
   hierarchy, vtable, and record dispatch tables, inserting `ref_as_non_null`
   or packed `array_get_u`/`array_get_s` where the concrete representation
   requires it.
4. Strip non-runtime and proved clauses with `stripClauses`, then run the
   existing cleanup, optimization, post-optimize layout, and emission passes.

### Incremental migration for Stage 3

Stage 3 migrates lowering incrementally behind a differential gate
(`ZENA_OPEN_LOWER_CHECK=1`) that compares concretized `OpenBody` output against
direct concrete lowering:

1. Non-generic functions and expressions (primitives, locals, control flow,
   direct calls, globals, arrays, exceptions).
2. Classes, constructors, fields, accessors, interfaces, records, tuples,
   closures, and patterns.
3. Generic functions, generic classes, and generic methods (replacing
   `template.zena` and RTA stand-ins once parity holds across the test suite
   and `test:fixpoint`).
4. Move `explodeRecordParameters` (`explode.zena`) to run after concretization
   (or from open ZIR summaries) and retire the old concrete AST lowerer.

## Stage 4: Open-ZIR flow checks, RTA from Open ZIR, Open-ZIR verification, and `.zir` caching

Status: **Mostly implemented.** Open-ZIR SSA variable promotion
(`open-promote-vars.zena`), borrow-across-suspension and use-after-move flow
checks (`open-flow.zena`), drop-plan lowering (`analyzeOpenDropPlan` +
conditional drop flags in `open-lower.zena`), RTA dependency summaries
(`open-summary.zena`), unified per-`SemanticModel` check-time/RTA/codegen
caching (`open-cache.zena`), pre-reachability program collection and read/write
effect & purity analysis (`open-program.zena`, `open-writes.zena`,
`open-effects.zena`), Open-ZIR value analysis (`open-value-analysis.zena`),
direct Open-ZIR verification (`packages/verifier`, `zena check --verify`,
`zena build --verify`, retiring `verification.zena`, `open-world.zena`
stand-ins, `client-edge.zena`, and `ClassFlow`), and the binary `.zir` codec
(`open-codec.zena`) have shipped. Remaining work:

1. **Argument explosion on Open ZIR.** Move `explodeRecordParameters`
   (`explode.zena`) off AST inspection onto Open ZIR summaries (removing the
   last pre-lowering AST pass).
2. **Per-file `.zir` disk cache.** Persist per-library open ZIR artifacts
   keyed on `(source hash, ZIR format version, compiler version, dependency
interface hashes)` per
   [ir.md](./ir.md#13-zir-as-a-disk-format-for-incremental-compilation).

## Open questions

- **Zero-width `void` slots in open ZIR.** Keeping `void`-typed SSA slots in
  open ZIR (so `T` has uniform arity regardless of whether `T = void`) and
  dropping zero-width operands during concretization is the simplest model.
  Confirm that multi-value inline tuples containing a `void` lane map cleanly
  to concrete lanes during concretization.
- **Argument explosion (`explode.zena`).** Today `explode.zena` inspects ASTs
  before lowering to decide which record parameters to unpack into `.core`
  functions. Running explosion on concrete ZIR after concretization (or from
  open ZIR field-use summaries) removes the last pre-lowering AST pass.
- **Per-function diagnostic fidelity for Stage 4 flow checks.** When move and
  `await` checks move onto open ZIR, `IrSources.nodes` must remain enabled
  during open-ZIR lowering (at least until flow checks finish) so error spans
  point to the exact source expression or move site.
