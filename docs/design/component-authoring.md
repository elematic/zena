# Component Authoring: WIT-First, Zena-First, and Boundary Rules

## Status

- **Status**: Proposed
- **Umbrella issue**: [#1750](https://github.com/elematic/zena/issues/1750)
- **Related**: [component-model.md](./component-model.md),
  [component-emission.md](./component-emission.md),
  [component-async-exports.md](./component-async-exports.md),
  [ownership.md](./ownership.md),
  [records-and-tuples.md](./records-and-tuples.md),
  [#1749](https://github.com/elematic/zena/issues/1749),
  [#191](https://github.com/elematic/zena/issues/191),
  [#140](https://github.com/elematic/zena/issues/140),
  [#1727](https://github.com/elematic/zena/issues/1727)

## Overview

Zena compiles WebAssembly components against a declared WIT world (`--wit` and
`--world`) and synthesizes typed Zena modules for WIT imports. As component
support grows to cover browser JS-API components, runtime plugins, and
standalone libraries, four gaps have surfaced:

1. **Workflow coverage.** Rich exports currently require authoring a `.wit`
   file first. Zena has no Zena-first workflow that derives a WIT world from
   Zena exports, and no hybrid workflow that pins and verifies a generated
   `.wit` contract.
2. **Authored and synthesized boundaries.** Pure data types (`record`,
   `variant`, `enum`, `flags`) are synthesized even for exported interfaces,
   while exported resources and functions are written in Zena. The boundary
   rules on `resource class`, value types, `#private` fields, getters, and
   refinement types are undocumented and only partially enforced.
3. **Implicit export matching.** Exports are matched by flat top-level name
   against the entry module. Two exported interfaces cannot share a function or
   resource name, helper libraries cannot know a class is exported to WIT, and
   mismatch errors surface inside generated `.component-entry.zena` wrappers
   instead of on the user's declaration.
4. **Wrapper and legacy-codegen overhead.** Imported WIT handles currently
   allocate one to three WasmGC wrapper structs per wire `i32` handle, and user
   WIT packages outside a hardcoded 9-interface allowlist still receive legacy
   `Disposable` classes instead of `resource class`es.

This document specifies the authoring workflows, the explicit export mechanism,
the type restrictions at component boundaries, and the plan to reduce wrapper
overhead.

---

## Authoring workflows

Component authors work in one of three modes:

### WIT-first

An existing WIT world (such as `wasi:http/service`, a browser `world.wit`, or a
host plugin specification) is the source of truth. The compiler checks that the
Zena library satisfies the world's exports and synthesizes Zena modules for the
world's imported interfaces and declared data types.

A library declares its contract in source with `library implements` ([#191](https://github.com/elematic/zena/issues/191))
or at the CLI with `--wit` and `--world`:

```zena
library implements './world.wit' world 'app';
```

### Zena-first

The Zena entry library is the source of truth. The author marks the functions,
resources, and data types that form the component's public API with an explicit
export decorator (`@witExport`, detailed below). The compiler derives the
component's world types directly from those declarations, validates that every
exported signature obeys the Canonical ABI boundary rules, and can emit the
corresponding `.wit` file alongside the `.wasm` component.

### Hybrid generate-then-pin

An author starts in Zena-first mode to iterate quickly without maintaining a
second copy of the API in `.wit`. Once the API stabilizes, the author checks
the generated `.wit` file into version control and verifies future builds
against it using the WIT-first conformance check (`library implements` or
`--wit`). Any accidental breaking change to a parameter type, record field, or
resource method fails compilation against the pinned `.wit`.

---

## Authored and synthesized declarations

A source of confusion in WIT-first components is which Zena types the compiler
synthesizes and which types the author writes. The split follows whether WIT
specifies the entire definition or only an interface:

- **Pure data types (`record`, `variant`, `enum`, `flags`)** have no
  implementation beyond their fields and discriminants. In WIT-first mode, the
  compiler synthesizes them into the virtual WIT module for both imported and
  exported interfaces. For example, in
  `packages/compiler/test-files/component/gfx-surface-provider.zena`, the
  provider exports `interface surface` (which declares `record frame-event`)
  and imports `FrameEvent` from `'test:gfx-surface/surface'`.
- **Imported resources** are opaque host handles. The compiler synthesizes a
  `resource class` whose methods call the lowered WIT imports and whose
  `[Disposable.dispose]` calls `resource.drop`.
- **Exported resources and exported functions** carry user-written state and
  behavior. WIT declares only their public signatures, so the author writes the
  Zena `resource class` or function, and the compiler synthesizes the ABI
  adapter layer (handle table, export wrappers, and destructor wiring) around
  it.

| WIT construct    | Import side                         | WIT-first export side                | Zena-first export side                  |
| ---------------- | ----------------------------------- | ------------------------------------ | --------------------------------------- |
| `record`         | Synthesized case/value class        | Imported from synthesized WIT module | User-authored `value class` (or record) |
| `variant`        | Synthesized sealed hierarchy        | Imported from synthesized WIT module | User-authored `sealed` value hierarchy  |
| `enum` / `flags` | Synthesized `enum` / `distinct u32` | Imported from synthesized WIT module | User-authored `enum` / `distinct u32`   |
| `resource`       | Synthesized `resource class`        | User-authored `resource class`       | User-authored `resource class`          |
| `func`           | Synthesized function                | User-authored function               | User-authored function                  |

---

## Explicit export binding

### Limitations of implicit top-level matching

Today, `wit-module-synth.zena` matches every export in a WIT world against
top-level `export` declarations in the entry module by camelCase or PascalCase
name. That creates four problems:

1. **Flat name collisions.** If a world exports two interfaces that both define
   a `handle` function or a `Context` resource, the compiler rejects the build
   because both map to the same top-level name in the entry module.
2. **Hidden boundary rules.** Reading `export class EventListener` gives no
   signal that the class crosses the Component Model ABI. Restrictions that
   apply only to WIT exports appear surprising and are reported inside the
   generated `.component-entry.zena` wrapper instead of on the declaration.
3. **Conflation with Zena module exports.** Exporting a helper class or
   function from the entry module for tests or sibling Zena modules collides
   with the world's export list.
4. **Re-exports from helper libraries.** In a component built over a library
   module (such as `lit.zena` defining `EventListener` and `templates.zena`
   re-exporting it), the helper library cannot tell that the class is exported
   to WIT, and a decorator that only attaches to class declarations forces the
   helper library to hardcode component export metadata.

### Decorating `export` statements

An explicit export decorator attaches to the `export` statement itself,
including both exported declarations and re-export statements:

```zena
// Exporting a declaration directly (Zena-first or world-level WIT export)
@witExport
export function init(): void { ... }

@witExport
export resource class Surface { ... }

// Re-exporting a class defined in another library
@witExport
export { EventListener } from './lit.zena';

// Binding to a specific WIT interface or renamed WIT export
@witExport('wasi:http/handler')
export class MyServer implements Handler { ... }

@witExport('my:pkg/admin#reset')
export function resetAdmin(): void { ... }
```

Attaching the decorator to `export` solves the helper-library case directly:
`lit.zena` defines an ordinary `export resource class EventListener` with no
WIT-specific binding, and the component entry point chooses which symbols cross
the component boundary with `@witExport export { EventListener } from
'./lit.zena'`.

The decorator gives the checker and language service an explicit signal:

- Ordinary `export` declarations remain Zena-to-Zena exports with no Component
  Model restrictions.
- `@witExport` declarations are validated directly by the checker against the
  boundary type rules (and against the pinned WIT world when `library
implements` or `--wit` is present), reporting diagnostics at the `export`
  site.
- Interface-qualified `@witExport('ns:pkg/iface')` removes the flat-name
  collision limit across multiple exported interfaces.

### Interaction with `library implements`

`library implements` ([#191](https://github.com/elematic/zena/issues/191)) and
`@witExport` serve complementary roles:

- **`library implements`** declares a whole-world conformance check for
  WIT-first and hybrid generate-then-pin workflows: every export required by
  the `.wit` world must be provided, and its signature must match.
- **`@witExport`** declares _which_ Zena exports enter the component world,
  disambiguates multi-interface exports and re-exports, and drives Zena-first
  world generation when no `.wit` file is supplied.

---

## Boundary type restrictions

Crossing the Canonical ABI changes ownership, identity, and encapsulation
guarantees. The checker enforces the following rules on every declaration
exported via `@witExport` or matched to a WIT world export.

### Exported resources must be `resource class`

Today, `emitProgramResourceTables` in
`packages/compiler/src/lib/wit-module-synth.zena` stores exported resource
instances in `Array<ClassName | null>`, which forces exported resources to be
ordinary `class ... implements Disposable` declarations and rejects
`resource class`. Allowing plain classes behind exported WIT resources admits
four soundness bugs:

1. **Retained aliases after dispose.** A function returning WIT `own<R>` can
   keep a reference to the instance in a field or global. When the host drops
   the handle and `<resource>__dtor` runs `[Disposable.dispose]()`, Zena code
   continues holding a live reference to the disposed object.
2. **Double registration.** Returning the same instance twice mints two WIT
   `own<R>` handles for one object. Dropping the first handle disposes the
   object while the second handle is still live.
3. **Escaping borrows.** A method's `self` and any `borrow<R>` parameter arrive
   as ordinary references, so the guest can store them in heap fields past the
   call. `packages/compiler/test-files/component/gfx-surface-provider.zena`
   currently demonstrates this: `openContext` receives a `borrow<surface>` and
   `Context` stores it in a field.
4. **Leaked `own<R>` parameters.** Receiving `own<R>` from a caller hands back
   an ordinary reference with no static guarantee that the guest disposes it.

Requiring `resource class` for every exported WIT resource ([#1749](https://github.com/elematic/zena/issues/1749))
aligns exported and imported resources under the same ownership rules:

| Export position                    | Zena type   | Wrapper table transition                                                                           |
| ---------------------------------- | ----------- | -------------------------------------------------------------------------------------------------- |
| Constructor or `-> own<R>`         | `Own<R>`    | Moves into table via `disown(value)`; no Zena alias remains                                        |
| Method `self` or `borrow<R>` param | `Borrow<R>` | Looked up from table; cannot escape into fields, arrays, or closures                               |
| `own<R>` param                     | `Own<R>`    | Removed from table and returned via `adopt(value)`; must be moved or dropped                       |
| Host drop (`__dtor`)               | —           | Removed from table and dropped via `adopt(value)`, running `[Disposable.dispose](this: Own<this>)` |

When a component wants shared GC state exposed through a WIT resource, the
author writes a thin `resource class` handle holding a reference to the shared
plain class. The handle stays uniquely owned across the boundary while the
shared state remains freely aliasable inside Zena.

### Value types (`record` and `variant`)

WIT `record` and `variant` values are copied across the Canonical ABI with no
object identity and no shared mutability. When Zena-authored classes cross as
WIT `record` or `variant` values (in Zena-first exports or user-authored
bindings):

- **Class kind.** Exported `record` types must be `value class`es (once Value
  Types land in [#140](https://github.com/elematic/zena/issues/140); immutable
  case classes with no `var` fields until then). Exported `variant` types must
  be `sealed` hierarchies of `value class`es (or immutable case classes).
  Ordinary reference classes are rejected at the boundary because neither
  reference identity nor shared mutability survives the Canonical ABI.
- **Private fields (`#field`).** Disallowed on classes exported as WIT
  `record` or `variant`. Every field in a WIT `record` is public and
  constructible by the caller: omitting `#private` fields silently drops state
  on a round-trip (`guest -> host -> guest`), while exposing them on the wire
  breaks encapsulation and lets an untrusted host forge internal state. Types
  that encapsulate private state cross as `resource class`es instead.
- **Getters (`get prop()`).** Pure computed getters over public stored fields
  are allowed on the Zena class and ignored on the wire. Lowering marshals only
  the stored fields; lifting reconstructs the value class from those fields so
  the getters work again in Zena. The host sees only the stored fields. Getters
  backed by `#private` fields are excluded by the private-field rule.
- **Class invariants and refinement types.** Lifting values from the host runs
  the boundary validation checks specified in [#1727](https://github.com/elematic/zena/issues/1727)
  so a host cannot pass a record or scalar that violates a `where` predicate or
  class invariant.
- **Generics and overloads.** WIT signatures are monomorphic. Generic functions
  and generic classes cannot be exported directly without a concrete
  monomorphic wrapper or type alias.

### Nominal and structural WIT records

There is an unresolved tension between two principles for WIT `record` types:

1. **Preserve WIT nominality.** In WIT, two interfaces can declare distinct
   `record` types with identical field names and types. Mapping WIT `record`s
   to nominal `value class`es (or case classes) preserves that distinction and
   gives records named constructors, methods, and `Hashable` conformance.
2. **Keep Zena call sites lightweight.** Constructing nominal classes for every
   options bag or small record (for example, `new RunOptions(...)` or
   `new FrameEvent(...)`) adds import and constructor noise compared to writing
   an idiomatic Zena record literal `{ frame: 1, elapsedMs: 16.5 }`.

Three candidate resolutions remain open:

- **Option A — Nominal `value class` only.** Keep synthesized and Zena-first
  WIT `record`s as nominal `value class`es, relying on concise case-class
  syntax and optional fields.
- **Option B — Nominal `value class` with contextual literal construction.**
  Keep the types nominal, and allow a record literal `{ x: 1, y: 2 }` in a
  position expecting a nominal `value class` (or case class) whose stored
  fields match to construct that class directly. This preserves nominal
  distinction between two different record types while keeping call sites
  lightweight.
- **Option C — Structural records for WIT `record`s.** Emit WIT `record`s as
  Zena `type Name = { ... }` aliases. This maximizes call-site ergonomics and
  automatically rules out `#private` fields, mutability, and identity, at the
  cost of losing nominal distinction between identically shaped WIT records and
  losing methods/getters on the record type.

---

## Wrapper overhead and reduction plan

An audit of `wit-module-synth.zena`, `component-emitter.zena`,
`component-adapters.zena`, and `packages/stdlib/zena/` found unnecessary
wrapper classes and legacy codegen paths on both sides of the boundary.

### Current wrapper inventory

1. **Legacy `Disposable` import path.** `ownedResourceSpecifiers` in
   `packages/compiler/src/lib/wit-module-synth.zena` hardcodes 9 stdlib
   interface specifiers plus the `wasm:js/` prefix. Every third-party WIT
   package, as well as `wasi:sockets/types`, `wasi:cli/terminal-*`, and
   `zenafx:*`, silently generates legacy `final class ... implements Disposable`
   wrappers carrying a runtime `#dropped` boolean and `[markMoved]()` method
   instead of `resource class`.
2. **Layer 1 GC allocation per imported WIT handle.** Every imported WIT
   resource renders as a `resource class` extending `Resource`
   (`packages/stdlib/zena/core/ownership.zena`), allocating a WasmGC struct
   holding `(vtable, #state: i32, #handle: i32)` on every call that returns an
   `own<R>` (such as `createElement`, `nextNode`, or `openAt`).
3. **Layer 2 and Layer 3 stdlib wrappers.** Several standard library modules
   wrap a synthesized `resource class` in one or two more `resource class`es:
   - `zena:fs` `Descriptor` wraps `#inner: Own<WitDescriptor>` with zero extra
     fields (2 GC structs per open file).
   - `zena:http` `ClientResponse` wraps `Own<TransportResponse>` which wraps
     `Own<WireResponse>` (3 `resource class` structs, each carrying `#state:
i32`, per HTTP response).
   - `zena:process` `Process`, `zena:wasm` `Run`/`Session`, and `zena:http`
     `Request` each add a second `resource class` around the synthesized host
     resource.
4. **Property accessor indirection.** Synthesized WIT `[get]`/`[set]`
   properties emit three layers per property: `@external` `_raw` function,
   private `#witGetFoo()`/`#witSetFoo()` method, and Zena property `get`/`set`
   forwarding to the private method.
5. **Exported resource machinery.** Every exported WIT resource emits a
   representation table (`Array<T | null>` + free list), per-member wrapper
   functions, IR lift/run adapters, a destructor shim core module, a fixup core
   module, and a nested component section (required by the Component Model
   binary spec for resource name context).

### Reduction roadmap

1. **Default all imported WIT resources to `resource class`.** Flip
   `ownedResourceSpecifiers` from an allowlist to default-on, migrate the
   remaining unmigrated repo interfaces (`wasi:sockets`, `wasi:cli/terminal-*`,
   `zenafx:*`), and delete the legacy `Disposable` + `#dropped` + `[markMoved]`
   synthesis path.
2. **Immediate wrapper trims (no language changes).**
   - Inline raw calls directly in synthesized Zena `get`/`set` bodies in
     `wit-module-synth.zena`, removing `#witGetFoo()`/`#witSetFoo()`.
   - Collapse `TransportResponse` in `zena:http` by virtualizing
     `ClientResponse` directly per target (3 `resource class` layers down to 2).
3. **Unboxed imported WIT handles and zero-cost resource wrappers.**
   - Investigate allowing an unboxed `resource` representation over `i32`
     (such as `extension resource class on i32`). Because `Own<T>` move
     checking is compile-time and the host handle table already traps on
     invalid handles, imported WIT handles need a `#state` lifecycle field only
     when `disown`/`adopt` is used (which can either live in a small side set
     used only by `disown`/`adopt`, or delegate double-drop safety to the host
     table). That removes the Layer 1 GC struct allocation on every imported
     handle.
   - Investigate `extension resource class` over another `resource class`
     (for example, `extension resource class Descriptor on WitDescriptor`),
     forwarding `Own`/`Borrow`/`Unmanaged` and `Resource` identity with zero
     fields and zero allocation. That removes Layer 2 allocations on pure
     API-adaptation wrappers like `zena:fs` `Descriptor`.
4. **WasmGC Canonical ABI tracking.** Track
   [component-model#525](https://github.com/WebAssembly/component-model/issues/525)
   (WasmGC in the Canonical ABI) and browser `wasm:js/callbacks` evolution.
   Passing WasmGC references directly across the Canonical ABI will remove
   linear-memory staging (`cabi_realloc` and `stagedPtrs`) and guest-side
   handle tables for exported GC resources.

---

## Open questions

1. **Decorator naming and syntax:** `@witExport` vs. `@exports` (from
   [component-model.md](./component-model.md#L332)) vs. `@export`. Also how
   interface-grouped Zena-first exports are grouped (per-declaration interface
   argument vs. exporting a class/namespace representing an interface).
2. **Nominal vs. structural WIT records:** Choosing among Option A (nominal
   `value class`), Option B (nominal `value class` + contextual record-literal
   construction), and Option C (structural records).
3. **Unboxed handle `disown`/`adopt` semantics:** Whether an unboxed
   `extension resource class on i32` tracks `disown`/`adopt` via an opt-in
   side set, restricts `disown`/`adopt` to boxed `resource class`es, or relies
   on the host handle table.
4. **Doc consolidation:** Whether to keep `component-model.md`,
   `component-emission.md`, and `component-async-exports.md` as separate
   documents (refreshed to match the current 5 targets and `zena:wasi`) or
   merge their current-state overview into one reference doc.
