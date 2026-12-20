# Ownership & Resource Management

## Overview

Zena is garbage-collected, but not everything a Zena program holds is memory the
collector can reclaim. A WASI file descriptor, a WebAssembly Component Model
handle, a linear-memory allocation, a pointer owned by a peer language's
allocator — each must be released by a specific action at a specific time, and
WebAssembly GC has no finalizers to hang that action on.

This document defines the language mechanism for those values: what they are,
how they are declared, and the rules that make sure each one is released exactly
once and never used after release.

Four other designs need it:

| Design                                                   | The resource               | Release action         |
| -------------------------------------------------------- | -------------------------- | ---------------------- |
| [components/wit-interop.md](./components/wit-interop.md) | WIT `own<T>` handles       | host `resource.drop`   |
| [linear-memory.md](./linear-memory.md)                   | `Allocator.alloc` pointers | `Allocator.free`       |
| [filesystem.md](./filesystem.md)                         | WASI descriptors           | descriptor drop        |
| FFI (a peer language in the same binary)                 | foreign allocations        | the peer's deallocator |

[concurrency.md](./concurrency.md) needs the same machinery from a different
direction: a value safe to hand to another thread is one this document would
call uniquely owned. See [Parallelism](#parallelism).

Two design constraints shape everything below:

1. **No lifetime variables.** Zena is TypeScript-shaped; `'a` is not on the
   table.
2. **Align with WIT's vocabulary.** `own` and `borrow` mean here what they mean
   in the Component Model, so that when it gains GC lowering only the lowering
   moves, not the surface.

---

## Concepts

### Resource

A **resource** is a value that holds something the garbage collector cannot
reclaim, and that therefore has a release action.

Resource-ness is a property of a _class_, declared with the `resource` modifier:

```zena
resource class Descriptor {
  #handle: i32;
  new(handle: i32) : #handle = handle;
  [Disposable.dispose](this: Own<this>): void { __wasi_descriptor_drop(this.#handle); }
}
```

`resource class` carries three obligations:

1. **It must provide a release action**, with a consuming receiver:
   `[Disposable.dispose](this: Own<this>): void`. No `implements Disposable`
   clause is written — the `resource` modifier carries the requirement — and the
   consuming receiver is part of the resource-class contract rather than of the
   `Disposable` interface, which cannot express it for both populations. See
   [Release consumes its receiver](#release-consumes-its-receiver). This is what
   makes the class a resource rather than merely a class you must not copy; a
   class that needs uniqueness but has nothing to release is not a resource (see
   [Uniqueness without a resource](#uniqueness-without-a-resource)).
2. **It has no unwrapped form.** Bare `Descriptor` is not a spellable type.
   Every mention in a type position is `Own<Descriptor>`, `Borrow<Descriptor>`
   or `Unmanaged<Descriptor>`, so which regime a signature is in is always
   visible at the signature.
3. **It cannot be an extension class.** An extension class re-presents an
   existing representation such as a primitive or an array; a resource class is
   defined by having no unwrapped representation to re-present.

Ordinary classes are unaffected by any of this, including ordinary classes that
release something — see [`Disposable`](#disposable) below.

### `Disposable`

`Disposable` is the release protocol, declared in `zena:ownership`. One
interface serves every kind of resource, so that a WIT handle, an allocation and
a foreign pointer all release through the same mechanism:

```zena
export interface Disposable {
  static symbol dispose;
  [Disposable.dispose](): void;
}
```

`dispose` is **symbol-keyed**. It is a common enough method name that a class
may already have one meaning something unrelated, and this is a protocol the
language invokes implicitly, so a silent collision would release something at
the wrong time. Call it as `value.[Disposable.dispose]()`.

Two obligations on implementors:

- **Idempotent.** `dispose()` may be called on an already-disposed value and
  must not release twice.
- **Must not throw.** It runs on exception-unwind paths, where a second
  exception would displace the one being propagated.

Implementations are ordinary Zena code — a WIT wrapper calls the imported drop
function, a linear-memory allocation calls `Allocator.free`, an FFI handle calls
the peer's deallocator. Encoding release as an interface rather than a built-in
is what lets one system cover all of them: a pointer owned by a peer's allocator
must be released by _that_ allocator, not by `resource.drop`.

At the core-wasm level, dropping a WIT resource is an ordinary imported function
call rather than an instruction, verified against `wasm-tools` 1.252.0:

```wat
(import "cm32p2|test:brw/i" "sock_drop" (func (;3;) (type 3)))
```

So no new codegen primitive is needed; the existing `@external` path covers it.

**`Disposable` does not imply resource-ness.** Plenty of values want scope-bound
cleanup without the rest of the machinery — a lock guard, a tracing span, a
transaction, a subscription, an arena reset. Those are ordinary classes that
implement `Disposable`, stay freely aliasable, stay spellable bare, and are
released by [`using`](#using). The two populations share the protocol and
nothing else:

|                                   | Released by                 | Guarantee                                               |
| --------------------------------- | --------------------------- | ------------------------------------------------------- |
| `Own<R>` for a resource class `R` | implicit drop at scope exit | static — cannot be forgotten, cannot be used after move |
| An ordinary `Disposable`          | explicit `using`            | deterministic, but not statically checked               |

### Affine types

A type is **affine** when a value of that type may be used _at most_ once. This
is standard substructural terminology: an unrestricted type permits both
duplication and discarding, an affine type drops duplication, a linear type
drops both.

Zena implements true affineness for `Own<T>`, not a variant of it. A value of
type `Own<T>` may be moved to exactly one destination — passed to a function
that takes ownership, returned, stored in a field — after which the original
binding is dead. It may not be duplicated.

Discarding _is_ permitted, and that is what keeps this affine rather than linear:
a program never has to consume an `Own<T>` explicitly. Anything left unmoved when
its scope ends is released by the compiler. Note the consequence — in the
_compiled_ program every path consumes each owned value exactly once, either by
a move the programmer wrote or by a drop the compiler inserted. That is an
implementation property, not an obligation the programmer carries.

Affineness is a property of a _type_, and it is orthogonal to subtyping. It is
not expressible as an interface; see
[Alternatives considered](#alternatives-considered).

### Handles

Every reference to a resource is one of three **handle kinds**, all declared in
`zena:ownership`:

| Handle         | Meaning                                 | Duplicate? | Outlive its extent?                   | Releases?                         |
| -------------- | --------------------------------------- | ---------- | ------------------------------------- | --------------------------------- |
| `Own<R>`       | the owning reference                    | **no**     | — an owner carries its extent with it | yes, when it leaves scope unmoved |
| `Borrow<R>`    | temporary access, no ownership          | yes        | **no**                                | never                             |
| `Unmanaged<R>` | ownership handed back to the programmer | yes        | —                                     | **never implicitly**              |

The three are exhaustive: a resource class has no unwrapped form, so a value of
one is always behind exactly one of them. A fourth type,
[`Scoped<T>`](#scopedt-the-fourth-corner), is not a handle — it applies to any
value, not just resources — but belongs to the same lattice and is introduced
with the async rules that motivate it.

They differ along two independent axes, and keeping the axes separate is what
makes the system tractable:

- **Affineness** governs duplication. Only `Own<R>` is affine.
- **Second-class-ness** governs extent. Only `Borrow<R>` is second-class — and
  "extent" rather than "frame" is load-bearing; see the note under the universe
  table below.

Which yields three universes over all Zena types:

| Universe     | Members                                                | Duplicate? | Outlive its extent?                   | Released?               |
| ------------ | ------------------------------------------------------ | ---------- | ------------------------------------- | ----------------------- |
| Unrestricted | primitives, `String`, ordinary classes, `Unmanaged<R>` | yes        | — extent is the whole program         | never implicitly        |
| Affine       | `Own<R>`, and types containing one                     | **no**     | — an owner carries its extent with it | at scope exit, unmoved  |
| Second-class | `Borrow<R>`                                            | yes        | **no**                                | never                   |
| Scoped       | `Scoped<T>`, and types containing one                  | **no**     | **no**                                | by required consumption |

The two properties are independent, so these are four corners of one lattice
rather than a list: **affineness** governs duplication, **second-class-ness**
governs extent, and `Scoped<T>` is the corner where both bind.

**"Outlive its extent", not "cross a frame boundary".** The restriction on
`Borrow<R>` and `Scoped<T>` is that the value may not be stored in the heap — no
field, array element, or closure capture — and may not be returned _except_ to
the caller that supplied the source it derives from. A value that derives from
nothing has the defining frame as its extent, so for it the two readings
coincide; that is why the shorter phrasing is usually harmless.

The exception is not a loophole, it is what makes the derived cases work at all:

```zena
let name = (f: Borrow<File>): Borrow<String> => f.name;
async function read(f: Borrow<File>): Scoped<Future<String>> { … }
```

Both return a second-class value, and neither escapes: each derives from `f`,
whose extent is the _caller's_ borrow scope — wider than the callee's frame — so
returning hands the value back into a region where it was already valid. What
stays illegal is leaving that region:

```zena
var cache: Borrow<File>;                      // rejected — a field outlives any extent
let leak = (): Scoped<Future<String>> => …;   // rejected — no borrow parameter to derive from
```

For `Scoped<T>` the two axes are satisfied separately and neither conflicts with
returning: a return is a **move**, which is how `Own<T>` returns legally too, and
the derivation rule is what keeps the moved-to location inside the extent.

#### Handles have no runtime representation

The three are **`distinct type` aliases over the resource**:

```zena
export distinct type Own<T> = T;
export distinct type Borrow<T> = T;
export distinct type Unmanaged<T> = T;
```

A `distinct type` is nominally distinct to the checker — `Own<Descriptor>`,
`Borrow<Descriptor>` and `Unmanaged<Descriptor>` are three different types —
while sharing its target's representation. So a handle costs no allocation and
no indirection, and all three lower to the same wasm type: a reference to the
resource. This is what makes `Borrow<i32>` and `i32` the same thing rather than
a special case, and what lets `disown` re-type an object without allocating a
new one.

It is also forced. As real classes the handles broke codegen outright: a
constructor typed `Own<Counter>` is a _different class_ from `Counter`, with a
different constructor arity.

#### Handles are not forgeable

Casting _into_ a `distinct type` is otherwise legal in Zena, which would make
the handles forgeable and the whole static guarantee decorative:

```zena
let forge = (b: Borrow<D>): Own<D> => b as Own<D>;      // two owners, so two drops
let promote = (u: Unmanaged<D>): Own<D> => u as Own<D>; // skips adopt()'s flag check
```

The first creates a second owner, so once implicit drop lands the resource is
released twice. The second bypasses the state-flag check that is the unmanaged
regime's only guard. Both defeat the guarantee outright rather than degrading to
a loud runtime error, which is the worse failure mode.

So **a cast to or from `Own`, `Borrow`, `Unmanaged` or `Scoped` is rejected
outside the `zena:ownership` library**, where `disown` and `adopt` live. Nothing legitimate
needs one: construction produces an `Own<R>`, `disown`/`adopt` change regime, and
`Own → Borrow` at a call site is an implicit coercion rather than a cast.

This is a special case of a general gap — see
[Blessed producers](#blessed-producers).

#### Where the runtime state lives

Because handles are erased, they have nowhere to store anything. Three
different things could be called "state", and only one of them is stored:

|                                                                  | Where                                                         | Notes                                                                                                                                                                                                                |
| ---------------------------------------------------------------- | ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Move state** — is this binding live or moved-from?             | **nowhere; compile time only**                                | This is what §"The branch-join rule" buys: a conditionally-moved value is uniformly dead at the merge, so no runtime drop flag is needed. A local holding an `Own<T>` is an ordinary wasm local holding a reference. |
| **The lifecycle flag** — `owned \| disowned \| moved \| dropped` | **a private field of the resource object**                    | It must be shared by every reference to that resource: an `Unmanaged<R>` alias and a later `adopt` have to observe the same flag, which only works if it lives on the object rather than on a handle.                |
| **The reference itself**                                         | a local, or a **frame field** after the generator/async split | A resource live across a suspension is stored in the state-machine frame; that is the reference moving, not new state.                                                                                               |

So a resource class carries its own state, and the ownership system adds no
per-handle storage anywhere. The one place per-frame runtime state may still be
needed is the `try`/`catch` case in §"Where the join rule does not reach", where
"was this initialized when we unwound?" is genuinely dynamic.

### Resource-ness and affineness are separate

`resource class` declares resource-ness. `Own<T>` declares affineness. They are
different properties and the distinction is load-bearing in two places.

**It determines where the declaration goes.** `Own<Descriptor>` claims to be
_the_ owning reference. That claim holds only because no unwrapped `Descriptor`
alias can exist — which is a property of the class, uniform across every mention
of it, and so must be declared at the class. A per-use annotation could not
support the claim: one reference could be annotated owning and another not, both
naming the same object.

<a id="uniqueness-without-a-resource"></a>
**It leaves room for uniqueness without release.** Some values want to be unique
without being resources — a data structure being transferred between threads, for
instance, has nothing to release but must not be aliased once handed over. Those
are ordinary classes wrapped in `Own<T>`:

- **`Own<R>` where `R` is a resource class** — always available, because there
  is no unwrapped form to alias.
- **`Own<C>` where `C` is an ordinary class** — available only from a _provably
  exclusive source_: a fresh allocation, or an `Own<T>` moved in. Ambient
  aliasing means `Own<C>` and a bare `C` could otherwise name the same object,
  and the exclusivity claim would be false.

Same wrapper, same checking, one extra premise in the second case. This is what
[Parallelism](#parallelism) is built on.

<a id="resource-ness-is-inherited"></a>

### Resource-ness is inherited

A resource class's supertype chain is entirely resource classes. Both
directions of a mismatch are unsound, and in opposite ways.

**An ordinary subclass of a resource** has a spellable bare type. `class Sub
extends Descriptor` could be named, aliased and stored freely while naming an
object with a release obligation — the unwrapped form the resource rule exists
to prevent, reintroduced under a different name. Declare it `resource class
Sub` instead; that is the only difference the rule asks for.

**An ordinary superclass of a resource** is the subtler one, and the reason
this is a rule about the whole chain rather than about the subclass. Inside its
own methods, an ordinary class sees `this` as itself, and that type _is_
spellable:

```zena
class Plain { self(): Plain { return this; } }
resource class OnPlain extends Plain { … }

let r = new OnPlain();          // Own<OnPlain>
let leaked: Plain = r.self();   // bare, freely aliasable
```

The handle's nominal distinctness cannot help here. `Own<OnPlain>` is
assignable to nothing, but the leak does not go through the handle at all — it
happens inside `Plain`, below it, where the static type is an ordinary class
that knows nothing about resources. There is no local fix in `Plain`, which is
why the constraint has to be on the chain.

The same reasoning is why a `Resource` supertype is safe where an arbitrary one
is not: it declares no method that returns `this`, so there is nothing to leak
through. Code reuse that would otherwise want an ordinary base class goes
through composition, or through a mixin whose `on` clause admits resources —
where `this` is a borrow and the second-class rules apply.

---

## Specification

### Owning

A function may **return** an `Own<T>`:

```zena
export function open(path: String, flags: Flags): Result<Own<Descriptor>, Error>
```

A `return f` where `f: Own<T>` is a move — the release obligation transfers to
the caller. Both sides are checkable from the signature alone: there is no
lifetime to name and nothing derived from an argument, so this needs no
whole-program or interprocedural analysis. Returning by value is easy for the
same reason it is easy in Rust; it is returning a _borrow_ that is hard.

Consequently the loan pattern is not forced: `fs.open()` hands a descriptor back
rather than requiring `withFile(path, cb)`.

**The result need not be bound.** Discarding is permitted — that is what makes
this affine rather than linear — so `fs.open(path);` as a statement opens a
descriptor and releases it at the end of that statement, the temporary's extent.
That is safe but almost always a mistake, so an unused `Own<…>` result is a
**warning**, not an error. Making it an error would impose linearity at the
value level, which §"Affine types" rejects.

`Result<Own<T>, E>` costs nothing extra. `Result` is a type alias over an inline
multi-value union, so an owned handle rides in one lane of a multi-value return
and is destructured at the call site:

```zena
if (let (true, f, _) = fs.open(path, Flags.Read)) {
  // f : Own<Descriptor> — moved out of the return, live from here
}
```

### Borrowing

Borrows are bound to an extent and may not outlive it:

1. Legal only as parameter types and local bindings.
2. A function may return a borrow only when it derives from exactly one of its
   borrow parameters (see below).
3. A borrow may not be stored in an object, array, field, or closure capture.
4. Borrowing at a call site is implicit — `read(file)`, not `read(&file)`.

This is what removes the need for lifetime variables. It is a principled
position rather than a shortcut — see Osvald et al., _"Gentrification Gone Too
Far? Affordable 2nd-Class Values for Fun and (Co-)Effect"_ (OOPSLA 2016).

WIT independently forbids returning a borrow, verified against `wasm-tools`
1.252.0:

```
error: function `give-back` returns a type which contains a `borrow<T>`
       which is not supported
```

That constrains the **component ABI boundary** — functions a world imports or
exports — and nothing else. Ordinary Zena functions that never cross that
boundary are governed by rule 2 above, which is weaker.

#### Derived borrows

A blanket ban on returning borrows is too strong for internal code. The cases it
wrongly rejects are the common ones:

```zena
let first = (xs: Borrow<Array<Own<File>>>): Borrow<File> => xs[0];
let name  = (f: Borrow<File>): Borrow<String> => f.name;   // field projection
```

Field projection especially is not optional: if `f.name` on a borrowed `f`
cannot itself be a borrow, borrows are unusable.

The fix is **elision**:

- With exactly **one** borrow parameter, a returned borrow derives from it. The
  caller treats the result as borrowing the argument it passed, so the borrow's
  extent is the caller's existing borrow scope.
- With **zero** borrow parameters, returning a borrow is illegal — there is
  nothing for it to derive from.
- With **two or more**, the signature does not say which one. Rejected
  today; §"Borrow provenance" proposes admitting it, with the callee checked
  against its body and the caller bounding the result by every borrow
  argument.

Projections through fields and indices follow the same rule: a borrow of a place
reachable from a borrowed value derives from that value.

A callback whose result can be second-class counts as a borrow parameter. To
return a borrow, a callback must capture one, which makes the callback itself
second-class, so what it returns has the caller's extent:

```zena
let call = <scoped T>(make: () => T): T => make();   // derives from `make`
```

`TaskGroup.spawn` is the case that needed it: it returns the future its
callback produced, at whatever `T` the callback's result has.

This does reintroduce a weak form of lifetime reasoning. Pure second-class-ness
says a borrow never outlives the frame that made it; elision relaxes that to "a
borrow may travel out one frame, to the caller that supplied its source". That
is far less than full lifetimes — no lifetime variables, no variance, no
`outlives` constraints, no annotations in the common case — but it is not
nothing.

#### Borrow provenance

_Status: proposed. Nothing in this section is implemented; the holes it
describes are open today._

The derivation rule above says which borrow a returned borrow is understood
to come from. It does not check that the body agrees, and the caller does
not record what the result came from either. Three programs show the gap.
Each compiles without a diagnostic, and the comments say what happens when
they run (a log of dispose calls, read with a probe):

```zena
let same = (f: Borrow<File>): Borrow<File> => f;

// The signature has one borrow parameter, so the rule is satisfied. The
// body returns a borrow of a local owner instead. `f` is released at the
// callee's exit, and the caller reads a released file.
let local = (p: Borrow<File>): Borrow<File> => {
  let f = new File('x');
  return same(f);
};

// Returned directly, the local is not released at all: `return f` counts
// as an unclassified escape, and implicit drop leaves it alone. A leak.
let localDirect = (p: Borrow<File>): Borrow<File> => {
  let f = new File('x');
  return f;
};

// In the caller, moving the source ends the resource. The borrow derived
// from it a line earlier is still usable, and reads the released file.
let f = new File('a');
let n = same(f);
consume(f);
n.name;
```

A fourth shape is the block value: `let n = if (c) { let f = new File('a');
same(f) } else { … }` binds a borrow of an owner the block just released.
And a fifth arrives with `var` owner fields (§"Affine fields"): a store
into `h.current` releases the value a `let n = h.current` still borrows.

What all five have in common is that the checker knows a borrow is
second-class without knowing what it is a borrow _of_. The fix is to
record that: every second-class value (a `Borrow<R>`, and a `Scoped<T>`,
which is bounded the same way) carries a set of **roots**, the owners
whose extent bounds it. That set is computed from the expression:

| expression                            | roots                                                                                                                 |
| ------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| a borrow or scoped parameter          | the parameter itself                                                                                                  |
| `this`                                | the receiver                                                                                                          |
| an `Own` binding, read as a borrow    | that binding                                                                                                          |
| a local borrow or scoped binding      | the roots recorded when it was bound (a `var`: the union over its assignments)                                        |
| `e.field`, `e[i]`, `e?.field`         | the roots of `e`, with the path appended                                                                              |
| a call                                | the union of the roots of every borrow or scoped argument, and of the receiver when the callee is a resource's method |
| `if`, `match`, `??`, a value block    | the union over the arms                                                                                               |
| `await e`                             | the roots of `e`                                                                                                      |
| `new R(…)`, a call returning `Own<R>` | a temporary: an owner whose extent is the enclosing statement                                                         |

Each root has an extent: the whole body for a parameter or the receiver,
the declaring block for a local owner (ending early on a path where it
is moved), the statement for a temporary. A second-class value is valid
inside the intersection of its roots' extents. Three rules enforce that:

1. **A second-class value does not leave the block a root is declared
   in.** Leaving means being the block's value, being assigned to a
   `var` declared outside that block, being returned or yielded. A
   binding in the same block as the expression is always fine, so
   `let n = same(f)` costs nothing; the arm of the `if` above is the
   error, reported where the value crosses the block. A value rooted at
   a temporary may not be bound at all: `same(new File('x'))` may be
   used in its statement and no further.
2. **Moving a root kills what derives from it.** The flow-graph move
   tracking already knows where `f` was moved on each path; a use of `n`
   past that point reports that `n` borrows from `f`, which was moved.
   A store into an owner field is a move of the old value, so it kills
   every value rooted at that path (`h.current` and anything below it)
   and nothing else. Since stores need an owner receiver
   (§"Affine fields"), a store through a method call is a move of the
   holder itself, which rule 2 already covers.
3. **A returned second-class value is rooted at parameters and the
   receiver only.** This is the derivation rule made real: the checker
   reads what the result derives from off the callee's body, and a
   local owner among the roots is the error. It also settles the
   two-borrow case without syntax. The callee is checked by its body,
   and the caller takes the result to derive from every borrow argument
   it passed, which is sound because the result is then bounded by the
   shortest of them.
   `pick(a, b)` yields a borrow that dies with whichever of `a` and `b`
   dies first. That is less precise than the truth when the body only
   ever returns `a`, and a `from` clause on the return type could say so
   later; nothing so far has needed it.

The rules are all local to one body and one flow graph, and the root
sets are small (nearly always one element). Generic bodies are checked
against a bare `Borrow<T>` the same way. A closure cannot capture a
borrow already, so roots never cross a closure boundary.

**The `var` owner field decision.** Rule 2 makes a direct store safe.
What it cannot see is a store performed by a callee through an alias:
in `use(h.current, h)`, if `use` may store into `h.current` through its
second parameter, its first parameter dangles inside `use`. That is the
aliasing problem exclusivity exists for, and Zena has no exclusivity.
The options are:

- **Stores need an owner receiver** (chosen for now, and what
  §"Affine fields" specifies). A callee holding a borrow cannot store,
  so the only writer is the one owner, and its stores are in view. The
  cost is that a method which turns a field over consumes `this` and
  hands it back, and the caller rebinds.
- **Stores through borrows, reads unbindable.** A read of a `var` owner
  field would be a temporary (statement extent), so it cannot be bound;
  a call receiving both it and a borrow of the holder is still the
  aliasing hole, so this needs either an argument rule or acceptance of
  the hole.
- **Stores through borrows, dynamic check.** Every method of a resource
  checks the lifecycle flag on entry and throws on `dropped`. Memory
  safety is already the runtime's; this turns a stale borrow into a
  thrown error rather than a silent use of a closed handle. The check
  is one field load per call, and the static rules become best effort.

The first is the rule (§"Affine fields"), and the runtime check is not
wanted: a released resource stays unreachable by construction. What
takes the ceremony away later is an exclusive borrow, spelled
`Lease<T>`.

**Leases: exclusive borrows.** A lease is temporary ownership: for its
extent the holder of the lease has every right the owner has except
releasing the value and moving it out, since either would leave the
owner holding nothing. Rust's `&mut T` is this, and its `mem::replace`
exists because "take the value out, leave another in its place" is the
one move a lease may make. Exclusivity is what makes the temporary
ownership sound. An ordinary `Borrow` is duplicable, so while a method
runs, another borrow of the same holder can point at the field value a
store releases; a lease is unique for its extent, which rules that out,
and a store through it releases the old value exactly as a store
through `Own<this>` does. Inside the method nothing changes: a read of
`this.current` is a borrow rooted at `this`, and a store into that path
kills it (rule 2). What changes is the caller's side. A consumed
receiver kills the caller's binding, and the method hands the value
back for the caller to rebind. A lease cannot outlive its extent, so
nothing is handed back: the caller's binding is frozen during the call
and usable again after it, which is what removes the `var` form of
§"Implicit drop".

In the universe table it sits beside `Scoped`: no duplication while
live, no outliving its extent, and no consumption obligation. `Scoped`
owns a frame that must be consumed; a lease owns nothing and lapses.
Handing it to another leasing receiver freezes it the way the owner is
frozen, and that sublease is the only duplication.

It is declared in the signature, since an interface or virtual call has
nothing else to go on — `replace(this: Lease<this>, next: Own<R>): void`
for a method, `h: Lease<Holder>` for a parameter — and the caller
enforces it with the provenance rules:

1. Taking one requires no live borrow rooted at the owner on any path,
   and an argument rooted at the same owner in the same call is an
   error: `h.f(h.current)` with `f` taking `this: Lease<this>`.
2. The call counts as a move of the owner's paths for rule 2: a borrow
   derived before it is dead after it, since the method may have
   released what it pointed at.
3. A module-level owner is reachable from every function, and a
   callee's exclusive call on it moves nothing the caller can see, so a
   borrow of a module-level owner may not be bound across a call.

This lands after provenance, as an addition: consuming receivers keep
working, and the two forms coexist.

**Naming the two borrows.** The languages with both kinds of temporary
access name them along two lines. Rust, Swift and Mojo call every
temporary access a borrow and mark the exclusive one by the mutation it
permits: `&mut`, `inout`, `mut`. SPARK reserves "borrow" for the
exclusive kind and calls the shared, read-only kind an observe; Austral
says read and write references. Dada, by Rust's own designer, says
`leased` for the exclusive kind and `shared` for the other, chosen
because `&mut` names the wrong property: what it guarantees is that no
other reference exists, and mutation is what that guarantee permits.
That guarantee is what the handle here has to name, and a lease names
it by itself. A lease is exclusive by nature, it runs for a term, and
at the end of the term the thing reverts to the owner without being
handed back. A `mut` modifier would name the permitted mutation instead
of the guarantee, and read as Rust. So the handles are `Own<T>`,
`Borrow<T>`, `Lease<T>`, `Scoped<T>` and `Unmanaged<T>`, five names and
no modifiers.

The pair `Borrow`/`Lease` is lopsided. `Lease` says on its face that it
is exclusive; `Borrow` does not say that it is shared and freely copied,
and the older English sense, like SPARK's, is the opposite, so its doc
line has to say it. A rename that makes both self-describing is
possible: `Share<T>` or `View<T>` for the copyable kind. `View`, like
Austral's and Mojo's "read", says read-only, which a borrow is not, and
`Share` reads as a stock certificate. Open question 10 keeps the
rename; it is not worth the churn while "borrow means shared" is what
Rust and Swift readers expect and every signature in the stdlib and the
tests says `Borrow`.

#### Borrows and suspension

An `async` or `gen` function's frame is a heap object that outlives the call,
so rule 3 already forbids a borrow reaching one. The precise rule is about
liveness rather than storage, because a borrow spilled into a frame and never
read again is harmless, while a borrow _read after_ a suspension is not — the
owner's scope may have ended and released the resource in between:

> **A `Borrow<T>` may not be live across a suspension point.**

That lands differently on the two constructs, because their ramps differ:

- **A generator may not take a borrow parameter at all.** Its ramp is lazy: it
  allocates the frame, spills the arguments and returns the `Iterator<T>`
  without running any body code. Every use of a borrow parameter therefore
  happens after the caller has taken the iterator, so there is no prefix in
  which the borrow is safe.
- **An async function may use a borrow parameter up to its first `await`.** Its
  ramp is _eager_: the body runs synchronously until the first suspension, and
  that prefix executes inside the caller's dynamic extent, where the owner is
  provably still alive.

Enforcement is on the checker flow graph. `await` and `yield` record a
`FlowSuspend` node; each read of a second-class binding in a suspending body
is collected and decided when the body's graph is complete (loop back edges
included): a suspension on any backward path from the read to the binding's
declaration — a parameter's extent begins at the body start — is the error,
and an assignment to the binding ends a path cleanly, exactly as in move
checking. The generator parameter ban is a flat signature check. The split
pass separately computes which values are live across suspensions to decide
frame fields; wiring that in as a cross-check remains open.

**Awaiting the call is not by itself sufficient.** `await read(file)` looks safe
— the caller suspends until the callee finishes, so the borrow's extent appears
to nest inside the owner's — but `let fut = read(file);` without awaiting hands
the caller a heap value that owns the borrow, and nothing stops it outliving
`file`.

#### Lifting the restriction: borrow-derived futures and iterators

The mechanism is **second-class-ness, not affineness**. `Own<Future<T>>` does
not help: owns are first-class and may be returned, stored in a field or moved
into a container, so an owned future still escapes the borrow's extent. What is
needed is that the future cannot outlive the borrow's extent.

§"Derived borrows" already provides it. A function with exactly one borrow
parameter may return a value derived from it, with extent equal to the caller's
borrow scope, and "a borrow of a place reachable from a borrowed value derives
from that value". A `Future` or `Iterator` holding a borrow _is_ a value
reachable from a borrowed value, so it inherits second-class-ness by the
existing rule:

```zena
async function read(f: Borrow<File>): Future<String>     // future derives from f

function lines(f: Borrow<File>): Iterator<String> {      // iterator derives from f
  return lineGen(f);
}

for (let line in lines(file)) { … }   // legal: the loop is inside f's extent
```

This is Rust's `impl Future + 'a` without the lifetime variable. It also
supplies most of the cancellation guarantee for free: a future that cannot
escape is dropped at the end of the borrow's extent, _before_ the owner's scope
ends, so the nesting is enforced structurally rather than by a cancellation
protocol. The residual is narrower than "settle cancellation first" — it is
whatever paths abandon a frame other than by scope exit (open question 4).

##### `Scoped<T>`: the fourth corner

Leaving the restriction implicit is not acceptable: if `Future<String>` is
escapable or not depending on whether the callee happened to take a borrow, a
reader cannot tell from the signature, and `let fut = read(file)` has no way to
carry the restriction to the checker.

**`Borrow<Future<String>>` is the wrong spelling**, on two counts. Nothing else
owns that future — it was created by the callee, while `Borrow<T>` means
temporary access to something another party owns. And a borrow _never releases_
what it points at, whereas a borrow-derived future must be dropped: releasing
its frame at the end of the extent is exactly what makes the nesting argument
work.

The reason no good spelling existed is that the universe table has four corners
and only three were named. A borrow-derived future or iterator owns a frame — so
it cannot be duplicated and must be dropped — _and_ cannot outlive its extent:

|              | Duplicate? | Outlive its extent? | Released?               |                        |
| ------------ | ---------- | ------------------- | ----------------------- | ---------------------- |
| Unrestricted | yes        | —                   | never                   | ordinary values        |
| `Own<R>`     | **no**     | —                   | at scope exit           | affine                 |
| `Borrow<R>`  | yes        | **no**              | never                   | second-class           |
| `Scoped<T>`  | **no**     | **no**              | by required consumption | a borrow-derived frame |

`Scoped<T>` is returnable for the same reason `Borrow<T>` is: returning is a
move, and the derivation rule keeps the result inside the caller's borrow scope,
which is the extent it already belonged to. See §Handles.

So the signature is spelled:

```zena
async function read(f: Borrow<File>): Scoped<Future<String>>
```

Like the handles, `Scoped<T>` is a `distinct type` alias — erased, carrying
permissions rather than data — and gets the same one-directional coercion as
`Own<R>` → `Borrow<R>`: a first-class `Future<T>` is usable where a
`Scoped<Future<T>>` is expected, since dropping capability is safe, but never
the reverse.

**Naming risk.** `Borrow<R>` is also scoped — it occupies the other
no-escape corner — so `Scoped<T>` names the _axis_ rather than the corner it
occupies, and a reader may reasonably ask why `Borrow` is not spelled `Scoped`.
The two are genuinely different (one borrows another party's resource, one owns
a frame), but this should be renamed before `zena:ownership` has clients if it
reads badly.

##### Combinators: scopedness derives, and generics opt in

Naming the corner is not by itself enough to make `Future.all` work. Passing
`Scoped<Future<String>>` values means putting scoped values into an `Array`,
and storing a second-class value in a container is what escape _means_. Two
rules close it, both mirroring machinery this document already has:

**Scopedness derives structurally**, exactly as affineness does. Affine is
"`Own<R>`, and types containing one"; scoped is "`Scoped<T>`, and types
containing one". So `Array<Scoped<Future<T>>>` is itself scoped, with no
annotation — which makes storing a scoped value in it harmless, because the
container cannot escape either. This is the standard second-class relaxation:
second-class values may be stored in second-class structures. When such a
container may exist at all — the container's lifetime against its elements'
extents — is §"Scoped containers and extent nesting".

**The combinator opts in**, exactly as containers opt into affine elements:

```zena
Future.all<scoped T>(futures: Array<T>): Future<Array<T>>
```

With `T = Scoped<Future<String>>`, `Array<T>` derives scoped and the returned
`Future<Array<T>>` derives scoped, so neither needs an annotation.

##### The two axes, side by side

The universes vary along two independent axes — duplication and extent —
but the type-parameter opt-in does not need one modifier per axis. A body
checked at the strictest discipline the lattice contains — each `T` value
consumed exactly once per path, and never allowed to outlive its extent —
is sound for **every** universe: an unrestricted or borrowed argument is
simply used once, an owned argument is moved once, a scoped argument is
consumed as its rules require. So a single modifier, `scoped T`, admits
the whole lattice, and the body pays the fourth corner's discipline
whatever actually arrives. `Foo<affine scoped T>` does not exist.

What the fold costs is drop-style helpers: exactly-once forbids a body
that deliberately does nothing with a `T` so implicit drop releases it
(`discard<affine T>(x: T) => {}`). Dropping is meaningless for scoped
values — there is no release glue — so admitting them forces
exactly-once. If a generic drop-style helper is ever needed, an
at-most-once variant admitting only droppable universes can be added
then; until a program wants one, the second modifier stays out of the
language.

Costs, so this does not read as free:

- **Vocabulary growth.** A fourth type constructor and a type-parameter
  modifier, in a design that had settled on three handles and one
  modifier.
- **Every combinator that should accept scoped values needs `<scoped T>`** —
  `Future.all`, and the iterator adapters `map`/`filter`/`take`. One modifier
  each, but it is a real audit.
- **Two borrow parameters** hit the ambiguity in §"Derived borrows" — the same
  decision, not a new one.
- **The rule must survive the split pass**, since the future or iterator _is_
  the frame: "derives from a borrow" has to propagate into frame typing.

Ship the liveness rule first; this relaxation is the natural follow-on.

##### Required consumption

The universe table lists "released at scope exit" for scoped values. For
futures that release cannot be implemented. An async frame is eager and
is referenced by the executor's queues, so code running at scope exit
cannot end it; the most it can do is request cancellation, which the
frame observes one queue turn later — after the borrow's owner scope has
ended, so a finalizer in the unwinding frame could read a released
resource.

The rule is therefore stricter than release-on-exit:

> **A `Scoped<T>` must be consumed exactly once on every path.** A
> scoped future is consumed by `await`, or by a move — a return under
> the derivation rule, or an argument to a `scoped` parameter. A scoped
> iterator is consumed by `for`/`in`.

Consuming a scoped future with `await` suspends the enclosing scope
until the frame settles, so the frame ends inside the borrow's extent. A
`for`/`in` loop disposes a generator frame on every exit path, `break`
included (generator disposal, cancellation.md), so driving a scoped
iterator ends its frame inside the extent too. The checker enforces the
rule with the same every-path analysis that decides field move-out.

The two populations do not need the rule equally. An abandoned scoped
future is the danger the rule exists for: the executor's queues
reference the frame, so it runs again later, possibly after the
borrow's owner scope has ended. An abandoned scoped iterator is inert:
a generator's ramp is lazy, so an undriven frame has run no body code,
nothing else references it, and the borrow inside is never read —
dropping one leaks at most what dropping a first-class generator
already leaks. The rule covers both because "a scoped value is
consumed exactly once" stays one sentence, a `scoped T` body must
assume the future case anyway, and an adapter chain nothing drives is
a bug worth reporting. If the uniformity costs more friction than it
buys, relaxing monomorphic scoped iterators to droppable is a
contained change.

One gap remains: an exception raised between creating a scoped future
and awaiting it unwinds the caller while the frame still holds the
borrow. This is open question 4 restricted to one window, and the window
is small — the creation and the `await` are usually adjacent. The
recorded fix is drop-triggered cancellation (§"Dropped scoped
futures"), whose glue runs synchronously and so fits an unwind path.

##### Dropped scoped futures

A recorded direction, not adopted: the must-consume rule stands until
the pieces below exist. Dropping a scoped future would cancel and
detach its frame, which relaxes required consumption to ordinary
affine dropping and closes open question 4's exception window with
the same glue.

Cancellation alone does not work: `FutureClaim` shows the shape — its
dispose releases a claim and the scope cancels one queue turn later —
and for a borrow-holding frame that turn is too late, because the
cancellation unwind (finalizers, user code) runs after the owner's
scope released the resource. The sound form is **cancel plus
synchronous detach**: at the abandonment site, cancel the frame's
scope, unhook the frame from the waiter list it is parked on so no
settle ever resumes it, and release the frame's own live resources
through the per-state drop table — the statically known set of `Own`
locals live at each suspension point — without executing any code in
the frame. A detached frame's `finally` blocks do not run; anything
expressed as a `Disposable` is covered by the table, bare side-effect
cleanup is not, the same contract abandoned generators already have.

The abandonment sites are static — they are exactly where the
must-consume analysis reports its error today — so the glue is
synthesized directly, with a runtime helper rooted the way implicit
drop roots `:dispose`. No `Disposable` conformance on futures, and no
method on `Scoped<T>`, which erases and could not carry one.

Chains cascade through the drop table, not the scope tree. `sink(fut)`
creates `sink`'s scope and `fut`'s scope as siblings under the
caller's current scope, so cancelling one does not reach the other —
but the per-state table for `sink`'s parked state lists `fut` among
its live scoped values, and dropping a scoped-future entry recurses:
cancel its scope, detach its frame, apply its table. The scope object
still earns its place for side work the frame spawned under itself
and for the cooperative raise when the frame is mid-run rather than
parked.

Two pieces are open. The per-state drop table is the machinery open
question 4 already names, and the split pass does not emit it. And
the carrier is unsettled: the drop glue needs the scope and a
back-pointer to the producing frame, which the deliberately minimal
`Future<T>` does not hold. One candidate is a
`DetachableFuture<T> extends Future<T>` holding both, minted only by
`Scoped`-declaring ramps — ordinary futures pay nothing, the glue
`ref.test`s for it, and a coerced first-class future fails the test
and drops as a no-op, which is sound because its frame holds no
borrows. Whether a subclass is the right shape, or the scope and
frame belong in the frame-future unification async-runtime-shape.md
plans, is not decided.

**Creation.** An async body whose signature declares `Scoped<Future<T>>`
under the single-borrow-parameter rule creates one, as does a `gen` body
declaring `Scoped<Iterator<T>>`. The coercion `Future<T>` →
`Scoped<Future<T>>` stays as specified: weakening a first-class future
to scoped is safe, and lets it flow into scoped-accepting code. A cast
to or from `Scoped` is rejected outside `zena:ownership`, with the other
handles.

**What the annotation allows.** Inside a `Scoped`-returning async body,
a borrow parameter may be live across `await`: the frame's only
first-class escape is the returned future, and the scoped rules keep
that inside the borrow's extent. A generator may take restricted borrow
parameters when its return type is `Scoped<Iterator<T>>`, because the
caller can only drive the iterator inside the extent. These two
relaxations replace the flat bans in §"Borrows and suspension" for the
annotated signatures.

**Enforcement.** The storage bans — no field, element, record member, or
closure capture — are the type-level checks `Borrow<R>` has, applied to
the scoped population, and they see through unions and distinct
aliases, so `Scoped<F> | null` and `type Sneak = Scoped<F>` are not
loopholes. Consumption tracking is move checking with a must-consume
verdict; a scoped parameter is a consume candidate for its whole body,
since a callee that drops one abandons a live frame. Lowering changes
in one place: `Scoped` is a generic `distinct type` alias, so `await`
and `for`/`in` unwrap it through `typeArguments`, as with the handles.

**Scopedness propagates through `await`.** Awaiting a scoped future
parks the awaiting frame on it until it settles, so the two frames
chain: storing the awaiting frame's own future stores the chain, borrow
and all. An async body that awaits a scoped value rooted in one of its
parameters — the parameter itself, or a scoped local whose initializer
mentions one — must therefore declare a `Scoped` return; with a
first-class return, the caller could store the future past the
parameter's extent and the parked chain would resume after the owner
released. A chain rooted in the body's own local owner needs no
annotation: the owner's scope contains the await. The derivation test
is conservative — mentioning a parameter-rooted second-class binding in
the operand or a scoped initializer counts — and a false positive only
demands a `Scoped` return that is then legal.

Staging: the type and the consumption rule first (checker only); the
suspension relaxations second; `scoped T` and the combinator audit
(`Future.all`, the iterator adapters) third.

##### Scoped type arguments

The type and its consumption rule are implemented; what remains is
letting generic code handle scoped values. Three pieces, in dependency
order: the default for a bare type parameter tightens, the `scoped T`
modifier opts a body in, and containers of scoped values get a rule
for when they may exist.

**A bare type parameter rejects second-class arguments.** Binding
`T := Scoped<Future<i32>>` (or a restricted `Borrow<R>`) at a call
site is an error today only for containers; a plain generic function
accepts it and its body may store, capture, or return the value — the
`box(fut)` escape both `@missing-error` markers record. The check is
at the binding site, where the argument's type is concrete: a type
argument that contains a second-class type requires the parameter to
be declared `scoped T`. This lands first; until it does, `scoped T`
gates nothing.

**The `scoped T` modifier.** `scoped` becomes a contextual modifier in
type-parameter lists — `<scoped T>`, composing with bounds as
`<scoped T extends Disposable>` — and it is the only one: it admits
every universe, `Own<R>` included, and the body is checked at the
fourth corner's discipline, the strictest the lattice contains (§"The
two axes, side by side"). Every type mentioning `T` is second-class in
the body — no field, element, or capture; returns under the derivation
rule, with `scoped T` parameters counting as sources — and `T` values
are consumed exactly once per path. A first-class instantiation is
unaffected by any of this — the body gave up what the argument never
needed — which is why a caller with ordinary futures calls the same
`Future.all` with `T := Future<i32>` and an ordinary, storable
`Array<T>`.

The modifier applies to class type parameters the same way:
`class Channel<scoped T>` declares that the class's methods and
`T`-typed fields follow the discipline, and an instantiation whose
argument is restricted derives the restriction structurally — the
containment walk the storage bans already use. Fields typed in `T`
are legal inside such a class; they are the container's substance,
and the instantiated container type is what carries the restriction
out (§"Scoped containers and extent nesting").

What the checker enforces for that half:

- **Fields.** A field may hold a `scoped T` bare, as `WithDefault<T>`,
  or as the argument of another class's `scoped` parameter
  (`Future<T>`). Inside an unrestricted container (`Array<T>`) it is
  rejected, since an index read would copy it. `T | null` needs `T`
  constrained to references (types.md §"Unbounded Type Parameters in
  Unions"), which an owner does not satisfy.
- **Instances.** A `Channel<Own<R>>` moves like the owner it holds
  (`typeCarriesOwner` looks into a `scoped` parameter's argument), and a
  `Channel<Borrow<R>>` is second-class, as any container of a borrow is.
- **Takes.** Moving a `T` field's value out (returning it, binding it,
  passing it on) is a take, the rule #563 gave owner fields: the field
  must be a `var` that can be empty, nullable or `WithDefault<T>`, and
  the move leaves it empty, through `as T` too. Codegen
  stores the null only where the specialization's `T` may be
  restricted, so at a first-class `T` the read is a copy. An
  `Unmanaged<R>` is first-class there, as the checker treats it.
- **Stores.** A store into a `T` field that still holds a value
  releases the old value where `T` owns it, overwrites it at a borrow
  or an unmanaged value, and throws at a `Scoped<T>`, which must be
  consumed (owner-futures.md, "Replacing a value"). Each handle has a
  specialization of its own (owner-futures.md §"Specialization"), so
  the body knows which it is.
- **Returns.** A method returning its class's `T` counts `this` as the
  source the value derives from.
- **`isFirstClass<T>()`** (the `is_first_class` intrinsic) is a constant
  in each specialization: false where a take would empty a slot, true
  elsewhere, so a body branches on what only one kind of instantiation
  needs and the other branch folds away. Both answers come from the same
  representation test, so they always agree. The checker reads the same test
  statically: the consequent of `if (isFirstClass<T>())`, and the
  alternate of `if (!isFirstClass<T>())`, are checked with `T`
  first-class, so a `T` may be copied and kept in any container there.
  The `T` values held at the branch's entry count as consumed on its
  path without being moved, so a branch that returns only sometimes
  falls through to code that may still use them
  (`FlowMove.consumesOnly`). `TypeParameterType.firstClassDepth` marks
  the branch, and `isRestrictedParam` reads it.
- **First-class-only fields.** A field that keeps `T` only in a
  container that copies it, such as a stream's `FixedArray<T> | null`
  bulk buffer, may be declared if it is nullable, so it starts empty,
  and is read or written only inside such a branch. A restricted
  specialization therefore never fills it. At a first-class
  instantiation (`Stream<u8>`) it is an ordinary field.

- **Release.** An instance at an owner that nothing consumes is released
  where it is dropped, as an owner is, through the class's `[release]`.
  A class that declares none and holds `T` in its own fields gets one
  synthesized: it releases what each such field owns, `releaseOwned`
  style, last field first, recursing into a nested `scoped` instance or
  a tuple. `Future` declares its own, which defers the release to the
  settle (owner-futures.md, "Releasing what nobody took"). Only an
  owner's drop calls it, and each handle has a specialization of its
  own, so the `[release]` of an `Unmanaged<R>` instantiation would
  release nothing anyway. A subclass that adds `T` fields under an
  inherited `[release]` is rejected for now, since that release does
  not know them and an override has no way to release a `T`.

A store into a `T` field that still holds a value is left to release
glue (owner-futures.md): today the old value is not released.

Alternatives considered for the spelling: keeping two modifiers with
`<affine scoped T>` as their composition (the fold above removes the
need); a new discipline-named word such as `once T` (a second keyword
for the same single discipline); a sigil such as `<*T>` (every other
marker in this design is a word — `resource`, `using`, `scoped` — and
a sigil would be the one thing a reader cannot search for).

##### Scoped containers and extent nesting

Storing a scoped value in a container raises the two questions this
section exists to answer: what makes the container's lifetime valid at
the store, and what restricts the container afterward.

Afterward is the structural half, and it is not a state change. A
container type that contains a scoped type — `Array<Scoped<F>>`,
`(Scoped<F>, i32)`, `Scoped<F> | null` — is itself scoped, decided by
the containment walk the storage bans already use. The restriction
attaches at the container's creation, before anything is stored: a
scoped container may not be stored in the heap, captured, or returned
outside the derivation rule, and it must be consumed exactly once —
moving it into a `scoped T` parameter is its consumption, and the
moves that filled it consumed the elements. Linearity composes; there
is no point at which a store "infects" a previously unrestricted
container, because the type carried the restriction from `new`.

Validity at the store is the extent half: the container must not
outlive any element stored in it. The checker has no lifetime
variables, so the question is answered by **roots**, which it already
tracks: every second-class value derives from a parameter (extent: the
caller's scope, wider than the whole body) or from a local owner
binding (extent: that binding's block). The store is sound when the
container's own extent — the scope of its binding — is enclosed by the
root's scope. Rather than compare arbitrary scopes, v1 admits the two
shapes where the comparison is decided by construction:

- **Inside a `scoped T` body, containers over `T` are unrestricted in
  where they are declared.** Every `T` value in the body roots in a
  parameter, whose extent encloses the whole body, so any local
  container nests inside it. `Future.all`'s body builds its result
  array wherever it likes.
- **Outside, a scoped-element container exists only as a temporary**:
  an array or tuple literal flowing directly into a `scoped T`
  parameter — `Future.all([read(a), read(b)])`. A temporary's extent
  is the expression itself, enclosed by the extent of everything live
  in it, so no comparison is needed. Binding one (`let arr = [fut1,
fut2]`) is an error naming the call-site-literal form.

The general rule — a named scoped container is legal when its
declaration scope is enclosed by every stored element's root scope —
needs only scope nesting, not lifetime inference, and is recorded as
the relaxation to add when a real program needs a named or
incrementally built scoped container. Until then the error message
carries the workaround.

##### Combinator audit

The design sketch here was one modifier on `Future.all` itself, and
two facts change that. The first is the return type: an all-combinator
that admits scoped inputs awaits them, so its result carries the
values (`Awaited<T>`), and its body awaits parameter-rooted scoped
values, so its own future must be scoped — while a first-class
instantiation must keep returning an ordinary future, or every
existing caller would have to consume a scoped result. The return type
therefore depends on the instantiation, which is what the
`ScopedFrom<T, R>` operator expresses: `Scoped<R>` when `T` carries a
second-class type, and `R` otherwise. In a `scoped T` body the checker
treats the still-open operator as `Scoped<R>` — the discipline the
body pays anyway — and substitution collapses it once `T` closes.

```zena
static async allSettled<scoped T>(
    futures: Array<T>): ScopedFrom<T, Future<Array<Result<Awaited<T>, Error>>>>
```

The second fact is which combinators may admit scoped inputs at all.
`all` settles on the first failure while the other inputs keep
running; `race` and `any` settle on the first outcome and abandon the
rest by design. For a scoped input, an abandoned frame is the hazard
§"Required consumption" exists for: it stays parked in the executor
holding a borrow into an owner whose scope has exited. So only a
combinator that awaits every input to settlement may take `scoped T`,
and that is `allSettled`'s shape — each input awaited inside a `try`,
so a failure is recorded and the loop continues. An `all`-style result
over scoped inputs is a wrapper over that loop, throwing the first
`Err` after every input has settled. `all`, `race` and `any` stay
first-class-only until drop-triggered cancellation (§"Dropped scoped
futures") can detach an abandoned input safely. The storage ban
enforces half of this on its own — `all`'s body stores the inputs in
an `AllState` object, which a scoped `T` rejects — but a hand-written
loop that awaits without a `try` throws past the remaining inputs and
the checker cannot see that; it is open question 4's exception window,
and the await-everything loop is the only sound idiom.

`Awaited` participates: awaiting is a scoped future's consumption, so
`Awaited<Scoped<Future<U>>>` is `U`, and the symbolic `Awaited<T>` is
first-class whatever `T` is — a future's payload cannot be
second-class, since `Future<second-class>` is itself a storage error.

The iterator adapters (`map`, `filter`, `take`, in `zena:core`) need no
containers and no `scoped T` either: each is a generator taking one
concrete `Scoped<Iterator<T>>` — the single derivation source; the
element type stays an ordinary parameter — and returning a
`Scoped<Iterator<U>>`, the shape the suspension relaxations already
compile. The discipline shaped one detail: every path out of an
adapter must consume its input, so `take` always enters its loop, and
`take(it, 0)` pulls one element before the frame is disposed.

The direction for the standard library is to annotate every type
parameter as `scoped` wherever the implementation already passes the
stricter body check, so restricted instantiations work without a
parallel API. Functions and consuming methods mostly qualify as-is.
Full collections do not yet: an API that copies an element out while
the collection keeps it — `Array.get`, iteration that leaves elements
in place — duplicates a `T` the discipline says is consumed once, so a
collection serving restricted elements can offer only its moving
subset (`pop`, `take`, draining iteration). Drop shapes fail it too:
`HashMap.[]=` never consumes the key on the already-present path.
Gating methods per instantiation ("`get` exists when `T` is
unrestricted") is exactly the member-level `where` clause in
[equality.md](./equality.md#member-level-where-bounds), so the
collections audit waits on it.

All of it is implemented: the operator, the container shapes, scoped
and `ScopedFrom` returns on static async methods, and the stdlib
`Future.allSettled<scoped T>` itself. The stdlib half landed one reseed
after the checker half, because the checked-in bootstrap compiles
`zena:async` with its own checker — stdlib code may use a new checker
rule only after a reseed carries it, the same two-step that governs
new syntax.

#### Value types, containers, and slot references

Data-oriented layouts — a `MultiList` holding values struct-of-arrays, an
arena-backed buffer — raise a case the garbage collector cannot help with: a
"reference" to an element that is not itself a GC object, but whose backing
storage must outlive it.

Second-class borrows are the answer, and they are a better one than GC tracking
here. **An element reference is a borrow derived from the container**, per the
projection rule in §"Derived borrows", and its safety comes from the static
extent rather than from reachability: it cannot outlive the container because it
cannot escape the scope that borrowed the container. No tracing, no fat pointer,
no pinning. The alternative — making an element reference a GC reference to the
backing array plus an index — reintroduces exactly the per-element cost that a
struct-of-arrays layout exists to remove.

**Arenas are the same shape**, which is why §"Linear memory and FFI" recommends
the region rather than the pointer as the unit of ownership. An arena is never
freed per allocation; it is freed as a unit. So per-object ownership is the
wrong granularity: one `Own<Arena>`, N borrows into it, and every borrow is
statically dead before the arena drops. That is also why arena allocation is
fast — no per-object bookkeeping and no per-object drop.

Whether the container needs ownership at all depends on what backs it:

| Container                              | Ownership                               | Element references                 |
| -------------------------------------- | --------------------------------------- | ---------------------------------- |
| GC-backed (`MultiList` over GC arrays) | none needed                             | borrows derived from the container |
| Arena- or linear-memory-backed         | `Own<Arena>`, released by implicit drop | borrows derived from the container |

**The guarantee is the inverse of "keep alive while referenced".** A second-class
borrow cannot outlive its container; it does not extend the container's life.
Container lifetime is declared by a scope and references are forced to fit inside
it. Reachability semantics — keep the backing alive as long as anything points
at it — is refcounting or a GC-tracked fat reference, and costs per element what
this layout is trying to save.

**Open — a wrinkle in the identity rule below.** `Borrow<T> ≡ T` at unrestricted
instantiations is justified by "an unrestricted `T` has no owner to outlive". A
`MultiList` element breaks that: `Point` is unrestricted, but a reference to the
_slot_ very much has an owner to outlive. Two different things are being called a
borrow:

|                                                                               | Outlives the container?   | Second-class?                         |
| ----------------------------------------------------------------------------- | ------------------------- | ------------------------------------- |
| Reading an element **by value** (a copy)                                      | irrelevant — it is a copy | no; the identity rule holds           |
| A reference to the **slot** — mutate in place, or avoid copying a large value | must not                  | **yes**, whether or not `T` is affine |

So second-class-ness attaches to the _derivation_, not to whether `T` is affine
— which is what §"Derived borrows" already says, and what the identity rule
below contradicts for place references. Resolving it needs either a separate
spelling for a slot reference or a qualification on the identity rule.

#### `Borrow<T>` is the identity at unrestricted instantiations

Borrowing an unrestricted value is a no-op, so `Borrow<i32>` is `i32` and
`Borrow<String>` is `String`. The second-class restrictions exist to stop a
borrow outliving an owner; an unrestricted type has no owner to outlive, so at
those instantiations they do not apply.

This is what lets generic container APIs be written in borrow form once and read
unchanged at every existing instantiation:

```zena
operator [](key: K): Borrow<V>      // is exactly V for HashMap<String, i32>
```

Inside a generic body the restrictions _do_ apply, because the body is checked
against the worst case its bound permits.

### Disowning and adopting

`disown` and `adopt` move a resource between the affine regime and the
manually-managed one:

```zena
let raw: Unmanaged<Descriptor> = disown(f);   // f : Own<Descriptor>, consumed
// … alias it, store it in a field, put it in an ordinary Array …
let f2: Own<Descriptor> = adopt(raw);         // back under implicit drop
```

This is checked, not unsafe. Every resource carries an
`owned | disowned | moved | dropped` state flag:

- `disown(f)` requires `owned`, sets `disowned`, returns the same object typed
  `Unmanaged<T>`. It consumes its argument — otherwise an `Own` that will
  implicitly drop would coexist with an `Unmanaged` alias to the same handle.
- `adopt(r)` requires `disowned`. On `owned` (something else adopted it first)
  or `dropped` it **throws**. That is a programming error rather than an
  expected condition, so throwing is right; a `tryAdopt(): Result<Own<T>, …>`
  can be added if a caller wants the branch.

The flag is an ordinary private field on `Resource`, the root class every
resource class extends, read and written through symbol-keyed accessors on an
unexported interface — so no code outside `zena:ownership` can name them, and
in particular nothing else can move a resource between regimes. It has to live
on the object rather than the handle because the handles are erased — see
§"Where the runtime state lives".

Both functions are bounded — `disown<T extends Resource>` — so their domain is
exactly the classes that inherit the field. Moving between the two regimes is
only meaningful for something carrying a release obligation, so the bound also
says something true: an ordinary class under `Own<C>` has no disposal duty to
hand over. See §"`Resource` as a marker interface" for why this is a bound as
well as a supertype.

Two racing adopters therefore do not double-free — the loser gets a clear error.
What entering `Unmanaged<T>` gives up is **leak-freedom** and _compile-time_
detection of use-after-dispose, the latter degrading to a runtime error. Type
soundness and memory safety are unaffected.

`adopt` cannot retract aliases. Aliasability is the point of the disowned state,
so unlike [`Resource<C>`](#containers) — which requires exclusivity at
construction — the state flag is the only defence here.

Three uses:

- **The canonical ABI requires it.** An exported function returning WIT `own<T>`
  must hand the raw handle index to the host and stop tracking it; an imported
  one receives an index and must start. Those are `disown` and `adopt` on the
  handle table, so bindgen needs both regardless of whether users see them.
- **Resource-holding containers before generic containers support them.**
  `Unmanaged<T>` is unrestricted, so `new Array<Unmanaged<Conn>>()` works with no
  affine-generics machinery at all.
- **Release points that are not lexical**, including the WIT requirement that a
  `request-options` be dropped before its parent `request` — an ordering nothing
  static will check across a disown.

`using` composes directly, since `Unmanaged<T>` is `Disposable`:

```zena
using raw = disown(f);   // deterministic release at scope exit
```

<a id="using"></a>

### `using`

`using` gives deterministic release to any `Disposable`, and is the mechanism for
the non-affine population:

```zena
using file = openConfig(path);
// … use file …
// dispose() runs on every exit path, including exceptions
```

Semantics: reverse declaration order at scope exit; runs on normal exit, early
return, `break`/`continue`, and exception unwind — exactly what a
`try`/`finally` wrapping the rest of the block would do. It compiles to the
same protected region `finally` compiles to; there is no source-level rewrite,
so the AST a `using` produces is a `using`.

**`using` declares the binding itself** — there is no `let` or `var` in front
of the name. It could not declare a mutable one: the release targets the value
bound at the declaration, so a rebound name would release a stale value and
leak the new one. Every language with the construct lands in the same place —
C#'s using variable is read-only, Java's try-with-resources resource is
implicitly final, JavaScript's `using` binding cannot be assigned to. With no
mutability to choose, `let` would be a keyword that never varies, so both
`using let x = …` and `using var x = …` are rejected rather than accepted as
synonyms.

A binding is optional. `using _ = foo()` is a workaround for a syntax gap in
other languages and should not be inherited; `using` is a keyword, so a bare
expression form is unambiguous — a name followed by `=` or `:` binds, anything
else is the expression form:

```zena
using acquire(lock);        // scope-bound, nothing to name
using file = open(path);    // bound
```

It composes with refutable pattern conditions as a binding modifier. The `let`
is back here, and is not an inconsistency: in the statement form `using` IS the
declaration keyword, while here it modifies the `let`-condition the language
already has, which is what supplies the pattern.

```zena
if (using let Ok(file) = openConfig(path)) {
  file.readString();
}   // disposed here, on every exit path
```

Disposal is scoped to the branch, not the enclosing function, and if the pattern
does not match nothing was bound and nothing is disposed.

An `Own<R>` bound by `if (let …)` is already released by implicit drop at branch
exit, so `using` is redundant there. The construct earns its keep on ordinary
`Disposable` values.

#### Nullable operands

`using` accepts a `T | null` operand — the shape every fallible acquire
returns — by requiring `[Disposable.dispose]` of the non-null member and skipping
the release when the value is null at scope exit, the rule TC39's
`using` established. The skip is a runtime `ref.is_null` guard around
the one dispose in the shared finally region, and it also guards every
value carried in an abstract reference (`eqref`/`anyref`), which admits
null whatever the static type says. A statically null initializer is
rejected outright — a `using` that can never release anything is a
mistake, not a degenerate case.

#### Union operands

Same-handle unions normalize at union creation: `Own<A> | Own<B>` IS
`Own<A | B>` — the handles are erased, so the two spellings denote the
same values carrying the same single release obligation, and one
canonical form keeps release, drop candidacy and assignability
single-path. The union spelling is legal directly (`Own<A | B>`: the
members are named inside a handle, so the bare-mention rule admits
them), a narrower owner widens into the union owner, and `using` and
implicit drop both release one by testing each member class in turn
and dispatching to the dynamic member's `[Disposable.dispose]` — overridden
disposes still dispatch virtually inside each arm. A union of plain
`Disposable` classes releases the same way.

The restriction that remains is the honest one: handles of different
names never merge (`Own<A> | Borrow<B>` arms carry different
obligations, and such a union has no single release path), and a
`Borrow` union is second-class when ANY member restricts — `Borrow<A> |
Borrow<String>` normalizes to `Borrow<A | String>` and the `A` arm's
restriction survives the merge. The same distributivity is NOT sound
for nominal generics: `Future<i32> | Future<String>` are different
monomorphized structs with identity, and `Array` adds the covariant
mutable-container problem — so normalization is handle-only, not a
general algebra.

### Move checking

Each local of affine type has a state: `Unborrowed → SharedBorrow |
ExclusiveBorrowed | Moved`, with use-after-`Moved` a compile error and borrow
states scoped to the call expression.

The analysis is flow-sensitive: move state must merge at join points, and a move
inside a loop body is a use-after-move on the second iteration, which no single
AST walk can see. See [The checker flow graph](#the-checker-flow-graph).

#### The branch-join rule

At a join, the move state is the **meet**, and each predecessor edge carries
compensating drops to reach it. A resource live on one incoming edge and dead on
another is dropped on the edge where it is live, so it is uniformly dead at the
merge.

```
                  [ Entry: live = {f} ]
             ┌─────────────┴─────────────┐
             ▼                           ▼
      [ then: close(f) ]           [ else: no use ]
        f consumed                 f still live
             │                           │
             │                    « compiler drops f »
             └─────────────┬─────────────┘
                           ▼
                  [ Merge: live = {} ]
```

This buys away **runtime drop flags**: drop points are statically known, so code
size is predictable. Rust carries runtime drop flags precisely because it
declines this trade.

It costs two things, both deliberate.

**It rejects some sound programs.** Move on one arm, fall through, keep using:

```zena
let f = fs.open(path);
if (handOff) { pool.give(f); }   // moved here
f.read();                         // error: f was released at the end of `else`
```

The common conditional-handoff shape diverges — `if (x) { pool.give(f); return; }`
— so the moving branch never reaches the merge and `f` stays live. What is
rejected is the non-diverging form above, which is usually a bug. The checker
must retain _where_ the collapse happened, so the message reads "`f` was moved on
the `then` branch at line N and released at the end of the `else` branch", not
"`f` is not live".

**It changes release timing.** In the non-consuming branch the resource is
released at that branch's `}`, earlier than scope exit. If no later use exists,
no error fires and the resource simply closed sooner than lexical scoping would
suggest. This is observable when `dispose()` has effects, and belongs in the
language reference.

#### Where the join rule does not reach

- **Loops.** A forward walk accepts `while (c) { consume(f); }`, since `f` is
  live when the line is reached and only the back edge makes it wrong. Rule:
  compare the loop body's out-state to its in-state and **error** if a resource
  declared outside the loop was consumed without being reinitialized on every
  path to the back edge. Sound, one pass, no fixpoint.
- **`try`/`catch`/`finally`.** The state at a `catch` entry is the meet over
  every program point in the `try` body, since any call may throw. There is no
  syntactic edge to hang a compensating drop on, and "was `f` initialized when we
  unwound?" is genuinely dynamic. Either a runtime flag returns here, or the try
  region is split at each acquisition. **Open** — this is the one case where the
  no-drop-flags property does not hold.
- **Suspension.** After the generator split pass, locals live across a yield
  become frame fields, and a suspended frame may be dropped without being
  resumed. "Which owns are live in state _k_" is a per-state table, not a
  lexical list. Borrows have the mirror-image problem — see
  [Borrows and suspension](#borrows-and-suspension).

#### Landed: moves on the flow graph

Move checking for local bindings is implemented on the checker flow graph.
A move appends a flow node the same way an assignment does, at four sites:
an identifier argument handed to an `Own` parameter (which is also what
makes `disown` consume), an initializer or assignment whose target type is
an `Own` handle (rebinding, field stores, `using`), and an access that
reaches a `this: Own<this>` method through an owned binding. A use of an
owned binding walks backward over every path: a live move is the error, an
assignment to the binding revives it, and a moving branch that diverges
never reaches the join — the branch-join rule above, in detection form.
Compensating drops are still implicit drop's (O3). The loop rule is
implemented as specified: at loop exit, a move of a binding declared
outside the loop that is not reinitialized on every path to the back edge
is reported, with no fixpoint. Moves inside a `try` body feed the catch
entry, so a `catch` that uses a maybe-moved binding errors — the meet over
the body, conservatively.

The checker follows local bindings only. Not tracked: an `Own` reached
through a field or an aggregate ("types containing one" affine-ness is
future work) and a captured binding moved inside a closure. The runtime
lifecycle flag remains the guard on those routes —
`execution/ownership/lifecycle-flag.zena` reaches its double `disown`
through a field for exactly this reason. Super-initializer arguments are
checked against the superclass constructor's parameter types like any
other call, and an `Own` parameter there moves its argument; the
constructor prologue is checked in evaluation order (initializer list,
then super, then body) so the flow graph sees the move where it happens.

### Implicit drop

Inserting `dispose()` when an owned value leaves scope unmoved is what turns
affine (_at most_ once) into leak-free. Four parts:

**Landed: the scope-exit half, and the branch-join rule for `if`.** A
simple-`let` `Own<resource>` binding that nothing moves, captures or
escapes is released at its block's exit — normal completion,
`return`, `break`/`continue`, and unwind — through the same shared finally
region `using` compiles to, in reverse declaration order via the regions'
nesting. `Own<resource> | null` qualifies too, with the same null-skipping
guard as nullable `using` (except a binding initialized to literal null,
which can never hold anything to release). The checker decides per declaration (`exitOwnScope`; a use
position must be affirmatively classified as a borrow, so anything
unrecognized leaves the binding alone and leaks as before) and records the
verdict in `SemanticModel.scopeExitDrops`; lowering acquires a flagged
declaration's value as it acquires a `using`'s and opens the same
region over the rest of the block (`acquireScope`, `lowerScopeDrops`).

**`var` owner bindings.** A `var` holding an `Own<resource>` is released
too, and its stores release what they replace, so `h = h.replace(x)`
neither leaks nor releases twice:

```zena
var a = new File('a');
a = new File('b');        // releases 'a', then stores 'b'
consume(a);               // moves 'b' out: the binding is dead
a = new File('c');        // releases nothing; the binding is live again
                          // scope exit releases 'c'
```

A store into a live binding disposes the old value after the right-hand
side has run and before the store. A store into a dead binding — one a
move emptied — releases nothing and revives it; the flow graph already
says which of the two a store is, since a use after the move is the
error it reports. A `var` initialized to `null` (`var f: Own<File> |
null = null`) qualifies as well, filled by a later store.

What a `var` cannot have is one release region to the block's end,
because between a move and the store that revives the binding it holds
a value whoever took it will release: in `a = consume(a)`, an unwind
out of `consume` would find the old value still in the binding. So the
region is split at the statements. The checker records, per top-level
statement of the declaring block, whether the statement moved the
binding and whether the binding is live after it, and turns those into
intervals of statements over which the binding holds a value nothing
has moved. Each interval is its own release region, and the region's
finalizer releases whatever the binding holds at the exit — a store
inside the region only changes which value that is. A statement that
moves the binding sits outside every region; an interval closed before
one releases only on the exits that leave early (unwind, `return`,
`break`, `continue`), since on normal completion the value is still the
binding's, and the interval that reaches the block's end releases on
normal completion too. Lowering opens the regions in statement order,
splitting an interval where an enclosing region ends, and keeps the set
of bindings whose region is open so a nested statement list (a `using`
region's rest) opens no second one.

Regions must nest, and two kinds overlap here. In

```zena
var r = new File('a');
if (again) { r = new File('b'); }
let log = new File('log');   // released at the block's end
let moved = r;               // r's interval closes before this
consume(moved);
log.write('done');
```

`r`'s interval closes before `let moved = r`, while `log`'s region runs
from its declaration to the end of the block. So the interval closes
after `log`'s acquisition instead, `log`'s region opens over the rest of
the block, and the interval reopens inside it until the move. A
statement the interval covers declares bindings the statements after it
still read, and the region's protected part does not dominate them, so
an interval closed early carries what its statements declared out
through variables set on normal completion.

One thing stays as it is for `let`. A move inside a nested statement
— an `if` arm, a loop body — takes the whole statement out of the
regions, so an unwind from the other arm leaks the value (the same
paths §"Where the join rule does not reach" lists).

A block checked for its value is a scope of its own: an `if`
expression's arm, a `match` arm's body, and a `try`, `catch`, `cancel`
or `finally` block bracket their statements as a statement block does
(`checkIfBranchNode`, `checkMatchCaseBody`). So a `var` owner declared in
one gets release intervals, and every statement in one but a valued
tail goes through `checkStatement`, which releases an owner the
statement discards. Before #838 such a `var` was never released, and a
discard in one leaked.

The branch-join rule is implemented for `if`/`else` and for `match`: a
candidate moved on some arms and kept on others gets a compensating drop
at the end of each reachable arm that kept it — a plain call on that
edge, no region — recorded in `SemanticModel.edgeDrops` (an if's entries
name a side, a match's the case index) and decided when the enclosing
scope closes, where the capture and escape facts are complete. The
arm-end flow nodes recorded per `if` and per `match` are what let the
decision ask, per binding, on which arms a move lies; nesting composes
because an inner construct's compensation makes the binding definitely
dead at its own merge. A diverging arm needs no compensation, which is
what keeps the conditional-handoff shape working — in both constructs.

**Early exits.** A `let` or an owned parameter that some statement
moves gets no region to the block's end, so a `return`, `break` or
`continue` taken while it is still live reaches neither a join nor a
region that releases it:

```zena
function give(f: Own<File>, wanted: boolean): void {
  if (!wanted) {
    return;          // releases f
  }
  pool.give(f);
}
```

The checker records each such exit when the binding's scope closes
(`SemanticModel.exitDrops`): one the binding leaves behind (its scope is
inside what the exit leaves) with no move on the path to it. Lowering
releases the binding there, after a `return`'s value is computed and
before the exit runs any finalizer. A `var` needs none, since its
interval regions cover such an exit.

**Owned parameters release too.** A function's `Own<resource>`
parameter that the body never moves, captures or escapes is released
at function exit — the function received ownership, so the function
releases; this is the callee's half of a move, and what makes
`consume(r)` leak-free without the callee writing anything. The same
verdict machinery decides (a parameter is a candidate in the body's
own scope, branch-join compensation included), and lowering wraps the
whole body in the shared finally regions, first parameter outermost so
release order is the reverse of declaration. An expression body is
spelled as a one-statement list first — a `return` when the function
produces a value, so the value computes inside the region, before the
release; a body that returns the parameter itself is a use the
classifier does not affirm, so ownership flows out unreleased, to the
caller. Excluded: constructors (their owned parameters feed fields and
the super call, which are checked outside the body block) and `this.x`
field parameters.

**A consuming method's receiver releases too.** A method declaring
`this: Own<this>` was handed the owner, so a body that does not move
`this` on releases it at exit, exactly as it would an owned parameter
(#378). The scope builder gives a declared receiver a symbol of its own,
recorded on the receiver's annotation; nothing resolves `this` to it, so
it is invisible to everything but this bookkeeping. The checker registers
it as a candidate in the body's own scope, and the parameter verdict
decides: `this` handed to an owning sink, or the receiver of another
consuming call (its dispose included), is a move; `return this` and any
other use the classifier does not affirm leave it alone; an `if` or
`match` arm that kept it while another moved it gets the compensating
drop. The moves are on the flow graph, so a use of `this` after one is
the use-after-move error a binding gets. Lowering binds the symbol to
`this` and wraps the body in its region outermost, so it releases after
the parameters. A dispose is not a candidate: its exit is the release.

**Value-producing blocks release too.** A `using` or implicit-drop
binding in a `match` or `if` arm whose tail supplies the arm's value
scopes the rest of the block, tail included: the value computes inside
the release region and rides the region's result variable out through
the dispatch — the same carriage a valued `try`/`finally` uses — so
the release runs after the value is read and on every early exit and
unwind.

**Async bodies release too.** The release regions spill their state
into the frame and catch the cancel tag as well as the error tag, so an
owned local or parameter in an `async` body releases across
suspensions, on a failure surfacing at a resume point, on early
returns, and on cancellation — lifting the gate needed no lowering
work, only the checker's candidacy. Async expression bodies stay out
(their lowering completes the frame's future before the parameter
regions exist).

**Generator bodies release too**, now that disposal exists
(cancellation.md §"Abandonment and generator disposal"): a full run
releases at scope exit like any body, and a consumer that stops early
disposes the iterator, which cancels the frame at its suspended yield
and unwinds through the same regions. With that, the release story is
complete: every body form — blocks, value blocks, expression bodies,
async, generators — releases owned locals and parameters.
`execution/ownership/implicit-drop.zena`, `match-arm-drops.zena`,
`param-drops.zena`, `param-drops-expr.zena`, `value-block-release.zena`,
`async-implicit-drop.zena` and `gen-implicit-drop.zena` pin the
behavior; the release-timing note now lives in the language reference.

1. **Unwind paths.** Every scope holding a live resource needs cleanup on
   exception propagation. `finally` makes this expressible; it is still real
   codegen with code-size cost.
2. **Conditional moves** are handled by the branch-join rule above, with
   `try`/`catch` the open residue. The `owned | disowned | moved | dropped` flag
   remains, but for the non-affine population and for `adopt` — not for this.
3. **Child-before-parent ordering.** WIT requires a `request-options` obtained
   from a `request` to be dropped before its parent. Reverse-declaration order
   does not automatically satisfy relationships established by a call, so the
   wrapper must record its parent. **Open**: recorded, or inferred?
4. **Cancellation.** A resource live across a suspension point lives in the
   state-machine frame. If the task is cancelled and never resumed, something
   must still drop it. The generator split pass already computes the liveness
   this needs; the remaining work is a per-state drop table that the frame's
   `dispose()` walks for its current `$state`. **Open**: who calls it when a
   task is abandoned rather than cancelled?

<a id="affine-fields"></a>

### Affine fields

Storing an `Own<T>` in a field is one of the moves §Affine types lists, and
the universe table already places "types containing one" in the affine
universe. This section pins what that containment means for the class that
declares the field, for reads and writes of it, and for release. None of it
is enforced today: an `Own` field in a plain class is silently legal, the
object aliases freely, and the only guard on the loose obligation is the
runtime lifecycle flag.

**Containment is an obligation, so the container is a resource.** A class
value is a reference, and duplicating the reference does not duplicate the
field's obligation — the hazard is aliasing: two references to the object,
each positioned to move the field out, or one outliving the release. An
object's affineness is enforceable only if every reference to it is
governed, and that is exactly what resource-ness provides — and, per
§"Resource-ness and affineness are separate", it can only be provided at the
class, uniformly across every mention. So the rule:

> **A concrete field of affine type is legal only in a `resource class`.**

"Affine type" is decided by **containment, not spelling**: the check walks
every union member and pierces distinct aliases, so `Own<R> | String` and
`distinct type Token = Own<R>` are caught carrying an owner exactly as
`Own<R>` is. Detection being general is what keeps the rule independent of
how the formation rules for owner-containing types loosen later — a new way
to build such a type does not need a matching update here. Support is
narrower than detection, deliberately: the shapes reads and glue handle are
`Own<R>` and `Own<R> | null`, and a field carrying an owner in any other
shape is an error naming those, rather than a silently loose obligation. A
plain class declaring any owner-carrying field is an error that names the
fix. There is no affine-but-not-resource category for such a class: it has
something to release — the field — so resource-ness is the honest
description, and every piece of existing machinery applies transitively.
Construction yields `Own<C>`, mentions go through handles, implicit drop
and `using` release the object, and releasing the object releases its
fields (glue below).

**Borrow fields stay rejected, and that is forced rather than
provisional.** A field lives in the heap and outlives any extent, so a
borrow in one has outlived its lender — the second-class storage rule fires
on every field, resource class or not. The derived-borrow _object_ — a view
holding a borrow plus derived state, built by a function that maps one
borrow to another — is real, and it is the scoped-class future rather than
an exception here: scopedness derives structurally exactly as affineness
does, so a class containing second-class members would itself be
second-class, its constructor's result deriving its extent from its borrow
arguments the way a returned borrow derives from a borrow parameter today.
Nothing in this section forecloses that; it arrives with `scoped T`
(§"The two axes, side by side").

**Extent is transitive; no scope is declared.** An owner carries its extent
with it, so ownership forms a tree — field to object, object to whichever
handle holds it — and every path is grounded in a binding the release
machinery already covers: a local, a parameter, a frame slot of a suspended
body, or another resource's field. `disown` remains the deliberate exit into
the unmanaged regime. A module-level `Own` binding is legal and never
implicitly released: its extent is the whole program, and teardown has
nothing to run.

**Reads borrow; consuming methods move out.** A read of an affine field
(`r.file`, `this.file`) yields `Borrow<R>` — a read must not mint a second
owner. This is §"Derived borrows" field projection applied to the receiver.
Inside a consuming method (`this: Own<this>`, `[Disposable.dispose]`
above all) `this.file` keeps its owner type instead, so it can be moved
out — handed to an owning parameter, moved into a binding, or returned.
What the object is left holding decides the rule, because the object is
released afterwards: at the method's exit (§"Implicit drop"), by an
explicit dispose, or, in a dispose, by its own glue.

- A nullable `var` field is **taken**: the move stores null into it
  (`SemanticModel.fieldTakes`, lowered as a `struct.set` after the read),
  and the release glue skips a null field. Nothing goes on the flow
  graph, since the field afterwards just holds null: a take may happen
  on any path, a read after it is not a use after move, and a store
  fills the field again. The field must be `var`, because a take
  changes it.
- A non-null field has nothing to leave behind, so only a dispose, the
  object's last act, may move it out; in any other consuming method the
  move is an error that names the nullable `var` declaration. In a
  dispose, moves are tracked per field per path on the flow graph
  exactly as binding moves are: a second move or a read after one is
  the use-after-move error, and a field moved on some paths but held on
  others is an error outright, because the release glue is decided once
  for the whole method. The glue then skips every moved-out field —
  which is also how a dispose takes control of release order: move the
  fields into locals in the order wanted, and their scope-exit releases
  replace the glue's.

The glue reads each field when it runs, not at entry, since the body
may have taken or revived it.

**A `var` affine field takes a store as a move, and the store releases
what it replaces.** The target of `this.current = next` is the field's
declared `Own<R>` (or `Own<R> | null`), not the borrow a read of it
yields: `next` is moved into the field and dead afterwards, and a
borrow on the right-hand side is a type error. Before the new value
lands, the store disposes the old one (a null in a nullable field
releases nothing), so at any moment the field holds exactly one live
owner and the release glue at dispose only ever sees the current
value. A store into a field a dispose moved out on every path to the
store, its own right-hand side included, revives it: the field held
nothing, so the store releases nothing (`SemanticModel.revivingStores`),
and the path is live again on the flow graph, so the glue releases what
was stored. A store into a field moved out on only some paths is an
error, since it could not tell whether there is a value to release. A
taken field needs no revival: it holds null, which a store replaces
like any other value. `??=` on an owner field is refused too — the
conditional move it would perform is easier to reason about written as
an `if`.

**The receiver of the store must be an owner.** The store releases the
old value, and a borrow of that value may be alive somewhere the store
cannot see: a caller that handed out a borrow of the holder, or another
argument of the same call. Through a borrow of the holder nothing rules
that out, so `h.current = next` needs `h: Own<Holder>`, and inside a
method it needs `this: Own<this>` — a method that stores consumes the
receiver and, if the caller keeps using the holder, hands it back
(`replace(this: Own<this>, next: Own<R>): Own<this>`). An owner
receiver is exclusive: a caller that moved the holder in holds no
borrow of it, and the borrows of a local owner are in the checker's
view, which is what §"Borrow provenance" builds on. The caller keeps
the holder in a `var` and writes `h = h.replace(x)`: the move into the
call empties the binding and the store refills it, and §"Implicit drop"
says why that neither leaks nor releases twice. Relaxing to borrowed
receivers is a decision recorded under §"Borrow provenance".

**Release is glue after `[Disposable.dispose]`, and the dispose itself may
be implicit.** A class whose only release action is its fields writes no
dispose at all: the compiler synthesizes one whose whole body is the
field glue, which is what satisfies the resource contract — the fields
ARE the release action, so holding owners costs no ceremony. A written
dispose runs first, and the compiler appends releases for every affine
field it did not move out, in reverse declaration order — the same
compensation shape implicit drop applies to locals. A dispose that needs
a different order moves the fields out and releases them itself, and the
glue then has nothing left to do. The one case that still requires
writing something is a subclass with owner fields under an _inherited_
dispose: an override does not chain to the superclass's automatically,
so how the two compose is the subclass's decision, and the override
(possibly empty) is where it is written down.

**Records reject affine members; tuples become affine.** A record member
of affine type is an error: a record converts by adaptation, adaptation
copies, and a copy would duplicate the obligation — and there is no
dispose slot to hang glue on. This is the affine twin of the
second-class storage rule: borrows are rejected from structural types for
extent reasons, owns for duplication reasons.

A tuple may hold an owner (#495). A tuple type, boxed or inline, with an
element that carries an owner is affine itself (`isAffineTuple`;
`typeCarriesOwner` sees through tuple elements):

- A tuple literal moves its owner elements in (`recordArgumentMove` per
  element, spreads included).
- A binding of an affine tuple type is move-checked like an `Own<R>`
  binding, and an affine tuple sink (a parameter, a rebinding) moves its
  argument.
- Destructuring moves the tuple, through the declaration's own move
  of its initializer. `if let`, `while let` and `match` move the source
  before the branch (`moveDestructuredTuple`), so it is dead on the
  path where the pattern fails as well.
- An index read of an owner element borrows it (`tupleElementRead`). An
  element that is itself an affine tuple has no borrowed form, so an index
  read of one is an error.

The conversions between a tuple and its inline form, and the widening
between unions, happen at sites that move their source, so they never
leave two holders of one owner.

Release is the second half. A `let`, `var` or parameter of an affine tuple
type is a drop candidate like an `Own<R>` one (`ownedResourcesIn` collects
the resource classes to root), and so is each owner a `let` tuple pattern
binds (`registerDestructuredOwners`). In codegen every drop site takes a
`DropPlan` (control-flow.zena): a class owner disposes as before, and a
tuple reads its slots through the pattern reader, branches on the tag for a
union, and releases its owner elements last first, nested tuples
included. A declaration that releases several bindings gets one region per
binding, the first outermost.

A pattern's owner bindings are candidates of the branch they guard: the
checker opens an own scope around an `if let` or `while let` consequent and
a `match` arm's body (`registerPatternOwners`), so the release regions
wrap the branch, after any guard, and cover its early exits
(`lowerBranchStmt`, `lowerBranchValue`). A `match` arm whose record a core
returns as fields has no region to carry the fields, so it releases with
plain calls at its end (`emitPlainBranchDrops`). A call, `new` or `await`
whose result owns something, used as a statement, is released where it is
discarded (`releaseDiscardedOwner`, then `emitDrop` or `emitSlotsDrop` in
lowering), and the checker warns there (`DiscardedOwner`, a warning the
command line prints without `ZENA_WARN_UNNECESSARY_CASTS`). The
`await` case leaked until #830: `await app.listen(port);` left a server
running that nothing held, where the same statement on a synchronous
call closed it.

The pattern consumes its source, so an owner no name takes is released
where the pattern takes it (#772): the owners under `_`, or in a `case _`
arm, at the start of the arm, after its tests and guard; and the whole
source on the not-taken side of an `if let` or `while let`, which is
where a pattern that does not match leaves it (`emitTakenOwnerDrops`,
`emitNotTakenOwnerDrops`, `emitArmOwnerDrops`). Each reads the source's
slots, which the let-condition keeps for the purpose
(`LetCondBinds.ownerSource`), and releases through `emitSlotsDropExcept`,
which leaves out the paths a pattern bound to a name and the members the
pattern rules out.

**Generic fields are the other half, and defer to `scoped T`.**
`class Box<scoped T> { var value: T }` stays an ordinary class; the
_instantiation_ `Box<Own<File>>` is affine by "types containing one" and is
held from a provably exclusive source under `Resource<T>` (§Containers),
with glue derived per instantiation by monomorphization. A concrete field
needs the class-level rule because its affineness is unconditional; a
generic field earns it per instantiation. Whether `Resource<T>` and
`Own<T>` are one type spelled two ways is the open question §Containers
records, and nothing here forecloses it.

Implementation stages, in order: the field rule with reads-as-borrows and
dispose glue; consuming-method move-out with per-field path checking; then
`scoped T` and the container work, which waits on member-level `where`
bounds ([equality.md](./equality.md#member-level-where-bounds)).

### Affine type arguments

A generic body is checked once, before it knows what `T` will be, so it must be
checked against the worst case its bound permits. If `T` may be affine, the body
may not duplicate a `T`:

```zena
let duplicate = <T>(x: T): (T, T) => (x, x);
```

Sound for `T = i32`; for `T = Own<Descriptor>` it creates two owners of one
handle and two drops of it.

Type parameters are therefore **unrestricted by default**, and accepting
restricted arguments is opt-in per parameter. The opt-in is the single
`scoped T` modifier — it admits owned, borrowed, and scoped arguments
alike, with the body checked at the strictest discipline any of them
needs; §"The two axes, side by side" gives the fold and its one cost,
and §"Scoped type arguments" the modifier's rules. This section
originally specified a separate `affine T` for the duplication axis
alone (at most one move per path, drops allowed, storage allowed);
that variant is subsumed, and returns only if a program needs a
generic body that deliberately drops a `T` — exactly-once forbids
that, and it is the one shape the fold gives up:

```zena
class Pool<scoped T> { … }             // T may be owned, borrowed, or scoped
class Array<T> { … }                   // a restricted argument is rejected
let discard = <affine T>(x: T) => {};  // NOT in v1: needs at-most-once
```

Both halves are enforced where a generic is instantiated, explicitly or
by inference (`rejectSecondClassTypeArguments`,
`rejectSecondClassFunctionTypeArgs`): a borrowed or scoped argument is
rejected as second-class storage, and an owner, or an affine tuple, as
an argument the body may duplicate (#379). A class holds an owner in a
`T` field only under `scoped T` (§"Scoped type arguments"), which moves
the value out of the field with a take.

owner-futures.md applies the class half of `scoped T` to the async
containers and adds an `isFirstClass<T>()` branch for behavior only a
first-class instantiation has. It needs no at-most-once variant: the
drops `Future` seemed to need, of an abandoned future and of a lost
`tryComplete` race, belong to the use site, where an owner is released
and a must-consume value cannot be dropped.

The opt-in is **declared, not inferred**. Whole-program compilation would allow
inferring it from bodies, but then errors land inside stdlib bodies at call sites
the user did not write, a signature stops being the contract, and adding a second
move to a stdlib method silently breaks distant callers.

#### Cost in the stdlib

Across `result`, `option`, `box`, `sequence`, `iterator`, `iterable-utils`,
`growable-array`, `fixed-array`, `immutable-array`, `map` and `set`, exactly one
site moves a `T` twice:

```zena
// fixed-array.zena — array.new fills N slots from one value
new(length: i32, value: T) : super(__array_new(length, value));
```

Under `FixedArray<scoped T>` that constructor is unsound and must become
conditionally available, which is what member-level `where` bounds are for:

```zena
new(length: i32, value: T) where T extends Copyable : super(__array_new(length, value));
```

That mechanism is not specific to ownership — it is the member-level `where`
bound in [equality.md](./equality.md#member-level-where-bounds), planned as
part of Track A's bounds work.

The broader cost is a signature question rather than a body question: containers
hand out elements by value (`operator [](key): V`, `Iterator.next(): (true, T)`,
`map`'s callback), and for an affine element each of those is a move out of a
slot the container still owns. Those become `Borrow<V>`, and `Iterable<T>` needs
a borrowing iterator alongside the draining one so `contains`/`find`/`all` do
not consume the collection.

The stdlib opts in lazily, one class at a time, as real clients need it. Nothing
in `fs.open()` or WIT resource bindings needs any of it.

<a id="containers"></a>

### Containers

`Resource<C>` wraps a container `C` and makes it affine:

```zena
let a: Resource<Array<Foo>> = new Array<Foo>();   // OK — provably unaliased
let b: Resource<Array<Foo>> = existingArray;      // rejected — not provably exclusive
```

- Legal sources are a fresh allocation or an `Own<T>` moved in, both of which
  the affine layer can already prove, so with the restriction there are no prior
  aliases to retract.
- The wrapper is affine: assigning it moves, and dropping it releases the
  contents transitively.
- **Disposal is derived, not written.** Dropping a `Resource<Array<Own<File>>>`
  drops the array, which drops each element; the compiler generates that glue.
  Monomorphization makes it precise — `Array<Own<File>>` is already a distinct
  specialization, so glue is generated only for instantiations that contain
  affine elements. No `disposeAll()`, no resource-aware variant of every
  collection.
- Indexing a borrowed `Resource<Array<T>>` yields `Borrow<T>`; moving an element
  out needs an explicit `take`/`swap`/`pop`, since the container must not be left
  with a hole it would later try to drop.

**Open**: `Own<T>` is arguably `Resource<T>` for a single value. Whether these
are one type spelled two ways or two concepts should be settled alongside the
[parallelism](#parallelism) vocabulary.

### Linear memory and FFI

Two points specific to non-WIT resources.

**Pointers need a nominal type before they can be affine.** `Allocator.alloc`
returns a bare `i32`, and a primitive has no identity and nowhere to carry
state. `distinct type Ptr<T> = i32` is a prerequisite, and is worth adding on
its own merits: `(ptr: i32, len: i32)` signatures in `fs.zena` and `cli.zena` can
currently be transposed silently.

**How opaque can an address be?** Opaque enough to avoid a general `unsafe`:

| Code                         | Needs                                                                                           | Opaque `Ptr<T>` sufficient?                                                 |
| ---------------------------- | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------- |
| Canonical ABI marshaling     | load/store at statically known offsets; element `i` of a known stride                           | **Yes** — typed accessors, `p.loadU32(offset)`, `p.elem(i)`, not arithmetic |
| Foreign struct walking (FFI) | offsets from a foreign layout                                                                   | **Yes**, given a declared layout to generate accessors from                 |
| The allocator itself         | genuine arithmetic — `FreeListAllocator` threads free-list `next` pointers through freed blocks | **No**                                                                      |

So arbitrary pointer arithmetic is needed to _implement_ the allocator, not to
read and write WASI data. That is a much smaller surface than a general escape
hatch: a single privileged module with raw access rather than an `unsafe` keyword
available everywhere. Residual unsoundness is confined to that module plus any
hand-declared foreign layout being wrong, which is the same class of bug as a
wrong `@external` signature today. **Open**: privileged module, or general
`unsafe`?

The unit of ownership for linear memory is the **region, not the pointer** — an
affine arena handle, `using`-scoped, released as a unit. That covers the dominant
case, the canonical ABI's transient allocate/copy/call/free, without per-pointer
dataflow.

<a id="parallelism"></a>

### Parallelism

[concurrency.md](./concurrency.md) designs `isolated<T>`, `frozen<T>` and scoped
`borrow`/`share` from the parallelism side. That is this document's machinery
specialised to threads, and the two vocabularies should be reconciled to one
before either is built, or Zena ends up with two ownership systems and two borrow
checkers:

| concurrency.md                      | Here                    | Note                                                                                                                                                                                                            |
| ----------------------------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `isolated<T>`                       | `Own<T>`                | Unique, transferable, move-on-transfer — the same type. `isolated` is a thread-specific name for a general property.                                                                                            |
| `borrow child` (scoped, exclusive)  | `BorrowMut<T>`          | The same exclusive borrow; `parallel.scope` is a second-class borrow with a wider frame.                                                                                                                        |
| `share treeRef` (scoped, read-only) | `Borrow<T>`             | Shared immutable borrow.                                                                                                                                                                                        |
| `frozen<T>`                         | _no equivalent_         | Genuinely additional: deep immutability is about transitive reachability, not uniqueness, and is what makes a value safely _shareable_ rather than merely borrowable. Keep it, defined against this vocabulary. |
| regions                             | region-as-affine-handle | The same idea as linear memory's regions, above.                                                                                                                                                                |

This is the main consumer of `Own<C>` over ordinary classes: a data structure
handed to another thread has nothing to release, but must not be aliased once
transferred.

---

<a id="the-checker-flow-graph"></a>

## The checker flow graph

Move checking is flow-sensitive with merges and loops. Before the graph
landed (see §Landed below) that analysis did not exist: the checker had a
lexically-scoped narrowing stack and ad-hoc `definitelyExits` recursion,
and nothing invalidated a narrowing on assignment. Building it is the real
cost of move checking, and it is reusable well beyond ownership.

**A flow graph, not a new IR.** TypeScript — the language Zena is shaped like —
does full flow-sensitive narrowing with joins and loops and no IR: its binder
attaches _flow nodes_ to AST nodes (labels with antecedents for joins, condition
and assignment nodes, loop labels), and narrowing walks that graph backwards with
caching. For Zena a flow graph keyed by node ID is one more side table, exactly
like `SemanticModel`.

ZIR cannot serve. It runs post-check and post-RTA, so it is per-instantiation and
does not exist at all for code RTA drops — while checking must cover unreached
code — and it carries no source spans, so it cannot report "used after move" at a
line.

One pass serves several consumers:

- move checking
- definite assignment
- unreachable-code detection
- `using` scope analysis, which wants to know the exit paths
- the narrowing special cases currently hand-rolled in `checker.zena`

**It pays for itself before ownership does.** Narrowing is stored in a
lexically-scoped stack, and before the graph nothing invalidated an entry
on assignment, which was unsound:

```zena
class Box { var v: i32 = 42; }
let f = (b: Box | null): i32 => {
  var x = b;
  if (x !== null) {
    x = null;
    return x.v;   // accepted by the checker; traps at runtime
  }
  return 0;
};
```

`zena check` reported nothing; running it failed with `dereferencing a
null pointer`. The assignment-aware flow graph rejects it — the class of
bug is structurally impossible rather than patched case by case.
`semantics/type-narrowing/assignment_invalidates_narrowing.zena` carries
this example and its variants.

### Landed: the graph, and narrowing on it

The checker builds the graph as it walks. `analysis/flow.zena` holds the
nodes — start, assignment, join, unreachable — and the checker advances a
current-flow pointer at each construct: assignments append, branches fork
and join, loops get a header whose back edge is wired after the body,
`break`/`continue` edge to the loop's exit and header, `match` arms fork
from the discriminant, `&&`/`||`/`??` join their conditional operand with
the skip path, and a `try` body's assignments feed the catch entry. Each
body gets a fresh start node, saved and restored around nested functions
the way return context is.

Narrowing is assignment-aware by construction: an assignment on any
path re-types the binding to what it stored, so a narrowing an
assignment no longer satisfies is simply not the type the walk
computes. A member-path narrowing dies with any assignment to its root
binding. Because a loop body is checked before its back edge exists,
entering a loop pre-scans it for assigned symbols and records them at
the header as unknown-type stores; the guard's own narrowing sits after
the header, so `while (x != null)` still narrows its body while a
narrowing carried in from outside dies where it should.

Condition narrowing is computed on the graph. The lexical
narrowing stack is gone: each branch entry attaches a node carrying the
maps the condition engine produced for it, and a reference's type is the
declared type refined by a backward walk — the nearest narrowing that
mentions the binding or path, an assignment's stored type, unions at
joins. That one change is what made these uniform:

- The if-expression narrows exactly as the if-statement does, `&&`
  chains included; the duplicated single-guard logic it carried is
  deleted.
- `while` and `for` conditions narrow through the full engine (compound
  conditions included), and leaving a loop normally applies the
  condition's inverse — `while (x == null) { … }` proves `x` non-null
  after.
- An assignment narrows to what it stored, which subsumes the
  hand-rolled `if (x == null) { x = value; }` analysis. Structural
  types are the exception: a record is stored adapted, so it keeps the
  declared type.
- A branch that cannot complete — `return`, `throw`, a call typed
  `never` — drops out of the join, so inverse narrowing after an
  early exit needs no special case.

Two deliberate meets at joins: a result is clamped to the declared type
(a statically-false `x == null` arm would otherwise widen a
non-nullable binding to `T | null` through the union), and two distinct
narrowings meeting (an `is A` arm and an `is B` arm whose `else`
diverged) merge to the declared type, because member lookup cannot see
through a union of subclasses.

Still hand-rolled: `definitelyExits` and unreachable-code reporting.
Not covered: a `var` captured and assigned by a closure
([#111](https://github.com/elematic/zena/issues/111)).

### Narrowing mutable fields

Narrowing a mutable class field is refused outright today: the immutable-path
check requires every field in the path to be declared immutable, so `var #x: Foo
| null` can never narrow. That is a deliberate soundness choice given that
nothing currently invalidates a narrowing.

A flow graph is **necessary** to lift it, since lifting it means knowing where
the path is assigned. It is **not sufficient**: the hard part is not assignment
but _reachable_ assignment, because any call between the guard and the use might
reassign the field, and any alias of the object might too. That is an
escape/effect question, not a control-flow one. Three positions:

1. **Status quo** — immutable paths only. Sound, restrictive, the current source
   of pain.
2. **TypeScript's rule** — narrow mutable fields, invalidate on assignments
   visible in the flow graph, accept that an intervening call or alias can
   silently invalidate. Ergonomic and deliberately unsound. Zena advertises sound
   typing and prefers loud failures, so this would be a real character change.
3. **Sound, and more achievable here than in TypeScript** — narrow over a region
   containing no assignment to that path and no call that could reach one.
   TypeScript cannot compute that because any module may be patched at runtime;
   Zena has whole-program information and `#private` fields whose assignments are
   confined to one class body, so "can this call reassign `#x`?" is answerable.
   Scoping it to `#private` fields first covers most real cases at a fraction of
   the cost.

**Open.**

### The checker/lowering seam

The checker decides _legality_ and records drop obligations into `SemanticModel`
as a side table — node or edge → the symbols to release there. ZIR lowering
materializes them, because that is where unwind edges and the generator split
already live. Diagnostics stay span-faithful, drop placement stays in the one
component that already understands landing pads and suspension, and neither side
grows a second notion of control flow to keep in sync.

---

## Implementation plan

This is **Track O** in [implementation-plan.md](./implementation-plan.md). It
competes with no other track for infrastructure: G and B are ZIR/M-track work, V
and A are the records/equality arc, while O is checker-side plus a small amount
of surface syntax.

|          | Work                                                                                                      | Needs                             | Independent of |
| -------- | --------------------------------------------------------------------------------------------------------- | --------------------------------- | -------------- |
| **O0**   | `resource class`, `zena:ownership` (`Own`/`Borrow`/`Unmanaged`/`Disposable`), `disown`/`adopt`, drop glue | nothing                           | everything     |
| **O0.1** | Receiver types (`this: Own<this>`), so release can consume                                                | O0                                | everything     |
| **O0.5** | `using` + scope-exit cleanup lowering                                                                     | O0                                | everything     |
| **O1**   | Checker flow graph                                                                                        | nothing                           | everything     |
| **O2**   | Move checking on the flow graph                                                                           | O0, O1                            | G, V, A        |
| **O3**   | Implicit drop                                                                                             | O2; G1 for the cancellation table | V, A           |
| **O3.2** | Affine fields: the resource-class rule, reads borrow, dispose glue                                        | O3                                | V, A           |
| **O3.5** | `scoped T` type parameters + container opt-in                                                             | O2, A0's `where` bounds           | G, V           |
| **O4**   | `isolated<T>`/`frozen<T>`/regions                                                                         | O2                                | V, A           |

Implementation currently trails this document in one known place:
`Scoped<T>` and the `scoped T` modifier are implemented — the type,
its storage rules, the required-consumption verdict, the suspension
relaxations (§"What the annotation allows"), the bare-parameter
rejection, the modifier with its body discipline, the scoped iterator
adapters, and the container shapes of §"Scoped containers and extent
nesting" — `Array<T>` signatures, call-site literals, and the
`Awaited` rules, the `ScopedFrom` operator, and `Future.allSettled`
over scoped inputs. What remains is in-body container CREATION (`new
GrowableArray<T>()` under a `scoped T`), which stays rejected until
containers get a consumption story, and `all`/`race`/`any` over scoped
inputs, which wait on drop-triggered cancellation (§"Dropped scoped
futures").
The `dropped` state is set at the top of
every consuming dispose — written or synthesized — so every release
route marks it and a bad `adopt` reports "dropped" rather than blaming
a phantom owner; and the §"Borrows and suspension" liveness rule is
enforced: a borrow dies at an `await`, and a generator cannot take a
restricted borrow parameter.

**`using` is implemented, and it is where the scope-exit lowering lives.**
Both forms parse, the checker requires the value to carry
`[Disposable.dispose]()` — by member key rather than by nominal conformance,
so a `using` needs no import —
and lowering releases on every path out of the enclosing block: falling off the
end, `return`, `break`/`continue`, and exception unwind. Several bindings in one
block nest, which gives reverse declaration order without a list to reverse, and
a returned value is computed before anything is released.

**The release IS a `finally`, and shares its lowering.** The sharing is at
lowering, not in the source: `lowerTryFinally` is split into a reusable region
and a thin `try` wrapper, and `using` supplies the other two pieces — the
protected part is the rest of the block, the finalizer is the dispose call. No
`TryExpression` is synthesized and nothing rewrites the AST, so the tree a
`using` produces is a `using`, and diagnostics and the language service see
what was written.

That is deliberate rather than incidental. A synthesized `try`/`finally` would
have to name `Disposable` to spell the release, and `zena:ownership` is out of
the prelude, so it would make every `using` import-dependent — the same reason
the checker matches `[Disposable.dispose]()` by member key.

The region both reach: the release is emitted **once**, in a dispatch block
outside the region, and normal completion, the handler edge, and each
`return`/`break`/`continue` leaving the region park an exit code and branch
there, to be replayed after the release has run.

One copy outside the region is a correctness requirement, not a size choice.
A copy on the normal path would sit _inside_ the region, so a `dispose` that
threw would land in its own handler and release a second time.
[`Disposable`](#disposable) says implementations must not throw, but nothing
enforces that, and the shape does not depend on it —
`execution/ownership/using.zena` pins the throwing case.

Sharing the mechanism is also what makes nesting work without new rules: an
exit replayed at one dispatch re-enters the scope list truncated, so nested
releases run inside-out, and a `using` and a `try`/`finally` nest through each
other for free.

That is the machinery O3 reuses. What O3 adds is not new codegen but new
_obligations_: the releases an implicit drop contributes come from move
checking rather than from a `using` the programmer wrote.

A `using` (or an implicit-drop binding) inside a value-producing block — a
`match` or `if` arm whose tail expression supplies the arm's value — opens
the same region with the region's result variable carrying the tail's value
out through the dispatch, exactly as a valued `try`/`finally` does: the
value computes inside the region, before the release. A function body's
value tail takes the other spelling, lowering where a `return` would go.

**Second-class-ness is enforced.** A `Borrow<R>` may not be captured by a
closure, may not be a field's type, a container's element type, a record
field or a tuple element, and may not be returned unless it derives from
exactly one borrow the function was handed. The two-or-more case in
§"Derived borrows" is rejected rather than resolved; §"Borrow provenance"
is the proposal that resolves it, and that closes the gaps the
signature-only rule leaves open.

**`this` inside a resource's methods is a `Borrow<R>` unless the method says
otherwise**, which is what points those rules at the receiver. It has to be
_some_ handle — a resource has no
unwrapped form, so a bare `this` is a reference the handle regime cannot see
— and `Own<R>` would be wrong, since the method did not receive ownership and
must not release or move its receiver. So a method's receiver is the one
borrow it was handed: `self(): Borrow<R> { return this; }` derives from it and
is legal, while capturing `this` in a closure, storing it in a container, or
passing it where an `Own<R>` is expected are all rejected. Capture needed its
own check, because `this` is captured as a receiver rather than as a captured
symbol and the symbol-keyed rule cannot see it.

**Saying otherwise is what O0.1 adds.** A method may declare its receiver as
its first parameter — `intoFd(this: Own<this>, scale: i32): i32` — and `this`
in its body is then the owner, free to be moved on to something that takes
ownership. The declaration is not a parameter: the receiver is implicit in
every method already, so it is kept out of the parameter list rather than
shifting every argument's position, and it lowers to nothing, since the
handles are erased.

Only `Own<this>` and `Borrow<this>` are receivers, and only on a resource
class's instance method. `this` rather than the class written out is
load-bearing under inheritance, as §"Release consumes its receiver" gives it;
an ordinary class has no owning handle a caller could produce, so a receiver
declared there could never be satisfied; and `Unmanaged<this>` is excluded for
the reason `Unmanaged<R>` has no user-callable dispose — it is not an owner. A
receiver is a class-member form, so an interface signature cannot declare one,
which is the parse-level half of one interface signature not serving both
populations.

What the declaration buys is enforced at the call: **a consuming method is
reachable only through an `Own<R>`**. Calling `dispose` on a `Borrow<R>` or an
`Unmanaged<R>` is an error, and so is a borrowing method releasing its own
receiver, since its `this` is a borrow like any other. That check holds
before move checking does — the call is rejected on the handle's type, not on
what a flow graph knows about it. An override may not change the receiver it
inherits in either direction: a call through the base type must do the same
thing to the object whichever override it reaches.

A resource class's release action must therefore be the consuming form, which
is the contract §Resource states. The caller's side is move checking's: after
`d.[Disposable.dispose]()` the binding `d` is moved-from, and a later use is
an error — the same rule that makes `disown` consume its argument. See
§"Landed: moves on the flow graph".

The rules follow §"`Borrow<T>` is the identity at unrestricted
instantiations": they apply to a borrow of a resource or of a bare type
parameter, and not at all to `Borrow<i32>`. Storage is checked on the
_type_ rather than on each assignment — once `Borrow<R>` cannot be a field's
type or an element type there is no location left to hold one, so the stores
that never name the type, like `xs.push(f)`, need no flow analysis to find.

One gap remains, and it is the one §"Combinators: scopedness derives, and
generics opt in" already describes: a generic container reaches that storage
without naming a borrow, since `box<T>(x: T): FixedArray<T>` is checked with
`T` unbound and the call binds `T` to a borrow afterwards. Closing it is the
`scoped T` opt-in, deferred there by name;
`semantics/ownership/borrow-is-not-stored.zena` carries it as a
`@missing-error` so implementing the opt-in retires the marker.

The lifecycle flag itself is landed, so `adopt` does reject a second adopter
and `disown` a second disowner. It is a private `i32` on `Resource`, the root
every resource class extends, reached through symbol-keyed accessors that are
not exported.

That shape is what removed the machinery an earlier version needed. When
`Resource` was a marker interface the flag had to be a struct field codegen
injected, reached from `disown`/`adopt` through two intrinsics — a generic
body cannot name a member only some instantiations have. A bound can: with
`T extends Resource` the member is nameable in the generic body, so the
intrinsics, the injection pass and the constant-fold for a flagless `T` all
went away, and the set of classes carrying a flag is the set the bound admits
by construction rather than by coincidence.

One wrinkle survives, and it is not specific to ownership: RTA emits an
erased `anyref` specialization of an exported generic, and a method call on a
type parameter cannot lower there. So the state accessors are reached through
small **non-generic** helpers over `Borrow<Resource>` rather than called
directly on `T`. The same constraint is why an exported generic function
cannot call `hash`/`==` on its type parameter today.

**O0 unblocks the most.** The whole handle lattice ships there with runtime-only
enforcement of move discipline, which freezes the _signatures_ immediately:
`fs.open(): Result<Own<Descriptor>, Error>` and the WIT resource wrappers are
written once and never churn, because O2 upgrades detection from runtime to
compile time without changing a single type. That is what lets Track W's bindgen
(components/wit-interop.md Part 8 stage 3) proceed after O0 rather than waiting for O2.

**O1 commits us to nothing about ownership** and is independently justified: it
fixes the narrowing soundness bug above, generalizes the hand-rolled
`definitelyExits` recursion, and is the prerequisite for any improvement to
mutable-field narrowing.

**O3.5 lands lazily**, one container at a time, as real clients appear;
`Array<Unmanaged<Conn>>` covers the interim. It is the only Track O item with a
cross-track dependency, on Track A's member-level `where` bounds.

Ordering note: O0 precedes O1 because the handle lattice is pure type checking
and can enforce move discipline at runtime on the state flag. Freezing
signatures early is worth more than checking them early, since signatures are
what other tracks build against.

---

## Alternatives considered

Only the two that look like obvious directions and need arguing against.

### `Resource` as a marker interface

Two different proposals travel under this name, and they have opposite answers.

**As a bound, it is right — and it ends up being a base class.** `Resource`
is the root every `resource class` extends, and `disown`/`adopt` take a
`T extends Resource`. A base class beats an interface here for two reasons
that only became clear once the flag needed a home. It gives the flag an
ordinary in-language field instead of one codegen injects, and the accessors
ordinary methods instead of intrinsics. And single inheritance makes
§"Resource-ness is inherited" structural rather than a check: a resource
already has a root, so it cannot also extend an ordinary class.

The thing an interface would have offered — anyone can implement it — is
exactly what is not wanted. `resource` stays the only door in.

**As a replacement for the modifier, it does not work.** `resource` is not
only a claim about a class's members; it changes how construction types its
result. `new Descriptor(…)` yields an `Own<Descriptor>`, and the bare class
name is not a spellable type at all. Neither follows from having a supertype:
inheriting does not change what `new` gives you, and a spellable type does not
stop being spellable because it gained a base class. The modifier is a
declaration-site rule about construction; the supertype is a claim about
membership in a set. Only the second is something a bound needs — which is
why `Resource` is both, and why the compiler inserts it rather than asking
authors to write `extends Resource` themselves.

This section previously argued the stronger claim that a `Resource` interface
would let affineness leak out through an upcast — `let x: Disposable = d`
where `d: Own<Descriptor>`. **That argument is wrong**, and it is worth
recording why, because the mistake is instructive.

The upcast does not typecheck, and never did. `Own<T>` is a distinct type
alias, and a distinct alias is assignable only to the same-named distinct
alias — not to its own target, and so not to any supertype of that target. To
launder, you would first need a value of type `Descriptor`, which the
resource-class rule makes unspellable. Neither step involves interfaces.

More generally, an interface is not a special channel. Every reference type
has supertypes; `let x: anyref = d` is the same escape with none of the
machinery. What prevents all of them at once is the handle's nominal
distinctness, and later the move rules that assignment of an `Own` must obey
in any case. A design that closes the interface route and leaves the others
open has not closed anything.

The bound also never touches this question, because it constrains `T` rather
than `Own<T>`. In `disown<T extends Resource>(value: Own<T>)` the inferred `T`
is the bare class — a type the checker names internally and the user cannot
write. The interface is never a target of assignment, and in fact nothing is
assignable to it: `Resource` is inhabited by no expression.

`Hashable` is the precedent, not a counterexample. It is a real interface with
a special satisfaction rule in the checker, constraining _type arguments_
without changing the rules governing values of the type — which is exactly the
job here. `resource` conforming to `Resource` without an `implements` clause
is the same arrangement as a case class conforming to `Hashable`.

### A pre-check HIR

Move checking needs flow sensitivity, and one way to get it is to lower to an IR
before checking. Rejected: type-directed lowering cannot run before checking, and
Zena leans on types heavily at lowering time (monomorphization, vtables, record
shapes, devirtualization), so a pre-check IR could not do that work and ZIR would
still be needed afterwards. That is why Rust has HIR → THIR → MIR — a coherent
design, and a third IR for a compiler that has just finished landing its second.

The costs that bite hardest here:

- **The language service is a first-class deliverable.** Checking a desugared HIR
  means maintaining a bidirectional mapping back to source forever, for hover,
  completion and go-to-definition. This is the stated reason TypeScript refuses
  an IR.
- **Diagnostics** must name what the user wrote, not what it desugared to.
- **Parallelism is the weakest argument for it.** Checking is inherently
  cross-module, so the parallelizable part is parsing and lowering, which is
  already the cheap half.

If an HIR later proves necessary, the more natural move is to push ZIR _earlier_
— making the checked representation and the optimizer's representation the same
thing — rather than adding a third IR.

---

<a id="should-release-consume-its-receiver"></a>

### Release consumes its receiver

A resource's release action ends the object's life, so it is declared with a
consuming receiver:

```zena
resource class Descriptor {
  [Disposable.dispose](this: Own<this>): void { __wasi_descriptor_drop(this.#handle); }
}
```

`this` is already a type in Zena — `Array.map` takes `seq: this` — and
`Own<this>` is what makes the receiver correct under inheritance: on a subclass
it means `Own<Subclass>`, which a written-out `Own<Descriptor>` would not give.

The payoff is concrete. With a _borrowing_ receiver, an explicit `d.dispose()`
leaves `d` live, so the compiler still inserts a drop at scope exit and release
runs twice — idempotence makes that safe, but it is a wasted call and "I
released early" is not something the type system knows. With a consuming
receiver the call moves `d`: no drop is inserted, and any later use is a compile
error rather than a runtime flag check.

**There is no legitimate dispose-then-use.** After release the resource is dead,
and catching that is the point. A caller who genuinely needs a reference to
survive release can `disown` first: the resulting `Unmanaged<R>` stays valid as
a reference, its flag reads `dropped`, and later uses are runtime errors. That
is exactly the trade of entering the unmanaged regime, so it needs no special
provision.

**`Unmanaged<R>` has no user-callable dispose.** It cannot call the consuming
form — it is not an owner — and giving it a second, borrowing form would mean
overloading on the receiver. Instead, once disowned a resource is either scoped
with `using` or adopted back:

```zena
using raw = disown(f);   // released at scope exit
let f2 = adopt(raw);         // or take it back; drops normally
```

`using` performs the release internally against the state flag, which it must do
for ordinary disposables anyway.

**This splits `Disposable` into two contracts.** The receivers genuinely differ:

|                          | Receiver          | Why                                                          |
| ------------------------ | ----------------- | ------------------------------------------------------------ |
| `resource class R`       | `this: Own<this>` | consuming — release ends its life                            |
| An ordinary `Disposable` | borrowing         | aliasable, released by `using`; there is no owner to consume |

A class cannot _strengthen_ an inherited borrowing receiver to a consuming one
without breaking interface dispatch, so one interface signature cannot serve
both. The `dispose` **symbol** is shared; the consuming receiver is part of the
**`resource class` contract** rather than of the `Disposable` interface. That
replaces the nominal `Disposable` conformance described under §Resource.

### Disposing groups

A collection of resources released together is a `Resource<Array<Own<R>>>` held
as a field — dropping the container drops each element through derived glue
(§Containers). **`using` does not cover this case**: it is lexically scoped,
whereas a registry of subscriptions built during setup and released at teardown
is bound to an _object's_ lifetime and deliberately outlives the function that
filled it.

JavaScript's `DisposableStack` adds ergonomics over that container rather than
new capability — `use(x)` returning `x` for inline registration, `move()` for
the adopt-on-success pattern, and error aggregation across failed disposals.
Those belong in the stdlib if they earn their keep, not in the language. The one
piece not expressible over a container is `defer(fn)` for arbitrary cleanup that
is not a resource, since a closure is not `Disposable`.

<a id="blessed-producers"></a>

### Blessed producers and `opaque type`

The handle rule above is a special case of something the language does not yet
express: **a type only certain locations may create.** `distinct type` gives
nominal distinctness but not producer control, since anything may cast into it.
That is right for units of measure — `distinct type Meters = i32` wants `5 as
Meters` to be convenient — and wrong for capabilities, handles, and
`distinct type Ptr<T> = i32`, where only the allocator should mint a value.

Every language that solves this uses a file/library boundary as the unit of
blessing: ML abstract types in signatures, Haskell's unexported newtype
constructor, Rust's newtype with a private field, Java's private constructor
plus factory.

#### Specification

**`opaque` replaces `distinct`, it does not compose with it.** Opacity implies
nominal distinctness — an opaque _transparent_ alias would be meaningless, since
if `X` and `Y` are the same type there is nothing to hide. Three levels in one
keyword slot:

```zena
type Feet = i32;              // transparent — the same type
distinct type Meters = i32;   // nominal; `5 as Meters` is allowed
opaque type Ptr<T> = i32;     // nominal; only the declaring library converts
```

1. **The boundary is the declaring library** — one file — not the package.
   ("Library" rather than "module" throughout: _module_ is reserved for Wasm
   modules.) That is the boundary Zena already has, since a library is what
   `export` scopes, and opacity's value scales inversely with the size of the
   trusted set: "anything in the stdlib may mint a `Ptr`" is a far weaker
   guarantee than "only `zena:memory` may". A package whose producers genuinely
   span files has one library own the conversion and export a blessed
   constructor to its siblings, which keeps the trusted set small and
   greppable.
2. **The name is public; the representation is private.** Other libraries may
   name the type in signatures, bind it, pass it and store it. They may not
   convert.
   This is what lets `Own<T>` appear in every user signature while remaining
   unforgeable.
3. **Both directions are restricted.** Casting _out_ is what leaks the
   representation, and for `Own<T>` casting out is exactly the
   ownership-stripping hole. A library that needs the underlying value exports
   an accessor.
4. **`is` checks are a compile error.** Opaque types are erased, so `x is
Ptr<T>` cannot be answered at runtime; it should be rejected rather than
   silently always true.
5. **Representation and codegen are unchanged** — the same erasure `distinct
type` already has.

Residual: an `@external` declaration can still claim to return an opaque type,
since the FFI boundary is trusted by construction. That is the same class as a
wrong `@external` signature, already accepted under §"Linear memory and FFI".

Until this exists, the handles are special-cased by name and `sourcePath` in the
checker, the same way `Hashable` is. Adopting `opaque` should fold that special
case into the general rule and re-declare the handles as
`opaque type Own<T> = T` and so on.

## Open questions

1. ~~Multi-borrow returns: reject, or name the source parameter?~~ —
   superseded by §"Borrow provenance": the checker reads what the result
   derives from off the callee's body, and the caller bounds it by every
   borrow argument.
   The `var` owner field question it left — stores through borrows, or a
   runtime check — is decided too: stores need an owner receiver, with no
   runtime check, and exclusive borrows (§"Borrow provenance") are the
   relaxation to build once provenance is in.
2. `try`/`catch` and the branch-join rule: a runtime drop flag inside `try`
   bodies, or split the try region at each acquisition?
3. Child-before-parent drop ordering: recorded on the wrapper, or inferred?
4. Who drops a resource in an _abandoned_ task's frame? (Cancellation itself is
   answered by the per-state drop table.) This is the residual gate on
   §"Lifting the restriction": second-class futures make the common case nest
   structurally, leaving only the paths that abandon a frame without a scope
   exit. §"Dropped scoped futures" records the direction: cancel plus
   synchronous detach through that same table.
5. Raw linear-memory access: privileged allocator module, or a general `unsafe`?
6. Mutable-field narrowing: stay restrictive, adopt TypeScript's unsoundness, or
   use whole-program reachability for `#private` fields?
7. Reconciling concurrency.md's `isolated`/`frozen`/`borrow` vocabulary with
   `Own`/`Borrow`.
8. Are `Resource<C>` and `Own<T>` one type or two?
9. Should bindgen synthesize `dispose()` for generated WIT wrappers? The release
   is always "call the imported drop function with `this.#handle`", so it can;
   hand-written resource classes still write their own.
10. Naming: `disown`/`adopt`, `Unmanaged<T>`, `scoped T`, and whether
    `Borrow<T>` becomes `Share<T>` or `View<T>` once `Lease<T>` sits beside
    it (§"Borrow provenance", "Naming the two borrows"). Cheap to change
    until `zena:ownership` has clients.
11. ~~Should a resource's release consume its receiver?~~ — **decided**: yes,
    `[Disposable.dispose](this: Own<this>): void`. It does split `Disposable`
    into two contracts sharing one symbol; see
    [Release consumes its receiver](#release-consumes-its-receiver).
12. ~~How is a borrow-derived future or iterator spelled?~~ — **decided**:
    `Scoped<T>`, the fourth corner of the universe table, with `scoped T` as
    the type-parameter opt-in. Follow-on: `Borrow<R>` is also scoped, so
    `Scoped` names the axis rather than its corner — rename before
    `zena:ownership` has clients if that reads badly.
13. Adopt `opaque type` and fold in the handle cast ban? Specified under
    [Blessed producers](#blessed-producers); the open part is scheduling, not
    design.
14. Slot references: does `Borrow<T> ≡ T` need qualifying, or does a reference
    into a container slot need its own spelling? See §"Value types, containers,
    and slot references".
15. How should the checker resolve `Own` when wrapping `new R(…)`? It must not
    depend on the user having imported it, and putting `zena:ownership` in the
    prelude puts the module in every program's graph — measurably, since the
    WatGenerator import-count tests change for programs with no resources.

## Related

- [components/wit-interop.md](./components/wit-interop.md) — WIT resources, the motivating case
- [linear-memory.md](./linear-memory.md) — allocators
- [filesystem.md](./filesystem.md) — WASI descriptors
- [concurrency.md](./concurrency.md) — parallelism; the vocabulary to reconcile
- [equality.md](./equality.md) — member-level `where` bounds, which O3.5 uses
- [exceptions.md](./exceptions.md) — `try`/`finally`, whose region `using` shares
- [self-hosted-compiler.md](./self-hosted-compiler.md) — `SemanticModel` side tables
- [ir.md](./ir.md) — ZIR, the post-type CFG+SSA IR
- [implementation-plan.md](./implementation-plan.md) — plan of record
