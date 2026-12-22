# Records and Tuples Design

**Status: Proposed**

> **Revision note:** two decisions now layer on this document.
> **(1) Records and tuples are value types** — §3.1 records the decision
> to make identity permanently unobservable. The first step, called
> **V0** in these documents, has landed: `===`/`!==` on record/tuple
> operands is a compile error
> (`tests/language/semantics/records/no-identity.zena`).
> **(2) Row polymorphism** — [row-types.md](row-types.md), accepted
> 2026-10-16, revises the width-subtyping default (§5.1 — closed types
> by default, width by projection, explicit `...` existentials for
> dispatch-based width), **subsumes exact record types** (§5.3 / Phase 6
> — never built as a separate feature), keeps TypeScript's spread rule
> (open question 3 — a later field replaces an earlier one), and
> re-scopes the fat pointer of Phase 4 to explicit existentials only.
> Its [Decisions](row-types.md#decisions) section defines `==`, `is`,
> `as`, spread and destructuring for each form. Tuple types keep
> parentheses, so the bracketed tuple types in §5.2 read as
> `(f32, f32, f32)`. Sections below are annotated where affected.

This document outlines the design for immutable Records and Tuples in Zena.

## 1. Overview

Records and Tuples are **shallowly immutable**, structural data types. They are designed to support:

- **Named Arguments**: Passing named values to functions (which may be mutable objects).
- **Multiple Return Values**: Returning multiple values from functions.
- **Data Grouping**: Simple grouping of related data without the ceremony of Classes.

**Terminology Note**:
In Zena, "Record" and "Tuple" refer to **shallowly immutable containers**. This aligns with **Dart** and **Swift**.

- They have **Structural Equality** (two tuples are equal if their fields are equal).
- They can hold **Mutable References** (e.g., a Tuple containing a mutable Array).
- This differs from the **TC39 (JavaScript)** proposal, where Records/Tuples are _deeply_ immutable.

## 2. Syntax

### 2.1 Records

Records are collections of named fields.

**Type Syntax**:

```zena
type Point = {x: i32; y: i32};
```

**Literal Syntax**:

```zena
let p = {x: 10, y: 20};
```

**Access Syntax**:

```zena
let x = p.x;
```

### 2.2 Tuples

Tuples are fixed-length collections of ordered fields.

**Type Syntax**:

```zena
type Pair = (i32, string);
```

**Literal Syntax**:

```zena
let p = (10, 'hello');
```

**Access Syntax**:

```zena
let id = p[0];
let name = p[1];
```

## 3. Semantics

- **Immutability**: Fields of records and tuples are **shallowly immutable**. You cannot reassign a field (`r.x = 1` is error), but if a field holds a mutable object (like an Array), you can mutate that object (`r.list.push(1)` is ok).
- **Structural Typing**: Records and Tuples are structurally typed. `{ x: i32 }` is the same type regardless of where it is defined.
- **Value Semantics**: Equality (`==`) compares contents (structural equality), not reference identity.
  - `(1, 2) == (1, 2)` is `true`.
  - `(a,) == (a,)` is `true` (where `a` is an object reference).
  - `(new Obj(),) == (new Obj(),)` is `false` (because the object references are different).

### 3.1 Identity and `===`: records and tuples are value types (plan of record)

**Status: V0 landed.** `===`/`!==` with a record- or tuple-typed
operand is a compile error
(`tests/language/semantics/records/no-identity.zena`); the two
execution tests that pinned identity-through-adaptation
(`adaptation_identity.zena`, `identity_nullable_matrix.zena`) are
retired. Nothing in the language can observe a record's box anymore,
so §4.2's allocation sinking / argument explosion / multi-value
returns are unconditional lowerings, not escape-guarded optimizations.

**Pre-V0 behavior**, recorded because earlier drafts of the row-types
work misread it: `===` was reference equality and on records observed
identity **through width adaptation** — adaptation unwrapped fat
pointers before comparing, so identity was preserved across views,
deliberately, and the two retired tests pinned it.

**Decision**: records and tuples become **value types** — identity
permanently unobservable:

1. `===` / `!==` with a record- or tuple-typed operand becomes a
   **compile error** ("records are values — use `==`"). This is one step
   louder than Dart, whose `identical()` on records is merely
   unspecified; an error is loud where unspecified behavior is a trap.
2. No identity-observing feature — identity-keyed maps, weak-keyed
   maps/refs, finalizers — ever accepts a record or tuple. The thing you
   key by identity is an entity, and entities are classes (one keyword
   away). Records remain ideal `HashMap`/`HashSet` keys: immutable +
   structural `==` + compiler-derived structural `hashCode` per shape.
3. Boxing becomes an unobservable implementation detail. Explosion,
   sinking, multi-value returns, projection copies, and re-layout become
   **unconditional lowerings** — a defined cost model — instead of
   escape-guarded optimizations.
4. `inline` is re-scoped, not removed: since all records now have value
   _semantics_, `inline` is purely a **representation guarantee** (never
   boxed; scalars only; heap storage is an error). Relaxing its
   mandatory-destructuring rule (allow binding an inline tuple to a
   local as scalars) becomes a natural follow-up.

**Why**:

- **Guarantees over optimizations.** The performance story for records
  stops depending on escape analysis winning. This matches the direction
  of the row-types and ZIR work: legible cost models over heroic
  optimization.
- **It unlocks dense layout.** Wasm GC has no inline array-of-structs —
  `(array (ref $Point))` is an array of pointers to separately-allocated
  boxes, and nothing else is expressible. Struct-of-arrays scattering
  (MultiList, and eventually compiler-directed SoA) is legal **only** if
  elements have no observable identity; under identity semantics,
  `Array<record>` is condemned to array-of-boxes forever. The
  data-oriented-design ambitions hang on this point directly.
- **It unlocks cheap width and sharing.** Projection copies for width
  coercion and re-layout at shared-generic boundaries
  (row-types.md §3.2, §7.4) are sound only without identity.
- **Precedent.** C#, Swift, Rust, Go, C++ records/tuples/structs are
  values. Dart records leave `identical()` unspecified for exactly these
  freedoms. The TC39 Record & Tuple proposal chose identity-free values.
  Java records kept identity — and Valhalla has spent a decade trying to
  remove it because identity is what blocks flattening.
- **What is lost is class-shaped.** Memoize-by-object-identity and
  weak caches keyed by option bags stop working on records; use a class
  or an explicit key. (Weak-keying values whose boxes come and go would
  have been a footgun regardless.)

**Migration**: done. The checker rejects `===` and `!==` on records
and tuples, and the two identity tests became one expected-error test.

**Companion decisions**: the full equality design — virtual `==` with
an identity default, hash keys that declare their equality,
`contains`/`includes` — is in [equality.md](equality.md). And the constructive counterpart of point 2
above: classes _can_ be identity-keyed, cheaply, via compiler-injected
identity-hash fields — `IdentityMap` and the inverted `WeakMap` in
[weak-references.md](weak-references.md).

## 4. Implementation Strategy

To achieve high performance and avoid unnecessary allocations, we will employ **Allocation Sinking** and **Argument Explosion**.

### 4.1 Canonicalized Structs (The "Boxed" Representation)

For cases where records/tuples must be stored on the heap (e.g., in an Array, or as a field of a Class), they will be represented by **WASM GC Structs**.

The compiler will maintain a registry of used record shapes.

- `{ x: i32, y: i32 }` -> `(type $Record_i32_i32 (struct (field $x i32) (field $y i32)))`

A tuple is a struct with one immutable field per element, named by its
position (`WasmModule.getTupleStruct`). It declares no supertype. The
checker treats tuples as covariant element by element, so a `(Bird, i32)`
stands for an `(Animal, i32)`. A wasm struct has one supertype, though, and
`(Bird, Bird)` would need three, so subtyping can't relate the two structs.

Instead, tuple types whose values meet share one struct (#1137):

- **Where they meet.** The checker notes each place a tuple of one type is
  used as a tuple of another (`SemanticModel.tupleWidenings`, from
  `noteTupleWidening` in `checkAndRegisterInterfaceAdaptation`): arguments,
  bindings, returns, fields, array and union elements, function values'
  parameters and results, outermost and nested.
- **Erased positions.** A tuple put where its type is not known (`anyref`,
  an interface, a union with other kinds of value) and then tested or cast
  back with `is` or `as` meets the tested type too. That is tracked
  conservatively: each tested type joins every erased type of its family
  (`erasedTupleTypes`, `testedTupleTypes`; the tradeoff is #1181).
- **Groups.** Codegen joins the types that meet by union-find over their
  exact representations, before discovery maps any of them
  (`noteTupleJoins`). A group's struct is keyed by its union-find class and
  shape, with each class-typed element keyed by its class's root, so only
  one family's tuples share. A join is applied once both types are mapped;
  one learned during discovery, from a body checked on demand, between two
  types that both have structs already is refused.
- **Element types.** When discovery ends (`settleTupleSlots`), each
  class-typed field takes the lowest struct the members' classes' structs
  all extend, nullable when any member's is, or `structref` when there's
  none. A resource class extends `Resource`, but its struct does not
  extend `Resource`'s, which is why the struct chain decides, not the
  classes' chain.
- **Reads** cast to the element's own type where it is narrower than the
  field, the way every conversion between wasm types does
  (`conformToSlot`). A tuple type that meets no other keeps exact field
  types and pays no cast.
- **`is` and `as`** against a tuple type test the struct and then each
  element the type narrows (`LoweringContext.tupleElementChecks`), so
  `x is (Bird, i32)` answers by the elements, through `anyref` too.

A widening between tuple types that don't share a struct (a refused join,
or one across families) copies the elements into the wanted tuple
(`LoweringContext.copyTuple`), each conformed to its slot. That covers
nested and nullable tuples, and tuples have no identity, so the copy
can't be observed. `is`, `as` and narrowing on such a tuple go element by
element.

An element that becomes an interface value (`(Bird, i32)` as
`(Named, i32)`) needs a pack, which wasm types alone don't call for: a
class instance and an interface's fat pointer are different values. So
the checker records a `TupleAdaptation` on the expression wherever some
element, directly or in a nested tuple, is packed from a class into an
interface or repacked from one interface into another. Reachability
demands each class-interface pair it packs, in both body walks, and
lowering's adaptation hook copies the tuple: packed elements are packed,
nested tuples are copied the same way, the rest conformed, and a nullable
tuple or element goes through a null guard (#1132). An immutable array
can't widen that way, since there is no one value to copy, so the checker
rejects `ImmutableArray<(Bird, i32)>` as `ImmutableArray<(Named, i32)>`.

Inside other types a tuple keeps the usual variance, and sharing is
what makes that free:

- **Function values.** A function type is covariant in its result and
  contravariant in its parameters. The tuple types in a function value's
  parameters and results meet like any others, so the two closures'
  signatures end up equal. Discovery then registers no adaptation wrapper
  where the source and target closure structs are the same struct, and
  lowering passes the value on.
- **Immutable arrays.** An immutable array is covariant in its element.
  For a tuple element, the checker accepts only widenings that share a
  struct: element by element, equal, a class to a class it extends
  (nullable or not), or a nested tuple the same way (`tupleElementsShare`
  in relations.zena). `noteTupleWidening` looks inside the array, so the
  element types meet, and the two arrays are one wasm array type. A
  copy can't help here: there is no single value to copy. So a widening
  that changes representation, such as `(Cat, i32)` to `(anyref, i32)`,
  is rejected, and a mutable array stays invariant.

### 4.2 Allocation Sinking (The "Unboxed" Optimization)

The user explicitly requested that we avoid allocations for common patterns like named arguments and multiple return values.

> **Revision note:** with V0 landed (§3.1 — record/tuple identity is
> not observable), the techniques below are unconditional lowerings,
> not escape-guarded optimizations.

#### 4.2.1 Function Parameters (Named Arguments)

When a function accepts a Record as an argument, the compiler can "explode" the record into individual parameters in the WASM function signature.

**Source**:

```zena
let draw = (opts: { x: i32, y: i32, color: String }) => { ... }

draw({ x: 10, y: 20, color: "red" });
```

**WASM Signature**:
Instead of taking a single `(ref $Record_...)`, the function `draw` will take:
`(func $draw (param $x i32) (param $y i32) (param $color (ref string)) ...)`

**Call Site**:
The call site passes the values directly. No struct is allocated.

**Benefits**:

- **Zero Allocation**: The record literal `{...}` effectively disappears.

> **Note**: Width subtyping (passing extra fields) is NOT supported. See Section 5.1.

#### 4.2.2 Return Values (Multiple Returns)

When a function returns a Record or Tuple, the compiler can use WASM's **Multi-Value Return** feature.

**Source**:

```zena
let getPos = () => {
  return {x: 10, y: 20};
};

let {x, y} = getPos();
```

**WASM Signature**:
`(func $getPos (result i32) (result i32))`

**Call Site**:
The caller receives two values on the stack.

- If the caller immediately destructs: `let { x, y } = ...`, the values are bound to locals. No allocation.
- If the caller assigns to a variable: `let p = getPos()`, the compiler _must_ allocate the struct at that point (box the result) to store it in a single local `p`.

### 4.3 Destructuring

Destructuring is a compile-time transformation that extracts values.

**Record Destructuring**:

```zena
let {a, b} = record;
```

**Tuple Destructuring**:

```zena
let (x, y) = tuple;
```

If the source is an "exploded" return value, destructuring is a no-op (just binding locals).
If the source is a "boxed" struct, destructuring emits `struct.get` instructions.

## 5. Type System Details

### 5.1 Records as Interfaces (Width Subtyping)

**Decision**: Records behave like interfaces. A record type `{x: i32, y: i32}` accepts any value that has _at least_ those fields.

```zena
let point3d = {x: 1, y: 2, z: 3};
let point2d: {x: i32, y: i32} = point3d;  // ✅ OK - z is ignored
```

**Rationale**:

1. **Familiar to JS/TS developers**: This matches TypeScript's structural typing for objects, reducing surprise.

2. **Option bags work naturally**: Functions can accept records with more fields than they need.

3. **Consistent with interfaces**: Records and interfaces have the same subtyping rules, reducing cognitive load.

**Implementation**: Record field access uses dynamic dispatch (like interfaces). The compiler aggressively optimizes this away when types are statically known. See Section 5.4.

> **Revision note:** [row-types.md](row-types.md) §3.2/§9 proposes retiring
> width subtyping as the _default_: un-spread record types become closed
> (direct access, no dispatch), "accepts wider shapes" moves to
> row-bounded generics (specialized, still direct) or an explicit
> existential `{x: i32, ...}` (the only remaining dispatch form). The flip
> is scheduled for bootstrap retirement (row-types.md §9, ordering A).

### 5.2 Optional Fields

> **Revision note:** the semantics of this section are redesigned in
> [record-presence.md](record-presence.md): presence is tracked with a
> bitmask in one full-width struct per type, defaults stay at the
> destructuring site exactly as shown here (and become live —
> destructured parameters with field defaults were never
> code-generated), patterns are the presence API, and narrowing is
> if-let rather than an `in` operator. An intermediate design that
> moved defaults into the type annotation (config-records.md) was
> rejected in review.

Optional fields allow callers to omit fields entirely. This is the "option bag" pattern.

```zena
type RequestOpts = {
  url: String,
  timeout?: i32,   // Optional - caller can omit
  retries?: i32,
};

let request = (opts: RequestOpts) => {
  let {url, timeout = 30000, retries = 3} = opts;  // Defaults at destructuring
  // ...
};

request({url: "/api"});                    // ✅ Optional fields omitted
request({url: "/api", timeout: 5000});     // ✅ Partial
request({url: "/api", timeout: 5000, retries: 1});  // ✅ All provided
```

**Key distinction**: Optional (`?`) does NOT mean `| null`. It means the field may or may not be present on the underlying value. This is different from a nullable field:

```zena
{foo?: i32}    // Field may be absent - no boxing
{foo: i32?}    // Field is always present, value may be null - boxing
```

**Accessing optional fields**:

Optional fields require narrowing before direct access:

```zena
let process = (opts: {timeout?: i32}) => {
  opts.timeout;           // ❌ Error - might not exist
  opts.timeout ?? 0;      // ✅ Provide default
  if ("timeout" in opts) {
    opts.timeout;         // ✅ Narrowed - safe to access
  }
};
```

### 5.3 Exact Record Types

> **Revision note:** subsumed by [row-types.md](row-types.md) §6 — under
> the row proposal, closed (exact) is the default meaning of an un-spread
> record type, and no `exact` keyword ships. Phase 6 below is not to be
> built. Kept for the record of the design space.

For performance-critical code where you need guaranteed direct field access (no dispatch), use **exact record types**:

```zena
// Syntax TBD - options include:
exact {x: i32, y: i32}
{x: i32, y: i32}!
#[exact] type Point = {x: i32, y: i32};
```

Exact records:

- Do NOT support width subtyping
- Do NOT support optional fields
- Use direct `struct.get` - no dispatch overhead
- Are suitable for hot loops and data-intensive code

```zena
let p: exact {x: i32, y: i32} = {x: 1, y: 2};      // ✅
let q: exact {x: i32, y: i32} = {x: 1, y: 2, z: 3}; // ❌ Extra field rejected
```

| Aspect          | Record (default)     | Exact Record    |
| --------------- | -------------------- | --------------- |
| Width subtyping | ✅ Yes               | ❌ No           |
| Optional fields | ✅ Yes               | ❌ No           |
| Field access    | Dispatch (optimized) | Direct          |
| Use case        | APIs, options        | Hot loops, data |

### 5.4 Dispatch Optimization

Although records use dynamic dispatch for field access, the compiler eliminates this overhead in common cases:

**Static elimination (compile-time):**

1. **Literal at call site** - most common case:

   ```zena
   process({timeout: 30});  // Compiler knows exact shape → direct access
   ```

2. **Type matches exactly** - no width difference:

   ```zena
   let opts: {timeout: i32} = {timeout: 30};
   process(opts);  // If param is also {timeout: i32} → direct access
   ```

3. **Inlining reveals concrete type:**

   ```zena
   let makeOpts = () => {timeout: 30};
   process(makeOpts());  // After inlining, shape is known → direct access
   ```

4. **Flow analysis within function:**
   ```zena
   let process = (opts: {timeout?: i32}) => {
     let t = opts.timeout ?? 30;  // Dispatch here, once
     // From here, t is concrete i32 - no dispatch
   };
   ```

**The common pattern**: Most option-bag code destructures immediately:

```zena
let process = (opts: {timeout?: i32, retries?: i32}) => {
  let {timeout = 30, retries = 3} = opts;  // Dispatch cost paid once
  // From here, all concrete values - no dispatch
};
```

**Remaining dynamic cases** (appropriate cost):

- Storing in collections of heterogeneous records
- Passing through multiple function boundaries without destructuring
- Truly polymorphic code

For code that cannot tolerate any dispatch overhead, use **exact record types**.

### 5.5 Unions of Record Types

An `if` or `match` whose arms are records of different shapes has the
union of their types, because nothing in the expression says which shape
to settle on:

```zena
type Named = {name: String};

let nameLength = (o: Named): i32 => o.name.length;

// `{name: String, rank: i32} | {name: String}`
let o = if (flag) { {name: 'abc', rank: 1} } else { {name: 'ab'} };
let n = nameLength(o);
```

Each member is assignable to `Named` by width subtyping, so the call
checks. The repack §5.1 describes cannot happen at the `if`, though:
the vtable a record carries is generated for one source shape, so there
is no single repack that fits both members.

So the repack happens at the use, per member. A union of two record
types lowers to `eqref` and each member's fat pointer is its own wasm
struct, so `ref.test` against a member's fat pointer type identifies the
member; the matching arm repacks that member to the shape the use reads
and branches to a join. The checker records the members and the target
shape on the use (`RecordUnionAdaptation`), reachability registers a
dispatch per member, and lowering emits the chain
(`#applyRecordUnionAdaptation`). A nullable source tests for null first
and passes it through, since null matches no member.

Writing the type on the binding is still the cheaper form, and gives
the same result by a different route: the arms are then checked against
the declared type and built in its shape, so there is no union and
nothing to repack.

```zena
let o: Named = if (flag) { {name: 'abc', rank: 1} } else { {name: 'ab'} };
```

A property access on the union reads one field by the same dispatch.
`o.name` is allowed when every member holds `name`, required, at one
type — the read has one value type, and an optional field is unreadable
directly in a plain record too — and each arm of the chain reads the
field through its own member's vtable, so nothing is repacked and
nothing is allocated. `o?.name` on a nullable union is the same chain on
the non-null side of the guard. A member that lacks the field, holds it
optionally, or holds it at another type is named in the error rather
than left to "property access not supported".

A record pattern destructures the union through the repack rather than
the read chain, because a pattern can read several fields and test
presence. The checker merges the fields the pattern names into one
shape — a field some member lacks becomes optional — records that on the
pattern node, and codegen repacks the member the value is to it before
matching. From there the pattern runs against a single record type, so
the ordinary rules decide what is legal: a field that may be absent
needs a default in an irrefutable position (`let {rank = 9} = o`) and is
a presence test in a refutable one (`if (let {rank} = o)`), with
`{!rank}` the absence test. The presence mask the repack builds is what
carries which member the value came from.

```zena
let {name} = o;            // in every member: binds like any field
let {rank = 9} = o;        // in one member: the others take the default
if (let {rank} = o) { … }  // present only in the member that has it
```

This is the one place the repack is reached from a node that is not an
expression, which is why reachability's registration of the per-member
dispatches does not sit under its `n is Expression` guard.

### 5.6 Unions of Tuple Types

A union with two or more tuple members needs a discriminant the author
writes: every tuple starts with a literal, all boolean or all integers
of one type, with a different value in each, and the tuples have the
same length (`checkTupleUnionMembers`). The rule is the same for boxed
and inline tuples, and was settled on #371.

A tuple struct is interned by the wasm types of its fields, and enums,
`boolean`, literal types and generic arguments all erase. So
`(Color, i32)`, `(Size, i32)`, `(true, i32)` and `(i32, i32)` are one
struct, and a `ref.test` cannot tell them apart. Without the rule,
`x is (Size, i32)` was true for a `(Color, i32)`, and `as` performed no
check at all.

With it, every reader goes through the literal:

- **Patterns.** Destructuring, `if let` and `match` read a boxed tuple
  union into the slots its inline form would occupy (`#unboxTuples` in
  `codegen/ir/lowering.zena`). Each member's struct is tested in turn,
  the matching one has its fields read into its slots, and a join block
  takes them. From there the readers are the inline ones
  (`MultiValues.positions`): the pattern's literal picks the member and
  the member picks the slot. Members that share a struct share slots,
  since their fields have the same wasm types. Before this, a `match`
  over members with different structs failed to lower, because the
  union is an `eqref` and the pattern code needed a struct.
- **`is` and `as`.** A tuple target that starts with a literal is tested
  by its struct and then by field 0 (`#tupleTagTest`). `as` traps when
  the test fails, as a failed `ref.cast` does. The checker requires the
  target to be one of the union's tuples (`checkTupleUnionTest`): a
  tuple type that is not a member, such as `(true, Animal)` against a
  `(true, Dog)` member, would need its elements tested, and tuples have
  no wasm subtyping (#483).

Other members of the union, such as classes and `null`, keep their own
runtime types, so they need no literal.

### 5.2 Type Syntax

We will adopt TypeScript's syntax.

```zena
// Record Type
type User = {
  id: i32;
  name: String;
};

// Tuple Type
type Vec3 = [f32, f32, f32];
```

## 6. Host Interop

When a function using "Exploded" arguments or returns is exported to the host (JavaScript):

- **Arguments**: The exported function must accept a JavaScript Object. A wrapper function (thunk) will be generated to destructure the JS object and call the internal "exploded" WASM function.
- **Return Values**: The exported function must return a JavaScript Object (or Array for tuples). A wrapper function will collect the multiple WASM return values and construct the JS object/array.

This ensures that the internal optimization does not break external compatibility.

## 7. Open Questions

1.  **Recursive Types**: Can records be recursive? `{ next: Self }`? (Probably yes, via `type` alias).
2.  **Methods**: Do records have methods? (No, they are data. Use functions).
3.  **Spread**: `let p2 = { ...p1, z: 3 };` (Essential for immutable updates). _Resolved in [row-types.md](row-types.md#decisions): TypeScript's rule, where a later field replaces an earlier one and a field that a later one always replaces is an error; spreading existential records is rejected._
4.  ~~**Optional Fields**~~: Resolved. See Section 5.2. Optional fields use `?` syntax and require narrowing before access.
5.  ~~**Exact Type Syntax**~~: Resolved by [row-types.md](row-types.md#decisions): closed record types are exact by default, and no `exact` syntax is needed.
6.  **`in` Operator**: Implement `"field" in record` for narrowing optional fields.
7.  **Pattern Matching Integration**: How do optional fields work with pattern matching?

## 8. Comparison with Interfaces & Classes

### 8.1 Records vs Interfaces

| Feature       | Record (`{ x: i32 }`)                            | Interface (`interface I { x: i32 }`)       |
| :------------ | :----------------------------------------------- | :----------------------------------------- |
| **Typing**    | **Structural**. Any shape with `x: i32` matches. | **Nominal**. Must explicitly `implement`.  |
| **Subtyping** | **Width subtyping**. Extra fields allowed.       | **Nominal subtyping**. Explicit hierarchy. |
| **Semantics** | **Value** (Data). Immutable.                     | **Reference** (Behavior). Polymorphic.     |
| **Methods**   | No.                                              | Yes.                                       |
| **Runtime**   | Dispatch (optimized) or exact struct.            | Fat Pointer (Instance + VTable).           |

**Key Insight**: Records behave _like_ interfaces in terms of subtyping (width subtyping allowed), but are used for _data transfer_ rather than _contracts_. This provides TypeScript-like ergonomics while maintaining a clear conceptual distinction.

### 8.2 Can a Class satisfy a Record type?

**Yes, via structural compatibility.**

Since records use width subtyping, a Class instance CAN be passed where a Record type is expected, as long as it has the required fields:

```zena
class Vector {
  x: i32 = 0;
  y: i32 = 0;

  magnitude(): f64 { ... }
}

let printPoint = (p: {x: i32, y: i32}) => { ... }

let v = new Vector();
printPoint(v);  // ✅ Vector has x and y fields - compatible
```

This works through dispatch - the record type accesses fields through the same mechanism as interfaces.

**Note**: For exact record types, this would NOT work:

```zena
let printExact = (p: exact {x: i32, y: i32}) => { ... }
printExact(v);  // ❌ Error - Vector is not exact {x: i32, y: i32}
```

### 8.3 Can a Record satisfy an Interface?

**No.**

Interfaces in Zena are **Nominal**. A type must explicitly declare that it implements an interface. Since Records are anonymous and structural, they cannot declare implementation.

```zena
interface IPoint {
  get x(): i32;
}

let r = {x: 10};
// ❌ Error: Record does not explicitly implement IPoint.
let i: IPoint = r;
```

However, records and interfaces serve different purposes:

- **Records**: Data transfer, option bags, multiple returns
- **Interfaces**: Contracts, abstraction, polymorphic behavior

### 8.4 Nominal vs. Structural Philosophy

Zena adopts a **Hybrid** approach:

- **Nominal (Classes/Interfaces)**: Used for defining application architecture, domain models, and behavior. Ensures safety and clear intent.
- **Structural (Records/Tuples)**: Used for transient data, function arguments, and return values. Ensures convenience and flexibility. Width subtyping provides TypeScript-like ergonomics.

Records behave like interfaces in terms of subtyping rules, but maintain their identity as lightweight data containers. This design provides:

- Familiar semantics for JS/TS developers
- Flexible option-bag patterns
- Optimization opportunities through dispatch elimination

## 9. Implementation Plan

### Phase 1: Parser & AST

- [x] **AST Nodes**: Add `RecordLiteral`, `TupleLiteral`, `RecordType`, `TupleType`, `PropertyAccess` (update), `ElementAccess` (update).
- [x] **Parser**:
  - Parse `{ x: 1, y: 2 }` as `RecordLiteral`.
  - Parse `( 1, 2 )` as `TupleLiteral`.
  - Parse `{ x: i32 }` as `RecordType`.
  - Parse `(i32, i32)` as `TupleType`.
  - Update `.` access to handle records.
  - Update `[]` access to handle tuples (constant indices only for now?).

### Phase 2: Type Checker

- [x] **Type Representation**: Add `RecordType` and `TupleType` to the type system.
- [x] **Inference**: Infer types from literals.
- [x] **Width Subtyping**: Update `isAssignable` to allow width subtyping (source has ≥ fields of target).
- [x] **Member Access**: Check valid field access on records and index access on tuples.

### Phase 3: Optional Fields

> **Revision note:** implemented per
> [record-presence.md](record-presence.md): presence is a `$present`
> i32 bitmask field in the record's one concrete struct (bit per
> optional field in canonical sorted order), optionality is part of
> type identity and assignability (required satisfies optional, never
> the reverse), and adaptation across optionality differences
> synthesizes mask-remapping and zero-returning getters. Direct access
> to an optional field is a compile error.

- [x] **Parser**: Parse `foo?: Type` syntax in record types.
- [x] **Type Checker**: Track optional vs required fields in `RecordType.optionalProperties`; `isAssignableTo` allows missing optional target fields; interning and `typesEqual` include optionality.
- [x] **Narrowing**: `if (let {foo} = record)` — an optional field named without a default is a refutable presence test. (No `"field" in record` operator.)
- [x] **Destructuring Defaults**: Destructuring an optional field in an irrefutable position REQUIRES a default value (`let {foo = default} = record`), compiled as a presence-bit branch. This avoids boxing primitives — the "absent" case is handled by the default, not by nullable types.

### Phase 4: Code Generator (Dispatch-based)

- [x] **Fat Pointer Types**: Records use fat pointers `(struct (field anyref) (field (ref $vtable)))` with vtables containing getter functions for field access.
- [x] **Vtable Generation**: Getter functions cast anyref to concrete struct type and extract fields. Supports nested record adaptation for width subtyping.
- [x] **Record Literals**: Generate concrete struct + wrap in fat pointer with appropriate vtable.
- [x] **Field Access**: Use vtable dispatch to access fields via getter call_ref.
- [x] **Width Subtyping**: When passing wider record to narrower parameter, rewrap fat pointer with target vtable. Skip adaptation when types match exactly.
- [x] **Destructuring**: Handle fat pointer records in pattern matching and destructuring.

### Phase 5: Dispatch Optimization

- [x] **Record Type Interning**: Record types are now interned by the checker using a canonical key based on sorted field names. This means `{x: i32, y: i32}` and `{y: i32, x: i32}` share the same type identity. Implemented in `CheckerContext.getOrCreateRecordType()`.
- [x] **Literal Optimization**: When accessing fields on a record literal (e.g., `{x: 1}.x`), bypass vtable dispatch and use direct `struct.get` on the concrete type. Implemented in `generateDirectRecordFieldAccess`.
- [x] **Concrete Type Tracking**: Track concrete types through immutable bindings and function returns. When an immutable binding is initialized from a record literal or function call, field accesses can use direct `struct.get`. Reference equality check is sufficient due to interning.
- [ ] **Inlining Integration**: After inlining, re-analyze for optimization opportunities.

### Phase 6: Exact Record Types

- [ ] **Parser**: Parse exact type syntax (TBD: `exact {...}`, `{...}!`, or `#[exact]`).
- [ ] **Type Checker**: Exact types reject width subtyping and optional fields.
- [ ] **Code Generator**: Exact types use direct `struct.get` - no dispatch.

### Phase 7: Argument Explosion (Multi-value optimization)

> **Revision note:** both halves are implemented, as designed in
> [argument-explosion.md](argument-explosion.md). The cases that still
> build a record are #374.

- [x] **Argument Explosion**:
  - Detect functions accepting records with known shapes.
  - Rewrite function signature to flatten parameters.
  - Rewrite call sites to pass individual fields.
- [x] **Multi-Value Return**:
  - Detect functions returning records/tuples.
  - Rewrite function signature to return multiple values.
  - Rewrite return statements.
  - Rewrite call sites to bind multiple results.

### Phase 8: Host Interop

- [ ] **Thunks**: Generate JS wrapper functions for exported functions using records/tuples.
