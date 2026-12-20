# Component Model & WIT Interop

## Status

- **Status**: Implemented — WIT-typed modules, synthesized canonical ABI
  marshaling (scalars, strings, lists, records, variants, enums, flags,
  resources, `stream<T>`, `future<T>`, spilled parameters), WASI 0.3 stdlib
  bindings (`zena:fs`, `zena:cli`, `zena:console`, `zena:time`, `zena:random`,
  `zena:fetch`, `zena:http`, `zena:wasi`), `resource class` imports/exports,
  and browser `wasm:js/*` conventions have landed.
- **Related**: [README.md](./README.md), [emission.md](./emission.md),
  [async-exports.md](./async-exports.md), [authoring.md](./authoring.md),
  [runtime-components.md](./runtime-components.md),
  [wit-parser.md](./wit-parser.md), [targets.md](../targets.md).

## What exists today

| Piece                                   | State                                                                                                                                                                                                                                                                                                                                                               |
| --------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| WIT lexer / parser / resolver           | ✅ Done — [wit-parser.md](./wit-parser.md), 211/211 wasm-tools UI tests, `@external-id`, `get`/`set` accessors                                                                                                                                                                                                                                                      |
| WIT → component type sections           | ✅ Done — `packages/wit-parser/src/component-encoder.zena` round-trips through `wasm-tools component wit` and drives every imported interface                                                                                                                                                                                                                       |
| Parser in the compiler's build          | ✅ Done — injected as `ImportTypeEncoder`, kept out of the language service's graph                                                                                                                                                                                                                                                                                 |
| Component emission                      | ✅ Done — [emission.md](./emission.md): native `BinaryEmitter` component encoding, `--wit`/`--world` checking, 5 targets ([targets.md](../targets.md))                                                                                                                                                                                                              |
| Language prerequisites                  | ✅ Done — `Result`, narrow ints (`u8`/`i8`/`u16`/`i16`) with `FixedArray<u8>`, `ByteArrayType` retired, `Disposable`, `resource class`, affine move checking, implicit drop, `ResourceCell<T>`                                                                                                                                                                      |
| WIT-typed modules & canonical ABI       | ✅ Done — `packages/compiler/src/lib/wit-module-synth.zena` synthesizes imports and `.component-entry.zena` export wrappers for scalars, strings, lists, records, variants, enums, flags, resources, `stream<T>` (`u8` and typed), `future<T>`, spilled parameters (>16 sync / >4 async), and browser `wasm:js/*` conventions; runtime support lives in `zena:wasi` |
| Imported & exported WIT resources       | ✅ Done — imported resources synthesize as `resource class` by default (only `zenafx:host/*` temporarily opted out, #1752); exported resources must be `resource class`es backed by `ResourceTable<R>` (`zena:wasi`) / `ResourceCell<R>` (`zena:core`) (#1749)                                                                                                      |
| Explicit exports & Zena-first authoring | 📋 Planned — see [authoring.md](./authoring.md) (#1750, #1754, #1755)                                                                                                                                                                                                                                                                                               |

## Sequencing: p3-first

**The target is WASI 0.3 (p3), and p2 APIs were skipped rather than finished.**
A p2 call blocks (`blocking-write-and-flush`, `descriptor.read`), and while the
guest is blocked the host cannot re-enter through the async callback, freezing
timers and every task in the program. WASI 0.3 makes every potentially-blocking
operation an async import or a stream, riding the event loop in `zena:wasi`.
The initial p2 stdio scaffold was retired once `zena:console` moved to
`wasi:cli@0.3.0`'s `write-via-stream`; no p2 interface is imported anywhere in
the tree, and `packages/stdlib/zena/wit/` vendors WASI 0.3 only.

Compilation targets — `core`, `js`, `zena-js`, `component`, and
`zena-component` — are defined in [targets.md](../targets.md). Component binary
encoding and the two-core-module memory layout are covered in
[emission.md](./emission.md).

---

## Part 1: Three things people call "a handle"

The question "how do you get a handle to an interface — do you construct it, or
is it handed to you?" has three different answers, because WIT uses one word
for three unrelated things.

### 1. An _imported interface_ — neither. It is **linked**.

A component's world lists interfaces it imports. Those are satisfied at
instantiation time by the host or by a composition tool. From inside the guest
there is no object and no constructor: you cannot allocate one, and you cannot
conjure an extra one at runtime. After canonical lowering an imported interface
is just a set of core wasm imports.

**But "linked" does not mean "one".** A world may import the same interface any
number of times under distinct names, and each one is an independently wired
instance. Verified against `wasm-tools` 1.252.0:

```wit
package test:b;
interface handler { handle: func(x: string) -> string; }

world w {
  import upstream: handler;
  import downstream: handler;
  import handler;          // the unaliased/default one
  export handler;          // import and export the same interface: fine
}
```

That survives the full round trip — `component embed --dummy` → `component new`
→ `component wit` reproduces all three imports — and lowers to three _distinct_
core import modules, which is what a Zena `@external` binds to:

```wat
(import "cm32p2|upstream"        "handle" (func ...))
(import "cm32p2|downstream"      "handle" (func ...))
(import "cm32p2|test:b/handler"  "handle" (func ...))
```

Aliasing works cross-package, and versions namespace independently
(`dep:h/handler@1.0.0` and `dep:h/handler@2.0.0` coexist in one world). So all
three of the obvious mechanisms — **renaming, namespacing, and
instantiation-time wiring** — are real and compose.

The one thing genuinely fixed is the _count and names_: the set of import slots
is frozen in the world at compile time. You choose how many `handler`s you want
and what to call them when you write the world; you cannot ask for an
`n+1`-th at runtime.

> **On the `wasi:http` comment.** `wasi:http@0.3.0` carries a
> `client` interface duplicating `handler`, explaining that "some Component
> Model tooling (including WIT itself) is unable to represent a component
> importing two instances of the same interface." As of `wasm-tools` 1.252.0
> that is no longer true of WIT or of the binary format — the test above is
> exactly the shape it says is impossible. Treat the comment as stale, or as
> referring to specific guest toolchains; it is **not** a constraint Zena needs
> to design around.

### 2. An _exported interface_ — you don't get one, you **implement** it.

`world service { export handler; }` means the host will call _you_. There is no
handle; there is an obligation. In Zena this is a class or function you write
plus a declaration binding it to the world's export.

### 3. A _resource_ — **this** is the real handle.

`request`, `response`, `input-stream`, `fields` are resources: opaque `i32`
handles into a host-owned table. These you genuinely do construct
(`response.new(...)`), receive as parameters (the `request` passed to
`handle`), pass on, and must eventually drop. Ownership is tracked
(`own<T>` vs `borrow<T>`) and **moves** are real:

```wit
consume-body: static func(this: request, res: future<...>) -> tuple<stream<u8>, ...>;
```

`consume-body` is a _static_ function taking `this` explicitly precisely because
it consumes the `request`. After that call the handle is dead.

**Summary answer**: interfaces are linked (in as many named slots as the world
declares), exports are implemented, resources are handles. Only the third is a
value with a lifetime.

---

## Part 2: What `import ... from` a WIT means in Zena

### The specifier

Zena already resolves bare specifiers as `package:path` through a package map
([package-manifest.md](../package-manifest.md)). WIT interface names have the
shape `namespace:package/interface@version`. The first two segments fit Zena's
existing grammar exactly:

```zena
import {Request, Response, Handler} from 'wasi:http/handler';
```

`wasi` is the package, `http/handler` is the path. **No new specifier grammar.**

Versions deliberately do _not_ appear in the specifier — `@0.3.0`
is not valid in a Zena specifier and adding it would fork the grammar for one
consumer. The version is pinned in the resolution file, which is already where
Zena pins things:

```json
{
  "packages": {
    "wasi": {
      "wit": "./wit",
      "world": "wasi:http/service@0.3.0"
    }
  }
}
```

**DECIDE**: one WIT-backed package per WIT namespace (`wasi` → all of
`wasi:*`), or per WIT package (`wasi:http` → its own entry)? The former reads
better at the import site; the latter maps 1:1 onto WIT packages and versions
independently. Recommendation: per namespace, with per-package version pins
inside the entry.

### What the import _does_

It is a **linking declaration**, not a value binding. `import {send} from
'wasi:http/client'` asserts "this component's world imports `wasi:http/client`",
and binds `send` to it. Consequences that should be stated plainly in the
language reference:

- Importing an interface **adds it to the component's world**, subject to
  reachability: dead-code-eliminated imports are omitted from the emitted
  component so the host only grants what the program actually uses.
- Importing the same interface in two modules with the same specifier yields
  **the same** instance — one import slot, deduplicated.
- Additional instances are available, but must be **named** (below).

### Named import slots

Because a world can import one interface into several named slots (Part 1),
Zena needs surface syntax for "give me _another_ one, called this". Without it
the middleware shape — forward to an upstream `handler` while exporting
`handler` — is inexpressible in Zena even though it is expressible in WIT.

The natural fit for Zena's existing grammar is a subpath on the specifier, since
`package:path` already permits multiple segments:

```zena
import {Handler} from 'wasi:http/handler';             // the default slot
import {handle as upstream} from 'wasi:http/handler#upstream';
import {handle as fallback} from 'wasi:http/handler#fallback';
```

Each distinct `#name` becomes one `import <name>: wasi:http/handler;` in the
emitted world and one core import module (`cm32p2|upstream`). Omitting `#name`
selects the unaliased slot.

**DECIDE**: `#slot` on the specifier, versus declaring slots in the manifest and
importing them as distinct module names. The specifier form keeps the slot
visible at the use site; the manifest form avoids new specifier grammar. Weak
recommendation for the specifier form — the slot is important information
about the component's world and belongs where a reader will see it.

For example, `wasi:http/middleware` both imports and exports `handler`:

```zena
import {handle as upstream} from 'wasi:http/handler#upstream';
```

The emitted world is `import upstream: wasi:http/handler; export
wasi:http/handler;`, and a composer decides what fills `upstream`.

This is the piece that makes the capability story in the next section work at
the component boundary rather than only inside the guest.

### What WIT interop synthesizes

Today `wit-module-synth.zena` synthesizes flat functions, resource classes,
records, variants, enums, and flags directly (Layer 1 below). A future
optional three-layer shape would add an interface and forwarding class to
reconcile ambient imports with [capabilities.md](../capabilities.md):

1. **Raw functions** — direct, faithful, one Zena function per WIT function,
   canonical-ABI lowered. Zero cleverness.
2. **A Zena `interface`** mirroring the WIT interface, so callers can be written
   against a type rather than against ambient imports.
3. **A class implementing (2) by forwarding to (1)**, plus one singleton per
   declared import slot.

This is the shape the stdlib uses for console (`console/interface.zena`
declares `Console`; `console/component.zena` and `console/host.zena` implement
it; `zena-package.json` picks per target).

Layer 2+3 is what reconciles the Component Model with
[capabilities.md](../capabilities.md), which wants "capability received, not
imported" and mockable I/O. Zena code above the binding passes a `Handler` value
around, substitutes a fake in tests, and hands a restricted implementation to a
dependency — none of which the WIT layer sees or constrains.

The two sources of multiplicity compose cleanly, and it is worth being precise
about which is which:

- **At the component boundary**, each named import slot is a separate instance,
  wired by the host or composer. Real capability distribution: two `handler`
  slots can be satisfied by two different components.
- **Inside the guest**, any number of Zena objects can implement the generated
  interface — fakes, wrappers, restricting proxies — at no ABI cost and with no
  world changes.

So the capability model is not a workaround for a Component Model limitation, as
an earlier draft of this document claimed. Slots give genuine boundary-level
multiplicity; layer 2+3 gives unlimited in-guest multiplicity on top. Code
written against the generated interface does not care which it is given, which
is the property capabilities.md is after.

---

## Part 3: Exports

> **Superseded in detail by [authoring.md](./authoring.md).** Currently exports
> match top-level names against `--wit`/`--world` implicitly; explicit export
> binding (decorating `export` statements and `library implements`) is designed
> in [authoring.md](./authoring.md) (#1754). The sketch below is kept as early
> design context.

A world export is an obligation. The binding needs a way to say "this Zena
symbol satisfies it". Proposal:

```zena
import {Handler, Request, Response, ErrorCode} from 'wasi:http/handler';

@exports('wasi:http/handler')
export class MyServer implements Handler {
  handle(request: Request): Result<Response, ErrorCode> { ... }
}
```

Notes:

- The generated `Handler` interface is the contract, so `implements` gives you
  arity/type checking of the export for free.
- The class must be **no-arg constructible**: the p3 spec says "a host may
  arbitrarily reuse or not reuse component instance ... a component must be able
  to handle 0..N calls to `handle`". The generated glue owns instantiation.
- For single-function interfaces, allow `@exports` on a plain function; it is
  the common case and a class is ceremony.

**DECIDE**: `@exports('...')` decorator vs. a `world` declaration in
`zena-package.json` naming the implementing module. Recommendation: the
decorator — it keeps the obligation next to the code that satisfies it, and
`@external` already establishes the precedent for boundary decorators.

---

## Part 4: How this relates to wac

wac is a **composition** language. It operates on already-built components, and
in wac, instances _are_ first-class values: you instantiate a component, maybe
several times, and wire specific exports into specific imports.

The difference is **not** one-instance versus many — Zena can declare as many
named import slots as it likes (Part 1). The difference is _declaring slots_
versus _filling_ them:

|                               | wac                                | Zena source imports             |
| ----------------------------- | ---------------------------------- | ------------------------------- |
| Operates on                   | built components                   | one component's own source      |
| Instances                     | N, created and wired by the author | N, one per declared import slot |
| Decides _how many_            | the composer                       | the component author            |
| Decides _what satisfies each_ | the composer, explicitly           | not decided; left open          |
| When                          | after compilation                  | at compilation                  |

So the two are complementary rather than competing. Zena's job is to emit one
well-formed component whose world declares the slots it wants — `upstream`,
`fallback`, the default `handler` — with accurate types. Choosing which
component ends up plugged into each slot is wac's job, and stays an out-of-band
step over components Zena emits.

This is a weaker and more accurate claim than an earlier draft of this document
made. The practical consequence for Zena is a _requirement_, not a limitation:
the import design must let an author name slots (Part 2), because a component
that cannot say "I want a second `handler` called `upstream`" cannot be
composed into a middleware chain no matter how good the composer is.

---

## Part 5: Type mapping

**This table is the canonical WIT → Zena mapping** — the one the
synthesized modules implement and cite. Measured over the pinned
`wasi-http` tree (WASI p2: 33 files, 7 packages, 32 interfaces, 173
functions). Counts are comment-stripped text matches, so ±a few — they
are for sizing, not accounting.

| WIT                        | Zena                                                                                   | p2 uses           | State                      |
| -------------------------- | -------------------------------------------------------------------------------------- | ----------------- | -------------------------- |
| `s32`, `s64`, `f32`, `f64` | `i32`, `i64`, `f32`, `f64`                                                             | 2                 | ✅ exists                  |
| `u32`, `u64`               | `u32`, `u64`                                                                           | 53                | ✅ exists                  |
| `u8`, `u16`, `s8`, `s16`   | `u8`, `u16`, `i8`, `i16`                                                               | 34                | ✅ exists                  |
| `bool`                     | `boolean`                                                                              |                   | ✅ exists                  |
| `char`                     | —                                                                                      | **0**             | deferred: p2 never uses it |
| `string`                   | `String`                                                                               |                   | ✅ exists                  |
| `list<u8>`                 | `FixedArray<u8>`                                                                       | 11                | ✅ exists                  |
| `list<T>` (other)          | `Array<T>` / `FixedArray<T>`                                                           | 11                | ✅ exists                  |
| `tuple<A, B>`              | inline tuple                                                                           | 11                | ✅ exists                  |
| `option<T>`                | `Option<T>`                                                                            | 50                | ✅ exists                  |
| `result<T, E>`             | `Result<T, E>`                                                                         | **101 + 10 bare** | ✅ exists                  |
| `record`                   | case class                                                                             | 10                | ✅ synthesized             |
| `variant`                  | sealed case-class hierarchy                                                            | 8                 | ✅ synthesized             |
| `enum`                     | enum                                                                                   | 6                 | ✅ synthesized             |
| `flags`                    | `distinct type … = u32` + constants                                                    | 3                 | ✅ synthesized             |
| `resource`                 | `resource class` (default for all interfaces except temporary `zenafx:host/*` opt-out) | **25**            | ✅ synthesized             |
| `own<T>` / `borrow<T>`     | `Own<T>` / `Borrow<T>`; `Unmanaged<T>` for an own inside an aggregate                  | 0 / 13 explicit   | see Part 6                 |
| `stream<u8>`               | `zena:stream`'s `Stream<u8>`                                                           | **0**             | ✅ synthesized             |
| `future<T>`                | `Future` (result payloads are stored `Result`s)                                        | **0**             | ✅ synthesized             |
| `result<_, E>` (bare arm)  | a `void` lane, `witUnit()`-filled                                                      | **0**             | ✅ synthesized             |
| `stream<T>` (other)        | `Stream<T>`, generated per-element pumps                                               | **0**             | ✅ synthesized             |
| bare `future`              | —                                                                                      | **0**             | open                       |

**Name mapping.** WIT names are kebab-case and Zena identifiers cannot
contain `-`, so synthesized modules convert: functions and parameters
become camelCase (`wait-for` → `waitFor`, `max-len` → `maxLen`), and
the reverse conversion (`toKebabName`) already governs exports. The
conversion is bijective for names that are single-case ASCII words —
which WIT's grammar guarantees — so no synthesized name can collide
with another from the same interface. Type names become PascalCase by the
same rule.

Notes on the representation choices above (all landed):

- **Narrow integers (`u8`/`u16`/`i8`/`i16`)** map 1:1 to WIT's narrow integer
  types; see [arithmetic-conversions.md](../arithmetic-conversions.md).
- **`list<u8>`** maps to `FixedArray<u8>` (the extension class over the
  intrinsic `array<u8>`), replacing the retired `ByteArrayType`.
- **`result<T, E>`** maps to `Result<T, E>` — an inline multi-value union
  (`inline (true, T, _) | inline (false, _, E)`) in return position, and stored
  `Result<T, E>` inside `Future` / aggregates (see [result-option.md](../result-option.md)).
- **`option<T>`** maps to `Option<T>`.

### Browser Component Model conventions (`wasm:js/*`)

To support browser component hosts implementing the Component Model JS-API
conventions (e.g. Firefox's `wasm:js/*` prototype, `examples/web-components/`),
`wit-parser`, `wit-module-synth.zena`, `wit-imports.zena`, and
`component-emitter.zena` implement four web-specific extensions:

1. **`[get]` / `[set]` property accessors.** `packages/wit-parser/src/parser.zena`
   parses WIT `get` and `set` function accessors (`FuncAccessor.Get`,
   `FuncAccessor.Set`). In `component-encoder.zena`, setters are deferred after
   getters so `[get]` always precedes `[set]` in the binary scope (as required
   by `Binary.md`). In `wit-module-synth.zena`, an instance `[get]` method with
   zero parameters and a non-void result synthesizes as a Zena property getter
   (paired with its matching void `[set]` method as a Zena property setter,
   forwarding to `#witGet*`/`#witSet*` helpers); fallible or static setters
   render as `setFoo` / `getFoo` methods.
2. **`@external-id("...")` attributes.** `wit-parser` parses
   `@external-id("...")` on WIT items (`externalIdOf`), and both
   `component-encoder.zena` and `component-emitter.zena` emit `0x02`
   `nameattributes` with the `0x02` `external-id` attribute in component import
   and export names.
3. **`wasm:js/*` member pruning.** `#reachedJsMembers` in `wit-imports.zena`
   tracks the exact functions, resources, and transitive `use` dependencies
   referenced from any `wasm:js/*` interface. Compiling against a large shared
   `web.wit` therefore emits only the DOM resources and methods the component
   actually calls, plus only the `wasm:js/callbacks` exports it needs.
4. **`wasm:js/cast` encoding.** `component-encoder.zena` recognizes the
   `wasm:js/cast` import (`isCastImport`) and emits its `use`d resource types
   as aliased inputs without re-exporting them from the `wasm:js/cast` instance
   type, matching the JS-API cast convention.

---

## Part 6: Resource lifetime

**Zena is GC'd. Component Model resources are linear and must be explicitly
dropped. WASM-GC has no finalizers.** Note that
[weak-references.md](../weak-references.md) solves its problem by delegating to
the JS host — that escape hatch does not exist inside a WASI component.

Three hazards, specific to WIT:

1. **Leaks.** Nothing drops a handle when the wrapper object becomes garbage.
   A server that leaks one `fields` handle per request dies in production.
2. **Use-after-move.** `request.consume-body(req)` invalidates `req`; affine
   move checking catches local use-after-move at compile time, and the
   lifecycle flag traps any dynamic misuse rather than hitting a recycled
   handle index.
3. **Child-before-parent ordering.** `request-options` obtained from a `request`
   "must be dropped before the parent `request` is dropped".

This is not a WIT-specific problem. `zena:fs` descriptors, `zena:memory`
allocations, and FFI handles all have the same shape, and
[concurrency.md](../concurrency.md)'s `isolated<T>`/`frozen<T>`/`borrow` is the
same machinery from the parallelism side. The unified ownership system lives in
**[ownership.md](../ownership.md)**.

### How synthesized wrappers use ownership

- **Resource wrappers are `resource class`es extending `Resource`**, carrying
  `#handle: i32` and the inherited `owned | disowned | moved | dropped`
  lifecycle flag (`zena:core/ownership.zena`).
- **Release is implicit**: owned `Own<R>` bindings drop automatically at scope
  exit via `[Disposable.dispose](this: Own<this>)`, which calls canonical
  `resource.drop`. Concrete `resource class`es without an explicit or inherited
  `[Disposable.dispose]` receive a default synthesized release that marks the
  resource dropped (and releases any `Own` fields).
- **`ResourceCell<T>`** (`zena:core`) holds an `Own<T>` in an unrestricted
  `Disposable` wrapper, loans `Borrow<T>` via `borrow`, and returns `Own<T>`
  once via `take` / `tryTake`, encapsulating `Unmanaged<T>`.
- **Synthesized signatures mark consuming operations** via `Own<R>` parameters
  and `Borrow<R>` for borrowed parameters / method receivers.

### `disown`/`adopt` are the handle-table transitions

ownership.md §"Disowning and adopting" defines `Unmanaged<T>` plus two
conversions. Beyond being a user-facing escape hatch, **they are
the ABI boundary operation**, so synthesized wrappers use them directly:

- An **exported** function returning `own<T>` must hand the raw handle index to
  the host and stop tracking it. That is `disown`.
- An **imported** function returning `own<T>` yields an index Zena must start
  tracking. That is `adopt`.

The state flag above grows one value — `owned | disowned | moved | dropped` —
and `adopt` throws on anything but `disowned`, so a double-adopt is a clean Zena
error rather than a recycled-index trap. A disowned handle is also the escape
valve for the two hazards nothing static will catch: **child-before-parent
ordering** (a disowned `request-options` can outlive its parent `request`) and
resources whose release point is not lexical.

### Resource classes in synthesized modules

Imported WIT `resource` declarations render as `resource class`es by default
(`rendersAsResourceClass` in `packages/compiler/src/lib/wit-module-synth.zena`,
with only `zenafx:host/*` temporarily opting out while `packages/zenafx-ui`
migrates its `Node` handles, #1752). Every resource's
`[Disposable.dispose](this: Own<this>)` calls canonical `resource.drop`, and
every position that names it spells a handle:

| WIT position                                           | Zena spelling  | what the wrapper does                                                 |
| ------------------------------------------------------ | -------------- | --------------------------------------------------------------------- |
| `own<r>` result, `result<own<r>, e>`, `option<own<r>>` | `Own<R>`       | `new R(handle)`; released at scope exit unless moved                  |
| `own<r>` parameter                                     | `Own<R>`       | `disown(value).[rawHandle]()`: the move ends the caller's binding     |
| `borrow<r>` parameter, a method's `self`               | `Borrow<R>`    | `value.[rawHandle]()`                                                 |
| `own<r>` or `borrow<r>` inside a list, record, variant | `Unmanaged<R>` | lifted as `disown(new R(handle))`; the program `adopt`s what it keeps |

Exported (program-provided) WIT resources are also required to be `resource
class`es (#1749). Their synthesized representation tables in
`.component-entry.zena` use `ResourceTable<R>` from `zena:wasi` (backed by
`ResourceCell<R>` from `zena:core`, which encapsulates `Unmanaged<R>`
internally): constructors and `own<r>` results insert `Own<R>`, methods and
`borrow<r>` parameters borrow via `ResourceTable.borrow`, `own<r>` parameters
reclaim `Own<R>` via `take`, and `<resource>__dtor` removes and disposes via
`tryTake`.

The aggregate row is forced: a record, variant, or list member may not carry an
affine `Own<R>` or second-class `Borrow<R>`, and `Array<Own<R>>` waits on
`scoped T` (ownership.md §"Affine fields", §"Affine type arguments").
`Unmanaged` is the regime ownership.md names for both, and for a value the
program never releases: the filesystem's `get-directories` hands back preopens
that live as long as the program does, and the test runners keep the processes
and runs they start in arrays, waited on before they exit. `result` and `option`
payloads stay `Own`. A `result` is a tuple, which holds an owner as an affine
value: a pattern moves it out, and an index read borrows it (#495). `Some<T>` is
a class, and reading the owner out of one moves it (#379 records the gap this
leaves open: a second read mints a second owner).

Lowering an own parameter is `disown`, which the handle table needs anyway
(§"`disown`/`adopt` are the handle-table transitions"): the wrapper's binding
is dead after the call, a disowned wrapper is never implicitly released, and
nothing is left for a moved flag to guard. The legacy `Disposable` form with
`#dropped` and `[markMoved]` remains only for `zenafx:host/*` until its
migration lands.

All standard library WASI and host interfaces (`zena:host/process`,
`zena:host/wasm`, `zena:wasm/*`, `wasi:filesystem/types`, `wasi:http/types`,
`zena:host/http-server`, `zena:host/terminal`, `wasi:cli/terminal-*`,
`wasi:sockets/types`), `wasm:js/*`, and all user-defined WIT packages render as
`resource class`es.

Three checker gaps found while probing the shapes those migrations
need, each with a repro under `tests/language/execution/ownership/`
marked `@skip` until fixed: a consuming method that neither moves nor
disposes its receiver leaks it (#378), reading an owner out of a
generic class's field twice mints two owners (#379), and a compound
assignment whose right side consumes a receiver is reported as a use
after move (#380). An `Unmanaged<R>` does not coerce to `Borrow<R>`
(`semantics/ownership/unmanaged-is-not-a-borrow.zena`), so a function
that must take both an owner and a preopen takes `Unmanaged<R>`. A
lifted `future<T>` stays a `DeferredFuture` (`Disposable`, dropped by
hand where unobserved): as a resource class it could not extend
`Future`, so `await` on it would go, and the futures `wasi:http`
returns sit inside tuples, where an owner cannot live.

---

## Part 7: `Result` as an inline union

The inline representation fits WIT's _shape_ directly. WIT's `result` has four
forms and the WIT parser models them as `ResultKind(ok: TypeRef | null, err:
TypeRef | null)`, which maps onto the two arms with `_` in the unit slots:

| WIT            | Zena                                          |
| -------------- | --------------------------------------------- |
| `result<T, E>` | `inline (true, T, _) \| inline (false, _, E)` |
| `result<T>`    | `inline (true, T, _) \| inline (false, _, _)` |
| `result<_, E>` | `inline (true, _, _) \| inline (false, _, E)` |
| `result`       | `inline (true, _, _) \| inline (false, _, _)` |

Measured across the pinned WASI trees (291 `result` occurrences total),
`result<_, E>` is the single most common form (117 occurrences), and roughly
88% of uses appear in return position where the inline multi-value tuple costs
no heap allocation. The remaining ~12% appear in stored or nested positions:

- **31** nested inside another generic — `future<result<_, error-code>>` (25,
  across WASI 0.3's async surface), `option<result<…>>`, `tuple<…, future<result<…>>>`
- **4** in parameter position —
  `consume-body: static func(this: request, res: future<result<_, error-code>>)`
- **2** nested in itself — `option<result<result<option<trailers>, error-code>>>`
- **1** as a record field — `response: result<outgoing-response, error-code>`

`Result<T, E>` works in both positions (#495): inline multi-value tuples in
return position and stored `Result<T, E>` inside `Future`, `Option`, records,
and parameters, with per-arm narrowing in `match`:

```zena
match (foo()) {
  case (true, let value, _): use(value)
  case (false, _, let err): handle(err)
}
```

Destructuring into separate locals (`let (ok, value, err) = foo(); if (ok) …`)
was rejected because narrowing tracks single symbols rather than correlated
bindings; `match` gives single-evaluation, per-arm narrowing, and decidable
exhaustiveness over literal `true`/`false` tags (see
[result-option.md](../result-option.md)).

---

## Open questions (collected)

1. ~~Resource lifetime~~ — settled: `resource class`, `Own`/`Borrow`/`Unmanaged`,
   and `ResourceCell<T>` ([ownership.md](../ownership.md), Part 6; only
   `zenafx:host/*` remains to migrate in #1752).
2. **Named import slots**: `#slot` on the specifier vs. manifest-declared slots
   (Part 2). Blocks middleware-shaped components either way.
3. **WIT-backed package granularity**: per namespace or per WIT package (Part 2).
4. ~~Does a DCE'd import stay in the emitted world?~~ — settled: no, only
   reached imports are emitted (and `wasm:js/*` prunes per member).
5. **Explicit export binding**: `@witExport` / decorating `export` statements
   vs. `library implements` — tracked in [authoring.md](./authoring.md) (#1754,
   #1755).
6. **`char` representation** — `flags` is implemented (`distinct type ... = u32`);
   `char` and bare `future` remain deferred.
7. ~~Native component emission vs. `wasm-tools`~~ — settled: emitted natively
   in `BinaryEmitter` ([emission.md](./emission.md)).

## Related

- [README.md](./README.md) — overview of Component Model design docs
- [emission.md](./emission.md) — native binary component emission and layout
- [async-exports.md](./async-exports.md) — concurrent async exports and task driver
- [authoring.md](./authoring.md) — WIT-first vs. Zena-first authoring, explicit exports, wrapper reduction
- [targets.md](../targets.md) — five compilation targets and capability flags
- [runtime-components.md](./runtime-components.md) — dynamic extension loading (`zena:extensions`)
- [wit-parser.md](./wit-parser.md) — WIT lexer, parser, resolver, and component type encoder
- [capabilities.md](../capabilities.md) — capability values; reconciled in Part 2
- [ownership.md](../ownership.md) — unified resource-management model (Part 6)
- [filesystem.md](../filesystem.md) — filesystem design
- [exceptions.md](../exceptions.md) — `try`/`finally`, whose lowering scope-exit release shares
- [concurrency.md](../concurrency.md) — async/CPS and `isolated<T>`/`frozen<T>`/`borrow`
- [implementation-plan.md](../implementation-plan.md) — language implementation plan
- [linear-memory.md](../linear-memory.md) — `zena:memory`
- [package-manifest.md](../package-manifest.md) — specifier and resolution machinery
