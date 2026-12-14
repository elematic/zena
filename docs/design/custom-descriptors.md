# WebAssembly Custom Descriptors

This document describes how Zena compiles classes to the [WebAssembly Custom
Descriptors proposal](https://github.com/WebAssembly/custom-descriptors/blob/main/proposals/custom-descriptors/Overview.md)
and outlines the phased plan for WasmGC vtables, V8 benchmarking, and
JavaScript prototype interop.

## Motivation

Every Zena class instance currently stores an immutable `<vtable>` reference in
field 0 of its WasmGC struct (`packages/compiler/src/lib/codegen/reachability/specialization.zena`).
Virtual dispatch reads field 0, downcasts or null-checks the result to the
class's vtable struct, loads the method slot, and calls it through `call_ref`.
Open-world interface type tests cast an `anyref` to `Object` (whose only field
is `<vtable>`), read field 0, and load `<typeinfo>` from the vtable.

The Custom Descriptors proposal lets a WasmGC struct store its runtime metadata
in a custom descriptor struct attached to the engine-managed RTT header:

- A class struct declares `(descriptor $Class.vtable)` and drops field 0
  (`<vtable>`). Each instance shrinks by one reference slot.
- Its vtable struct declares `(describes $Class)`.
- `struct.new_desc` allocates the instance with an exact reference
  `(ref (exact $Class.vtable))` to the vtable global as its final operand.
- `ref.get_desc $Class` retrieves `(ref $Class.vtable)` directly from the
  object header. The result is already non-null and typed as `$Class.vtable`,
  which removes both the field load and the vtable downcast.
- On JavaScript targets (`--target js` and `--target zena-js`), placing an
  immutable `externref` prototype object in field 0 of a descriptor attaches
  that prototype to every JS reflection of the described struct, and
  `wasm:js/prototypes` (`configureAll`) populates constructors, methods,
  getters, setters, and prototype chains at instantiation time.

Wasmtime does not implement Custom Descriptors yet, so emission is opt-in
behind `--custom-descriptors` (and `ZENA_CUSTOM_DESCRIPTORS=1`). V8 (including
Node.js 26) implements the proposal behind
`--experimental-wasm-custom-descriptors` and `--experimental-wasm-js-interop`.
Building this mode lets Zena measure real-world memory, throughput, and
type-section size on its self-hosted compiler (~5,800 structs) and give the
Chrome/V8 team a working compiler and benchmark suite.

## Core WasmGC Representation

### Struct and Vtable Pairing

Without custom descriptors, a class hierarchy emits:

```wat
(type $Animal (sub (struct (field $vtable (ref null $Animal.vtable)) (field $age i32))))
(type $Animal.vtable (sub (struct (field $speak funcref))))

(type $Dog (sub $Animal (struct (field $vtable (ref null $Animal.vtable)) (field $age i32) (field $breed (ref $String)))))
(type $Dog.vtable (sub $Animal.vtable (struct (field $speak funcref) (field $bark funcref))))
```

With `--custom-descriptors`, the `<vtable>` field is removed and the structs
are paired with `descriptor` and `describes` clauses inside mutual recursion
groups:

```wat
(rec
  (type $Animal (sub (descriptor $Animal.vtable) (struct (field $age i32))))
  (type $Animal.vtable (sub (describes $Animal) (struct (field $speak funcref))))
)
(rec
  (type $Dog (sub $Animal (descriptor $Dog.vtable) (struct (field $age i32) (field $breed (ref $String)))))
  (type $Dog.vtable (sub $Animal.vtable (describes $Dog) (struct (field $speak funcref) (field $bark funcref))))
)
```

Each class's vtable global has type `(ref (exact $Class.vtable))`, initialized
by `struct.new $Class.vtable ...`, which produces an exact reference under the
proposal.

### Allocation and Dispatch

Instance allocation moves from `struct.new` (with `<vtable>` as operand 0) to
`struct.new_desc` (with the descriptor global as the last operand):

```wat
;; Before
(struct.new $Dog (global.get $Dog.vtable) (local.get $age) (local.get $breed))

;; After
(struct.new_desc $Dog (local.get $age) (local.get $breed) (global.get $Dog.vtable))
```

Constant singleton globals (`WasmGlobal.initSingletonStruct`) emit
`struct.new_desc` in the same order, because `struct.new_desc` is a constant
instruction.

Virtual dispatch replaces the `<vtable>` field read and downcast with
`ref.get_desc`:

```wat
;; Before
(struct.get $Dog.vtable $bark
  (ref.cast (ref $Dog.vtable)
    (struct.get $Dog $vtable (local.get $dog))))

;; After
(struct.get $Dog.vtable $bark
  (ref.get_desc $Dog (local.get $dog)))
```

### Interface Type Tests (`Object` and `VTableBase`)

For interfaces above the inline-chain threshold (`docs/design/interface-type-tests.md`),
`ReachabilityAnalysis.#layoutTypeTests` creates `VTableBase` (holding
`<typeinfo>`) and `Object` (holding `<vtable>: (ref null $VTableBase)`).

With custom descriptors:

- `Object` has zero fields and `(descriptor $VTableBase)`.
- `VTableBase` has `(describes $Object)` and keeps `<typeinfo>`.
- An `anyref` type test casts to `(ref $Object)` and runs `ref.get_desc $Object`
  to obtain `(ref $VTableBase)` directly.

The proposal's complete-square rule requires that if a descriptor `$D` declares
a supertype `$VTableBase`, then the struct `$S` that `$D` describes must
declare `$Object` (the struct `$VTableBase` describes) as its supertype. In
`analysis.zena`, `candidateRoots` (root vtables extending `VTableBase`) can
otherwise include hierarchies that are not in `objectRoots`. Under custom
descriptors, every root class struct whose vtable extends `VTableBase` must
also extend `Object`. Because `Object` has zero fields, extending it adds no
per-instance storage.

### Pipeline Placement

Custom descriptor lowering runs as a dedicated ZIR pass,
`lowerCustomDescriptors(wasm, bodies)` (`packages/compiler/src/lib/codegen/ir/custom-descriptors.zena`),
in `ModuleGenerator.compile` immediately after `eliminateDeadFields` and before
`pruneTypes` and `layoutTypes`.

Running after `eliminateDeadFields` gives three properties:

1. Every optimization pass (`devirt`, `propagate`, `inline`, `gvn`, `sroa`,
   `escape`, `deadslots`, `deadfields`, and template ZIR) runs unchanged on the
   existing `<vtable>` representation.
2. `eliminateDeadFields` has already deleted `<vtable>` from every class
   hierarchy that never dispatches virtually and never participates in an
   interface type test. Only hierarchies that still retain field 0 (`<vtable>`)
   are converted to custom descriptors; classes with no vtable remain plain
   structs allocated with `struct.new`.
3. When `--custom-descriptors` is off, the pass does not run and the emitted
   bytes for Wasmtime and the bootstrap compiler are unchanged.

The pass performs four transformations on every hierarchy that still has
`<vtable>` at field 0:

1. Links `structType.descriptor = vtableStructType` and
   `vtableStructType.describes = structType` (and `objectStruct` with
   `vtableBaseStruct` when present, enforcing the complete-square supertype
   link).
2. Removes field 0 (`<vtable>`) from each paired class struct (and `Object`).
3. Changes each paired `vtableGlobal.type` to exact `(ref (exact $VTable))`.
4. Rewrites every `IrOp.struct_new` of a paired struct to `IrOp.struct_new_desc`
   (moving operand 0 to the final operand), and rewrites every `IrOp.struct_get`
   of `<vtable>` to `IrOp.ref_get_desc` (folding any immediate `ref_cast` or
   `ref_as_non_null` whose target is already a supertype of `ref_get_desc`'s
   non-null `(ref $VTable)` result).

If an instantiated class in a paired hierarchy has no `vtableGlobal` (its
constructor emitted `ref.null` for `<vtable>`), the pass synthesizes an empty
exact descriptor global so `struct.new_desc` never receives `null` and traps.

### Type Section, Pruning, and Finality Invariants

The proposal imposes four validation rules that affect `typeprune.zena`,
`WasmModule.layoutTypes()`, and `ModuleGenerator.compile`:

1. **Paired liveness (`typeprune.zena`)**: Marking a struct `$S` live must also
   mark `$S.descriptor` live, and marking `$D` live must mark `$D.describes`
   live. Otherwise pruning can leave a dangling `descriptor` or `describes`
   index.
2. **Mutual recursion groups (`layoutTypes()`)**: Adding `descriptor` and
   `describes` edges to Tarjan's adjacency list places `$S` and `$S.desc` into
   the same strongly-connected component, so they are always emitted in the
   same `rec` group.
3. **Intra-group declaration order (`layoutTypes()`)**: A `describes` clause
   may only reference a previously defined type. The intra-group Kahn
   topological sort in `layoutTypes()` must include the edge `$S -> $S.desc`
   alongside `superStruct -> subStruct` so `$S` always precedes `$S.desc`.
4. **Canonical group key and matching finality**: `layoutTypes()` merges
   structurally identical rec groups to preserve nominal class identity; the
   group key must encode `descriptor` and `describes` targets. In
   `ModuleGenerator.compile`, `isExtended` must be unified across each
   `($S, $S.desc)` pair (`isOpen = isExtended[S] || isExtended[D]`) because
   described and describing types must have matching finality (`sub final` vs
   open `sub`).

### Binary and WAT Encoding

Per the proposal's binary specification:

- **Type section clauses** (between `sub`/`sub final` supertype list and `0x5F`
  struct marker):
  - `0x4C <typeidx:u32>` — `(describes $x)`
  - `0x4D <typeidx:u32>` — `(descriptor $x)`
- **Exact heap types** (inside `ref` `0x64` or `ref null` `0x63`):
  - `0x62 <typeidx:u32>` — `(exact $x)` (note `u32`, not `s33`)
- **Instructions**:
  - `0xFB 32 <typeidx:u32>` — `struct.new_desc $x`
  - `0xFB 33 <typeidx:u32>` — `struct.new_default_desc $x`
  - `0xFB 34 <typeidx:u32>` — `ref.get_desc $x`
  - `0xFB 35`–`38` — `ref.cast_desc_eq` / `br_on_cast_desc_eq[_fail]` (Phase 4)

## Measurements (Phase 2)

Measured on Node.js v26.14.0 (V8 14.6.202.34-node.58) with
`--expose-gc --experimental-wasm-custom-descriptors` using
`benchmarks/custom-descriptors/bench-v8.mjs` (2026-12-14).

### Binary Size (`lsp.wasm`, `-O2 -t zena-js`)

| Section   |      Baseline | Custom Descriptors |             Delta |
| --------- | ------------: | -----------------: | ----------------: |
| `type`    |        96,969 |             97,494 |     +525 (+0.54%) |
| `global`  |        46,998 |             47,121 |     +123 (+0.26%) |
| `code`    |     2,881,744 |          2,880,482 |   -1,262 (-0.04%) |
| **Total** | **3,202,472** |      **3,201,858** | **-614 (-0.02%)** |
| **Gzip**  | **1,334,156** |      **1,334,471** | **+315 (+0.02%)** |

Adding `(descriptor ...)` and `(describes ...)` clauses to the self-hosted
compiler's type section costs 525 bytes (+0.54%), offset by 1,262 fewer bytes
in the code section from eliminating vtable downcasts. Type-section field
duplication did not appear on this module.

### V8 Compile Time, Compiler Macro-Benchmark, and Heap

| Metric                                                  | Baseline | Custom Descriptors |              Delta |
| ------------------------------------------------------- | -------: | -----------------: | -----------------: |
| `lsp.wasm` V8 compile (median 15)                       |  1.92 ms |            1.92 ms |      +0.3% (1.00x) |
| `lsp.wasm` cold check incl. stdlib (isolated, median 3) | 140.2 ms |           135.2 ms |      -3.5% (1.04x) |
| `lsp.wasm` `compileToWasm` (isolated, median 7)         |  20.2 ms |            20.4 ms |      +1.4% (0.99x) |
| `lsp.wasm` live V8 heap (isolated, post-GC)             | 28.27 MB |           27.86 MB |   -430 KB (-1.45%) |
| `virtual-dispatch.zena` live heap (400k objects)        | 15.35 MB |           12.29 MB | -3.20 MB (-19.89%) |
| `virtual-dispatch.zena` 10M virtual calls               |  8.52 ms |            8.48 ms |      -0.5% (1.00x) |
| `virtual-dispatch.zena` allocate 400k objects (cold)    | 22.35 ms |           30.07 ms |     +34.5% (0.74x) |
| `iface-test-anyref-many` (24 implementers, median 15)   |  1.51 ms |            1.42 ms |      -6.1% (1.06x) |

Two findings stand out for V8 feedback:

1. **Per-object heap savings**: On `virtual-dispatch.zena` (400,000 live 1–2
   field objects), dropping field 0 (`<vtable>`) saved 3,200,000 bytes
   (8.0 bytes/object, -19.89% heap). On `lsp.wasm` at `-O2`, Zena's
   closed-world dead-field elimination already removes `<vtable>` from most
   classes, so custom descriptors apply only to genuinely polymorphic
   hierarchies and save 430 KB (-1.45%) of live heap.
2. **Cold `struct.new_desc` allocation overhead**: Allocating 400,000 objects
   in a single un-warmed call took 30.07 ms with `struct.new_desc` vs 22.35 ms
   with `struct.new` (+34.5%), despite allocating 20% fewer bytes.

## Phased Plan

### Phase 1: Core Custom Descriptors (Vtables in RTT Header)

- Add `--custom-descriptors` CLI flag and `ZENA_CUSTOM_DESCRIPTORS=1` toggle to
  `BinaryGenerator`, `WatGenerator`, `ModuleGenerator`, `compile-file.zena`,
  and `packages/cli`.
- Extend `WasmStruct` with `descriptor`/`describes` links and `ValType` with
  exact reference types (`ValTypeExactRef`, `ValTypeExactRefNull`).
- Emit descriptor clauses, exact heap types, `struct.new_desc`,
  `struct.new_default_desc`, and `ref.get_desc` in `BinaryEmitter` and
  `WatEmitter`.
- Update `WasmModule.layoutTypes()`, `typeprune.zena`, and finality computation
  in `ModuleGenerator.compile`.
- Add `IrOp.struct_new_desc` and `IrOp.ref_get_desc` to ZIR (`ir.zena`,
  `verifier.zena`, `printer.zena`, `typeprune.zena`, `emit.zena`).
- Implement `ir/custom-descriptors.zena` (`lowerCustomDescriptors`) and
  singleton global `struct.new_desc` emission.
- Verify against Node.js 26 (`--experimental-wasm-custom-descriptors`) on
  class, inheritance, virtual dispatch, interface type-test, and sealed-class
  programs.

### Phase 2: Self-Hosting Benchmarks and Chrome/V8 Feedback

- Compile Zena's self-hosted compiler (`packages/compiler`) and
  `benchmarks/workloads/*` for `--target js` / `--target zena-js` with and
  without `--custom-descriptors`.
- Measure and report to the Chrome/V8 team:
  - Peak heap usage and live object sizes in V8.
  - Execution speed across virtual dispatch, interface type tests, and
    allocation-heavy workloads (including compiling a Zena program inside V8).
  - Binary size and type-section size delta from `(rec $S $S.desc)` groups to
    help evaluate whether the proposal needs type-section field deduplication.
  - Module validation and compilation time in V8.
- Package a reproducible Node/d8 harness so V8 engineers can run Zena's
  compiler and benchmarks directly against local V8 builds.

### Phase 3: JS Interop (Prototypes and `wasm:js/prototypes`)

- Add `--js-prototypes` for `--target js` and `--target zena-js` (implies
  `--custom-descriptors`).
- Pin `<vtable>` for exported classes in `deadfields.zena` and prepend an
  immutable `externref` / `(ref extern)` prototype field as field 0 of their
  descriptors.
- Emit imported prototype globals (`protos`), `env.constructors`, the
  `wasm:js/prototypes` `configureAll` compile-time import, passive `elem`/`data`
  segments describing constructors, methods, getters, setters, static members,
  and parent prototype indices, and the start-function call.
- Update `packages/runtime-js` to pass `builtins: ['js-string', 'js/prototypes']`
  and the `Proxy` proto-factory, and expose `constructors` on the instantiated
  exports.
- Benchmark `configureAll` instantiation latency at scale to give the Chrome
  team startup measurements.

### Phase 4: Descriptor-Equality Casts (Exploratory)

- Add `ref.cast_desc_eq` and `br_on_cast_desc_eq[_fail]` (`0xFB 35`–`38`) to
  the emitters and benchmark them against `ref.test` / `br_on_cast` on V8 for
  open-class exact checks and structurally identical sealed-class variants.
