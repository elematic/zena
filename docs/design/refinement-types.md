# Refinement types

Status: **Core and specified flow rules built.** The declaration,
structural subtyping, `distinct`/`opaque` barriers, unannotated `var`
widening, checked casts, `is` tests, compile-time literal evaluation,
and specified local flow rules are built (steps 1–3, the literals of
step 4, records and tuples of step 5, and step 6 of
[Implementation steps](#implementation-steps)). A build refuses a
refinement type in a signature the host sees, or trusts the host when
told to ([The host](#the-host)).

A refinement type is a type plus a predicate its values satisfy:

```zena
type Positive = i32 where (self > 0);
type Range = {lo: i32, hi: i32} where (self.lo <= self.hi);

function half(n: Positive): Positive {
  return (n >> 1) as Positive;
}
```

A `Positive` is an `i32` that is greater than zero, and a `Range` is a
record whose `lo` does not exceed its `hi`. The predicate is checked
where a value of the base type becomes a value of the refinement, and
from then on the type carries it: through calls, returns, fields,
collections and closures, with the type checker doing the work.

This document sets out the design. It builds on
[contracts.md](./contracts.md) in Zena's verification architecture
([checks-and-proofs.md](./checks-and-proofs.md)), and makes static
verification tractable.

## Why refinements after contracts

A contract clause states a property at one function:

```zena
function half(n: i32): i32 requires (n > 0) ensures (result > 0) { ... }
```

The precondition is checked at every call of `half`, and nothing a
caller knows about `n` travels with it: a caller that has already
checked `n > 0` checks it again, and a function that receives `half`'s
result and needs a positive number checks it a third time.

With `Positive`, the check happens once, where an `i32` becomes a
`Positive`. The type checker then does what the clauses did and more:
every caller of `half` has to hand it a `Positive`, every use of its
result knows it got one, an `Array<Positive>` holds only positives, and
none of that runs any code.

For a verifier the gain is larger. A verifier works one function at a
time, under assumptions about its parameters and about what each call
returns. Refinement types are those assumptions, in a form the type
checker already enforces, so the verifier never has to look across a
call. Its obligations shrink to the boundaries: the places where a
value takes on a refinement.

Clauses remain for what a refinement cannot say: a relation between two
values (`requires (lo <= hi)` between two parameters), a property of
mutable state (`requires (this.size > 0)`), and a change over time
(`ensures (this.count == old(this.count) + 1)`).

## Syntax

A refinement is declared as a type alias with a `where` clause:

```zena
type Positive = i32 where (self > 0);
type Percent = f64 where (self >= 0.0 && self <= 100.0);
type NonEmpty = String where (self.length > 0);
type Range = {lo: i32, hi: i32} where (self.lo <= self.hi);
type Sorted = (i32, i32) where (self[0] <= self[1]);
```

- `self` is the value being described, of the base type. It is a name
  only inside the `where` clause.
- The condition is an ordinary boolean expression over `self`, written
  in parentheses as a contract clause's condition is. It follows the
  same rules: a boolean, no assignment, no `await`.
- A refinement can be generic, with the base type's parameters:
  `type NonEmptyList<T> = ImmutableArray<T> where (self.length > 0)`.
- A refinement can refine a refinement, a distinct type or an opaque
  type, and the predicate then adds to what the base already says.
- A refinement is declared at the top level of a library. Inside a
  function the predicate could read the function's variables, and the
  type would then mean something different in each call.
- `distinct` and `opaque` may be written on a refinement to create a
  nominal domain barrier (`distinct type Port = i32 where (self > 0 &&
self < 65536)`). Plain `where` refinements without `distinct` are
  structural constraints over their base type ([Identity](#identity)).
  An `opaque` refinement can only be cast to in its own library.

Refinements are declared, and named. An anonymous refinement in an
annotation (`n: i32 where (self > 0)`) is left out of this design; the
reason is under [Alternatives considered](#alternatives-considered).

## Semantics

### Values and subtyping

The values of `Positive` are the values of `i32` that satisfy its
predicate. A `Positive` is an `i32`: it is assignable wherever an `i32`
is, with no conversion, so `n + 1` on a `Positive` is ordinary
arithmetic and gives an `i32`.

The other direction needs evidence. An `i32` is not a `Positive` until
something shows it satisfies the predicate.

A built-in operation reads its operand as the base, and its result is
never a refinement:

```zena
function double(p: Positive): Positive {
  return p * 2; // error: 'i32' is not assignable to 'Positive'
}
```

`p * 2` multiplies two `i32`s. The product happens to be positive
here, and the checker does not know that: `p - 1` has the same types
and can be zero. The operations are the arithmetic, comparison,
equality and bitwise operators, unary `-` and `!`, a condition, the
bounds of a range, the iterable of a `for`, and a literal pattern in a
`match`. A member of a refinement's value is the base's member, so
`name.utf8.length` works on a `String` refinement.

An expression that selects one of its operands keeps a refinement when
every operand it can select has it: `if (c) p else q`, a `match`,
`a ?? b` and `a || b`. `a && b` does not, because its value is `a`'s
`false` when `a` is false.

Where one operand is a refinement's value and another is a value of a
type it refines, the expression has that type: `if (c) p else 0` is an
`i32`. A function that returns `p` on one path and 0 on another
returns an `i32` for the same reason, and the annotation
`Positive | i32` means `i32`. Two refinements of one type that do not
refine each other stay a union, `Positive | Small`, which is assignable
to `i32` and to neither refinement.

Such a union does not become `i32`. A value of type `Positive | Small`
is known to pass one of the two conditions, and -5 passes neither, so
an `i32` is not assignable to the union. No cast or test goes to the
union either: `n as (Positive | Small)` and `n is (Positive | Small)`
are errors, because they would have to run each member's condition in
turn. Code that wants that writes it: `if (n is Positive) { ... }` and
then `if (n is Small) { ... }` each give a value of the union.

An unannotated `var` initialized from a **structural** refinement's
value widens its assignable type to the base type (`var n = p;` has
assignable type `i32`, so `n += 1` compiles), while the specified flow
rules track the initial refinement fact at each point
([value-analysis.md](./value-analysis.md)). A `let` keeps the
refinement type (`let n = p;` is `Positive`), an explicit annotation
(`var n: Positive = p;`) locks the assignable type, and a `distinct`
refinement (`var port = myPort;`) never widens across the `distinct`
barrier. Similarly, when generic type inference combines arguments of
a refinement type and its base type (`equal(xs.length, n)`), the type
parameter is inferred as the base type.

### Introduction

A value takes on a refinement in four ways, keeping every run-time
check explicit in the source (no implicit run-time checks are ever
inserted):

- **A checked cast.** `x as Positive` evaluates the predicate on `x` and
  fails the way a contract clause fails: a `ContractError` whose message
  names the type and its predicate, `Positive requires (self > 0)`. The
  cast is the one place a run-time check runs.
- **A literal.** `let p: Positive = 5;` is accepted when the checker can
  evaluate the predicate on the literal and it is true.
- **A type test.** `if (x is Positive) { ... }` evaluates the predicate
  and narrows `x` to `Positive` on the true branch, as `is` narrows to a
  class. The predicate is a boolean expression, so a type test on a
  refinement is a run-time test, the same as a class test is.
- **Specified flow rules ([value-analysis.md](./value-analysis.md)).**
  When a small, documented set of local flow rules proves that a value
  of the base type satisfies a structural `where` predicate — from a
  guard (`if (x > 0)`), contracts (`requires`, `assert`, `spec assert`),
  class invariants, constant-bounded non-wrapping integer arithmetic,
  counted loop bounds, pure-call congruence (`if (p.startsWith('/'))`),
  or simple string concatenation summaries — the value is accepted with
  no cast and no run-time check. Otherwise the compiler reports an
  error, resolved by a guard, a `spec assert`, or an explicit `as`
  cast. `distinct` and `opaque` refinements keep their nominal barrier.
  Full value analysis and `--verify` can also eliminate redundant
  explicit `as` checks when proved.

### Identity

Plain `where` refinements are **structural** constraints over their
base type, and `distinct type` provides **nominal** domain barriers
([checks-and-proofs.md](./checks-and-proofs.md)):

```zena
// Structural refinements over i32:
type NonNegative = i32 where (self >= 0);
type Positive = i32 where (self > 0);
type PositiveEven = i32 where (self > 0 && self % 2 == 0);

// Nominal domain barriers:
distinct type Port = i32 where (self > 0 && self < 65536);
distinct type UserId = i32 where (self > 0);
```

Under the specified flow rules, a `Positive` passes where a
`NonNegative` is expected, and a `PositiveEven` passes to both
`Positive` and `Even` by splitting `&&`. Non-obvious relationships
between unrelated predicates use declared chaining
(`type AbsolutePath = NonEmptyString where (self.startsWith('/'))`),
a solver-proved `spec assert`, or an explicit `as` cast.

A `distinct` or `opaque` refinement keeps its nominal barrier: passing
a `Port` to `deleteUser(id: UserId)` or passing `xs.length`
(`NonNegative`) to `connect(port: Port)` is always a compile error.
`type Depth = Meters where (self >= 0 as Meters)` can only be formed
from a `Meters`, and an `opaque` refinement can only be cast to in its
own library.

### Representation

A refinement has its base's representation. No box, no tag, no field.
Generic specializations keep refinement type arguments apart from their
base (`specializesApart`), so a cast (`as T`) or test (`is T`) against a
type parameter evaluates the refinement's `where` condition when `T` is
instantiated with a refinement type. Nothing is boxed, and a union with
the base (`String | NonEmpty`) still folds to the base.

Generic classes are invariant, so an `Array<Positive>` is not an
`Array<i32>` and the other way around, as today for any two types. An
`ImmutableArray<Positive>` could be an `ImmutableArray<i32>` once
declaration-site variance allows it; the refinement adds nothing to
that question.

### Equality and hashing

A refinement's `==` and `hashCode` are its base's. Two values that are
equal as `i32` are equal as `Positive`.

## Which types can be refined

A refinement is a property of a value that cannot change. That is what
lets the type carry it: once `x as Positive` has passed, nothing can
make `x` negative. So a type can be refined when its values are
immutable in everything the predicate reads.

- **Primitives**: `i32`, `i64`, `f64`, `boolean` and the rest. Always.
- **`String`**: immutable, so always. `self.length`, `self.startsWith(…)`
  and the other methods are fine to call; what they answer cannot
  change.
- **Enums**: always, over the value or its backing number.
- **Records and tuples**: immutable, so always. The predicate reads
  fields and elements, through any depth of records and tuples:
  `type Line = {from: Point, to: Point} where (self.from.x <= self.to.x)`.
  A field of a mutable type is the exception below. Built for a record
  type that names all its fields and for a tuple that is not `inline`.
  A value of such a type is read as the record or the tuple: its
  fields, an index, a destructuring pattern, `==`. Not built: a record
  type with `...`, which stands for many record types, and an `inline`
  tuple ([Open questions](#open-questions)).
- **Classes**: a class value is a reference, and the object it names may
  change. A predicate over it is stable only if everything it reads is
  stable: fields declared immutable (the default), whose types are
  themselves refinable. `var` fields and the contents of mutable
  collections are out. The rule is the one the checker already applies
  to narrowing an immutable member path (language-reference.md,
  "Field and Element Narrowing"): what cannot be assigned can be relied
  on.

  ```zena
  class Interval {
    lo: i32;       // immutable: a predicate may read it
    hi: i32;
    var hits: i32; // mutable: a predicate may not
    new(this.lo, this.hi);
  }

  type Ordered = Interval where (self.lo <= self.hi);   // fine
  type Busy = Interval where (self.hits > 0);           // error: `hits` is mutable
  ```

  A class whose fields are all immutable and refinable is a record with
  a name, and refines like one. A condition that every object of a
  class has to meet is a **class invariant**, a contract on the class
  and no type. [class-invariants.md](./class-invariants.md) designs
  the ones over immutable state. Its rule for what a condition may
  read starts from this section's and adds one this section lacks: a
  field that a subclass can override with a getter may not be read,
  since the getter can return a value that changes. A predicate here
  needs that rule too (class-invariants.md, "Open questions"). An
  invariant over mutable state holds between method calls and is
  re-checked after each one, and is not designed. Today its place is
  taken by the pattern Zena already has: a constructor with `requires`
  clauses and immutable fields, which gives an invariant by
  construction.

- **Collections**: `ImmutableArray<T>` is immutable, so it can be
  refined over its length and its elements. A `FixedArray<T>` has a
  fixed length and mutable elements, so a predicate may read its
  `length` and not its elements; `GrowableArray<T>` can change both and
  is not refinable. These are the general rule applied to the standard
  library's declarations: `length` is an immutable field on the first
  two and a getter over mutable state on the third.

- **Method calls** in a predicate are allowed on the same terms as a
  field read: on an immutable value (`String`, a record) any method; on
  a class value, only methods that read nothing mutable. The checker
  cannot see that from a signature, so the first version allows method
  calls on `String`, records, tuples and enums, and on classes only
  through immutable fields of those types. A method the compiler
  infers or checks to be pure ([pure-functions.md](./pure-functions.md))
  may be called on any path, since its body is known to read nothing
  mutable.

- **Function types** are not refined. A property of a function is a
  contract on its calls, which is what clauses on the function are.
- **Nullable types** are not refined by `!= null`: `T | null` already
  narrows to `T`, and a refinement over a nullable base must handle
  `null` in its predicate like any other value.

The checker enforces the stability rule where the refinement is
declared: a predicate that reads a mutable field, indexes a mutable
array, or calls a method on a class through a mutable path is an error
at the declaration, naming the path.

## Checking

- **The predicate** is checked as a boolean expression over `self`,
  with the stability rule above and the clause rules: no assignment,
  no `await`. It may call pure functions and pure methods
  ([pure-functions.md](./pure-functions.md)) and no others, since a
  predicate with effects would make a type test change the program.
- **Subtyping**: a refinement is assignable to its base, and to every
  type the base is assignable to. Nothing is assignable to a
  refinement without a cast, a passing literal, or a narrowing.
- **Casts**: `x as R` is accepted from `R`'s base and from any
  refinement of that base (through the base). Where the base is itself
  a refinement, `type Even = Positive where (…)`, a cast is also
  accepted from the base of that one, and checks both predicates, the
  one nearest the plain type first: `n as Even` checks `Positive`'s and
  then `Even`'s. A value of any other type is cast to the base first,
  `(wide as i32) as Positive`, and the error says so. That includes a
  value that is copied to become a value of the base. A record type is
  closed, so a `{lo: i32, hi: i32, tag: i32}` is no `{lo: i32, hi: i32}`,
  and a cast to the narrower type makes a new record with those two
  fields. A tuple `(Bird, i32)` becomes a `(Named, i32)` by a copy that
  packs the element into the interface. The predicate is compiled for
  a value of the base, so it can run only on the copy:
  `(tagged as {lo: i32, hi: i32}) as Range`. A cast from a
  supertype of the base (`anyValue as NonEmpty`) is not built: it would
  be the cast to the base and then the check. `r as Base` is a no-op
  and the lint reports it as unnecessary, as it does for an upcast. It
  does not report `8080 as Port` or `let port: Port = 8080`, where the
  cast or the annotation is what gives the literal the type. A
  cast whose target only mentions a refinement
  (`xs as ImmutableArray<Positive>`) is an error, since it would check
  nothing.
- **Tests**: `x is R` takes the same operands and evaluates the same
  predicates, stopping at the first that is false.
- **No cast or test in a predicate.** A predicate cannot cast to a
  refinement or test for one. The checks of a cast are compiled where
  the cast is written, and a predicate that casts would make that
  recursive. A predicate over a refinement already has its base's
  predicate: `type Even = Positive where (…)`.
- **Narrowing**: `x is R` narrows a binding or an immutable member path
  to `R` on the true branch and does nothing on the false branch. A
  `requires (x is R)` narrows `x` to `R` in the body, as any `requires`
  narrows.
  [Narrowing a variable that can change](#narrowing-a-variable-that-can-change)
  says which bindings.
- **`match` arms**: `case R:` is the test `x is R` is, of the value
  matched. The arm is taken where the predicates hold, the matched
  binding is narrowed to `R` in the arm under the rule for `is`, and
  `case R as r:` binds the value as an `R`. The same pattern inside a
  tuple or record pattern tests that element or field:
  `case {port: Port as port}:`. The test takes nothing away from what
  the arms after it have to cover, since some values of the base fail
  it: `match (n) { case Positive: … }` over an `i32` still needs an arm
  for the rest. The exception is a value that already has the type
  `R`, which always passes, so an arm after `case R:` is then
  unreachable. A value whose type is not under `R` cannot be tested,
  as with `is`. In a `let` condition a name binds a variable, so there
  is no test there: write `if (x is R)`.
- **Literals**: a number, string or boolean literal in a position typed
  `R` has `R`'s predicate evaluated on it at compile time, and the
  predicates of the refinements under `R` first. A predicate that is
  false is an error at the literal, `0 is not of type 'Positive':
Positive requires (self > 0).` A predicate the evaluator gives up on is
  an error there too, and `as R` is the explicit form. See
  [The literal evaluator](#the-literal-evaluator). A record or tuple
  literal is not evaluated: `{lo: 0, hi: 1}` is a `Range` only after
  `as Range`, which runs the predicate. A copy with a field replaced,
  `{...range, hi: 0}`, is a new record of the base type for the same
  reason.
- **Contextual typing** of literals carries through: `let p: Positive =
5` and `half(5)` both type `5` as `Positive`, and so does a literal in
  an array or a record whose expected type has `Positive` in that place.
  A literal argument to an overloaded function is typed by the overload
  the call selects. Where one overload takes `Positive` and another
  `i32`, a literal selects the `i32` one, and a value of type `Positive`
  the other.

### Narrowing a variable that can change

A narrowing to a class, or away from `null`, is checked again where the
narrowed value is read: the read casts, and a value that changed in
between traps there. The checker relies on that. A closure, for
example, reads a `var` with the type it had where the closure was
written, though the closure may run after the variable is assigned.

A refinement is erased, so nothing checks it again at a read. The
narrowing has to be right by itself:

```zena
var n = start;
if (n is Positive) {
  let later = () => half(n); // Error: n is an i32 here
  n = 0;
  later();
}
```

So a `var` is narrowed to a refinement only where it cannot have
changed since the test, which is in the function that declares it,
when no closure assigns it. An assignment in that function is in the
flow graph and ends the narrowing, and nothing else can assign the
variable. In the other places the variable keeps its declared type:

- **In a closure.** The closure runs later. That holds for a test
  inside the closure too: the function that declares the variable can
  assign it while the closure waits at an `await`.
- **A variable that a closure assigns.** Any call may run that closure.
- **A `var` at the top level of a library.** Any call may assign it.
  That holds where the variable is imported too: an `export var` can
  be assigned by its own library and by every library that imports
  it. An imported `let` narrows.

A member path follows the variable it starts at: `reading.size`, with
`size` a field without `var`, narrows where `reading` would.

A `let` and a parameter cannot change, so they narrow everywhere, in
closures too.

The closure that assigns the variable can be written after the read.
It can then run before the read only if a loop takes the program back:

```zena
var reset = () => {};
for (let i in 0..3) {
  if (n is Positive) {
    reset();
    total += half(n);
  }
  reset = () => { n = 0; }; // Error
}
```

The checker has typed the read by the time it gets to the closure, so
the error is at the closure: `This closure assigns 'n', which the loop
it is in reads as 'Positive'.` It is reported only when the read and
the closure are in one loop that was opened after the variable was
declared. A variable declared in the loop is a new variable on each
pass.

The same rule covers the other way a `var` gets a refinement from the
flow: a variable declared `String | null` and assigned a `NonEmpty`
reads as `NonEmpty` until it is assigned again. A variable declared
`NonEmpty | null` and narrowed to `NonEmpty` gains nothing that needs
the rule, since every value it can hold passed the predicate.

Kotlin's smart casts have the same limits for a `var`, for the same
reason.

### The literal evaluator

The evaluator computes what the program would compute for the literal,
or gives up. It never guesses: accepting a literal that the predicate
was not evaluated for would make a value of the type that nothing
checked.

It evaluates:

- `self`, which is the literal;
- integer, string and boolean literals;
- a top-level `let` with no type annotation whose initializer is a
  literal, in this library or imported, so that `self <= MAX_WIDTH`
  works with `let MAX_WIDTH = 64;`. The scope pass records such an
  initializer for the checker to find;
- `!`, unary `-`, `&&` and `||` (the right operand only when the
  program would run it), the comparisons, `==`, `!=`, `+`, `-`, `*` and
  `%`.

It gives up on everything else: a call, a member access (`self.length`
included), a cast, a floating-point number, `/`, a hexadecimal, binary
or octal literal (a bit pattern, whose value depends on its type), and
a `let` with a type annotation or a computed initializer.

It also gives up where the program's arithmetic would wrap. An integer
has the type the checker gives it, and a result outside that type's
range is not evaluated:

```zena
type Small = i32 where (self * 1000000 > 0);

let a: Small = 5;    // accepted: 5000000 > 0
let b: Small = 5000; // error: the product leaves the range of i32
```

At run time `5000 * 1000000` wraps to a negative `i32`, so the
predicate is false for `5000`. The evaluator does not model the wrap.
It refuses, and the error says why. Arithmetic on two literals, as in
`self > 5 - 10`, has to fit `i32` whatever type its context gives it,
since a result that fits `i32` is the same number in every integer
type.

## Running

The cast is the check. `x as R` compiles to `R`'s predicate on `x`, a
branch, and on the false side a call to `$contractFailed`, exactly the
shape a contract clause compiles to (contracts.md, "The check"), with
the message `Positive requires (self > 0)`. An `is R` compiles to the
predicate alone. Everything else about a refinement compiles to nothing:
its values are its base's values, and its types are erased to the base
before code generation, as distinct types are.

### `spec` refinements

A `spec` clause is one the compiler must prove at compile time
(contracts.md, "Kinds of clause"). A refinement can be marked the same
way:

```zena
static type Port = i32 where (self > 0 && self < 65536);
```

The marker restricts the predicate, not the casts. A `static`
refinement's predicate is limited to what the prover can reason about:
today the literal evaluator's subset of the language, comparisons and
arithmetic on `self` and literals, and `self.length` on a string; with
[pure-functions.md](./pure-functions.md), calls to pure functions whose
bodies are in that fragment. A predicate outside it is an error at the
declaration.

Casts to it behave as casts to any refinement. `x as Port` is free when
the compiler can show the predicate holds for `x`, and checked at run
time when it cannot; `is Port` tests and narrows. Run-time values enter
the type the same way they enter `Positive`: `parsed as Port` checks
`parsed` and throws when it is not a port, and `if (parsed is Port)`
tests it. Nothing is gained by refusing the cast, since the author who
writes it has asked for exactly the check it inserts, and refusing it
would make `static` types behave differently at the one place most
programs meet them, where input arrives.

What the restriction buys is that the type is usable wherever a proof
is demanded. A `spec` clause, or a cast the verifier is asked to
discharge, can mention `Port` because the prover understands its
predicate, which it cannot promise for a predicate that calls a
function. And a cast whose operand the compiler knows is decided at
compile time: `8080 as Port` is proved by evaluation, and `70000 as
Port` is an error, not a throw, for a `spec` refinement as for an
ordinary one whose predicate the evaluator happens to cover. Today the
prover is constant evaluation, so proofs come from literals and from
values already typed `Port`; a configuration record whose fields are
`Port`s is checked when it is written down, and `parsed as Port` keeps
its run-time check. When the verifier arrives,
`if (p > 0 && p < 65536) { return p as Port; }` is proved from the flow
and the check goes away.

|                                                | any refinement              |
| ---------------------------------------------- | --------------------------- |
| `x as R`, `x` not proved                       | checked at run time; throws |
| `x as R`, `x` proved (literal, flow, verifier) | free                        |
| `x as R`, `x` a literal that fails             | error                       |
| `if (x is R)`, `case R:`                       | tests and narrows           |

`static` changes none of these rows. It changes which predicates the
type may have, so that the first row can become the second wherever a
proof is possible, and so that a `spec` clause may speak of the type.

A `debug` modifier on a refinement is not in this design. A type whose
casts are skipped in some builds is a claim the type system would then
rely on without evidence, in exactly the builds that run.

### The host

A program's host is the code outside its module: the JavaScript that
instantiates the module, or the runtime that calls a component's
exports. The compiler does not check the host, and a refinement type is
erased, so the host sees the base type.

```zena
type Positive = i32 where (self > 0);

export function half(n: Positive): i32 {
  return n >> 1;
}

@external("env", "count")
declare function count(): Positive;
```

A JavaScript host can call `half(-4)`, and the host's `count` can
return `-4`. Either way a value that fails the predicate has the type
`Positive`, and no cast ran. The body of `half` and the callers of
`count` rest on the predicate, and so does any proof the verifier makes
about them.

A value crosses to or from the host in three kinds of signature:

- the parameters and the result of an exported function of the entry
  library, which is the library a build starts from, and of its `main`;
- the type of an exported variable or accessor of the entry library;
- the parameters and the result of an `@external` function, in
  whichever library declares it.

The exports of any other library are not the host's. Only the entry
library's exports become exports of the module, and a library is right
to export `half` to the programs that import it.

A build chooses what to do about a refinement type in such a signature,
with the option `--host-refinements` of `zena build` and `zena run`:

- **`refuse`**, the default. The build fails, with an error where the
  type is written. The author writes the base type in the signature and
  casts inside, `n as Positive`, which puts the check where the value
  arrives.
- **`trust`**. The build goes on, and the program rests on the host
  passing and returning only values that the predicates hold for. A
  program already rests on the host for everything else an `@external`
  declaration says.
- **`check`**. The module runs the predicate on each value the host
  hands it, as a cast written there would. A value that fails stops the
  call with the cast's error, `Positive requires (self > 0)`. A
  refinement type inside another type is still an error, as under
  `refuse`.

Under `check`, with the example above, `half(-4)` from the host throws
before the body of `half` runs, and a call of `count` throws when the
host returned `-4`. Where the check is, for each kind of signature:

| The host hands over                     | The check is                                      |
| --------------------------------------- | ------------------------------------------------- |
| An argument of an exported function     | at the entry of the function                      |
| A value written to an `export var`      | in the variable's `set:` export, before the store |
| A value written to an exported accessor | at the entry of the setter                        |
| The result of an `@external` function   | after the call, in a function made for it         |

A value the module hands to the host needs no check: the result of an
exported function, an argument of an external function, a variable the
host reads.

Three things follow from how exports are compiled:

- **The program's own calls run the check too.** The function the host
  calls is the function the program calls, so the check of an argument
  is in the function's body. A call from inside the program passes it,
  and costs the comparison. The alternative is a second function for the
  host that checks and then calls the first. It was not built because
  every other step that reads the module's exports, the component
  adapters among them, would have to learn which of the two is which.
- **An exported function with such a check is not split by argument
  explosion** (argument-explosion.md), which would move its body, and
  the check with it, into a function the host does not call.
- **The program calls the made function for an external function**,
  directly and as a function value, so no call reaches the import
  without the check.

Only a value whose type is the refinement type itself, or a plain alias
of it, is checked. A refinement type inside another type is an error
under `check`, in both directions:

```zena
export function first(values: FixedArray<Positive>): i32 { … }  // error
export function all(): FixedArray<Positive> { … }               // error
```

Checking `values` at the entry would be a walk of the array, and it
would not be enough. A `Positive` is an `i32` in the module, so
`FixedArray<Positive>` and `FixedArray<i32>` are one type there. The
host can keep the array that `all` returned, pass it to another export
that takes a `FixedArray<i32>` and stores -1, and the program then
reads a `Positive` that is -1. A callback is refused for the reason
given below for `refuse`.

What is decided about the rule:

- **A build asks, and a check does not.** A check alone has no host.
  An editor checks each open library as if it were an entry library, so
  an error from the type checker would appear on `half` in a library
  that only programs import. `zena build` and `zena run` report the
  error. `zena check`, `zena lint` and the language service do not.
  The rule is `refinementsAtHostBoundary` in
  `packages/compiler/src/lib/analysis/host-boundary.zena`, which the
  build driver calls after the check.
- **Under `refuse`, a refinement anywhere in the signature counts**,
  inside another type too: an element of an array, a field of a record, a parameter or
  the result of a callback. A callback is why the rule does not stop at
  parameters. An `@external` function that takes
  `(n: Positive) => void` hands the host a function, and the host calls
  the function with any `i32`.
- **A generic function is passed over.** The module never exports one.

The alternative to "anywhere" is to refuse a refinement only where the
host supplies the value: a parameter of an export, the result of an
external function, and the reverse inside each callback type. The
result of `half` could then be a `Positive`. That is sound and accepts
more programs. It is not what `refuse` does, because the rule would
have to be explained by direction, and the fix it saves is writing the
base type as the result. `check` does accept a `Positive` result.

Not covered by `refuse` or `check` yet, and so the same as `trust`
today:

- the methods and fields of a class that the entry library exports,
  which the host can call when the build makes exported classes into
  JavaScript classes (`--js-prototypes`);
- a resource of a component's world, whose methods the host calls.

## The verifier's obligations

With refinements in place, a verifier has three kinds of obligation,
and they are the whole list:

1. **A cast `x as R`**: show that `R`'s predicate holds for `x` at that
   point, from the types in scope and the flow that reaches it. Proved,
   the cast's check is deleted. Not proved, the check stays, unless the
   cast is inside a `spec` clause, where it is an error like the rest
   of the clause.
2. **A `spec` clause**: show that it holds. There is no check to
   delete; a failure is an error.
3. **An unmarked clause**, when asked: as a cast, show it and delete its
   check.

What is built of the first: a cast's check is a clause check of the
function the cast is in, and `zena check --verify` asks about it as it asks
about an `ensures`, and prints the result at the cast. A cast that is
not proved is no fault, whatever
values fail it, because the cast is how a program asks whether a value
passes. Past the cast the predicate is supposed, as past any clause
the program checks. A proved cast still has its check, because a build
does not run the verifier yet.

Every call in a body contributes an assumption and nothing else: its
arguments' types are what the callee requires, and its result's type is
what the callee ensures. That is the modular verification SPARK and
Liquid Haskell do, and refinement types are why it is modular.

The assumptions are built for a function's parameters and for every
value of a refinement type that a body reads:

```zena
function half(n: Positive): i32
  ensures (result >= 0)
{
  return div(100, n);
}

function share(server: Server, source: Source): i32
  ensures (result >= 0)
{
  return div(source.next(), server.port);
}
```

The verifier proves the first clause from `n > 0`, as if `half` had
`requires (n > 0)`. No caller is asked anything, since the checker
already refused a call that passes a plain `i32`. It proves the second
from the types of `source.next()` and `server.port`, both `Positive`:
nothing else says what a call through an interface returns, or what a
record that the function was handed holds.

A predicate over a record or a tuple is a fact about the value's
fields or elements. With `range: Range`, the verifier proves
`ensures (result)` for `return range.lo <= range.hi;`. It does not
prove `ensures (result >= 0)` for `return range.hi - range.lo;`, and
is right: with `lo` far below zero and `hi` far above, the difference
overflows an `i32`.

In the verifier's compile, lowering emits the predicate of each such
parameter at the function's entry, and the predicate of each such
value where the expression that gives it is lowered, and records each
as a clause check of that parameter or expression
(`lowerRefinementFact`, `IrClauseCheck.subject`). The verifier
asks nothing about a check of that kind, and supposes its predicate
from there on as it supposes a `requires` that the program checks. A
build emits nothing. The predicates are the ones of the declared type:
for `type Even = Positive where (…)`, both.

A value gets the fact where it is read, whatever gave it: a call's
result, a field, an element of an array, a variable of the library,
the value of an `if` or a `match`, a name that a pattern bound. Four
kinds of expression are left out, because their value is known to pass
without a fact. A literal was evaluated by the checker. A cast ran the
predicate just before. An assignment's value is the value assigned. A
parameter that cannot be assigned got its fact at the function's
entry. A `var` gets the fact at each read: it may be a loop's
variable, and the verifier knows nothing of a loop's variable at the
start of a turn but what an invariant says.

The type is the one the checker found for the expression. For an
operand of a built-in operation that is not the node's type any more
([Values and subtyping](#values-and-subtyping)): `server.port + 1`
reads `server.port` as an `i32`, and its node says `i32`. The checker
keeps the refinement type beside the node for the verifier's compile
(`SemanticModel.valueTypeOf`).

No fact is emitted while a fact's own predicate is lowered. A
predicate can call a function whose result has the predicate's type,
as in `type Capped = i32 where (self <= cap())` with
`cap(): Capped`, and the fact for that result would be the predicate
again without end.

Nothing is to prove where a value of a refinement type is stored or
returned. The checker refuses `this.port = n` and `return n` for an
`n` that is a plain `i32`, so every value that reaches a field, an
element or a `return` of the type came from a cast, a test, a literal
or another value of the type. That rule is what the facts rest on.

A value whose declared type is a type parameter bounded by a refinement
(`T extends Positive`) gets its bound's predicate(s) as facts in the generic
body. An unconstrained type parameter `T` has no predicate of its own when the
generic is verified once: the caller still gets the fact for what the generic
returns at a refined instantiation (`ports[i]` is a `Positive` where `ports`
is a `FixedArray<Positive>`).

The facts rest on every value of the type having passed the predicate.
An argument from outside the program is checked at the boundary under
`--host-refinements check` (#1727), and a cast (`as T`) or test (`is T`)
against a type parameter instantiated with a refinement type evaluates
its `where` conditions at the specialization (#1734).

The theory is wasm's: `i32` arithmetic wraps, so the solver reasons in
bit-vectors, and answers questions about the code that runs.
[verifier.md](./verifier.md) is the verifier's design.

## Alternatives considered

### Anonymous refinements in annotations

`function half(n: i32 where (self > 0)): i32 where (self > 0)` would
spare a declaration. It raises the ambiguity contracts.md avoided: a
return type followed by `where (…)` and then `{` or `=>`, and a
parameter type followed by one and then `,`. The parentheses would
keep it parseable, but an unnamed refinement has no identity to reason
about, no name in a message, and no place for a doc comment. Declaring
it is the better default, and a `where` on a parameter can be added
later as sugar for a declaration if it earns its place.

### Structural identity

Two refinements with the same base and predicate could be the same
type. Deciding that means deciding predicate equivalence, which is the
verifier's problem, and settling for textual equality would make
`self > 0` and `0 < self` different types anyway. Nominal identity is
what distinct types already do, and casts between refinements are
checked, so nothing is unsound in the meantime.

### Implicit checked conversion

`let p: Positive = n;` could insert the check. Zena has no implicit
coercion and no unchecked cast, and a conversion that can fail at run
time should be visible where it is written, as a downcast is. The cast
stays explicit; the verifier makes it free, not invisible.

### `where` on a class declaration

`class Interval where (self.lo <= self.hi)` would make the predicate an
invariant of every instance. That is a class invariant, which belongs
to contracts rather than types: one over mutable state has to be
checked after every mutation, not at a boundary. Its design is
[class-invariants.md](./class-invariants.md), which declares it as a
member, `invariant (this.lo <= this.hi);`.

### The name `self`

`self` is new as a name. `this` means the receiver and would read as a
method's; `it` and `$` (the pipeline placeholder) were considered and
are either foreign or taken. `self` is contextual inside `where` only.

## Open questions

- **The literal evaluator.** How much more of a predicate the checker
  should evaluate on literals. What is built covers `Positive`,
  `Percent`, ranges, and `Width`, the width of a bit-vector in
  `packages/smt/src/sort.zena`. Not built: floating-point numbers
  (the evaluator would have to round as the program does, at `f32` as
  well), a string's length, and calls to pure functions. For a
  `spec` refinement this subset is also the whole predicate language
  until the verifier widens it.
- **Narrowing from a predicate's own text.** `if (x > 0)` could narrow
  `x` to `Positive` without a cast if the checker matched the condition
  against the predicate. It is a small verifier, and the real one
  subsumes it; the question is whether a syntactic version is worth
  having first.
- **A `var` from a refinement's value.** `var n = p;` gives `n` the
  type `Positive`, so `n += 1` is an error. A `var` already widens a
  literal type to its base (`var x = true` is a `boolean`), and it
  could widen a refinement the same way. Against it: `var best = p;`
  followed by `best = q;` keeps the refinement today, and would lose
  it.
- **Refinements inside patterns.** `case {lo: Positive}:` tests the
  field, because a pattern inside a record or tuple pattern is checked
  and compiled as a pattern at the top is. Whether that should stay is
  open: it follows from how patterns are compiled, and no case for or
  against it has been made.
- **Pure methods.** Allowing a class method in a predicate needs the
  compiler to know it reads nothing mutable. Purity as
  [pure-functions.md](./pure-functions.md) infers it is that notion,
  and it has no modifier: a method with one body is inferred, and a
  method called through an interface is never pure. What is open here
  is whether predicates need a way to declare such a method pure
  (pure-functions.md, "Open questions").
- **Interaction with `inline`.** An `inline (i32, i32)` is a tuple with
  a representation; whether `type Sorted = inline (i32, i32) where (…)`
  keeps the inline representation, or whether `inline` applies to a
  refinement of a tuple, follows the rules in inline-parameters.md and
  is not yet written down. Such a type is an error today.
- **A record type with `...`.** `{lo: i32, ...}` stands for every
  record type with a field `lo`, and a value of it is held with the
  fields of whichever of those it was made as. A predicate over it
  would be compiled once for each. Such a type before `where` is an
  error today.
- **A cast from a record with more fields.** `tagged as Range` could
  mean the copy and then the check, as the two casts written out do.
  It is an error today, which keeps the copy visible. The same
  question for a tuple whose element is packed into an interface.
- **A record literal where a refinement is expected.**
  `let unit: Range = {lo: 0, hi: 1};` could be evaluated at compile
  time, as a number literal is, once the evaluator reads fields.

## Implementation steps

1. The declaration: `type R = Base where (…)`, parsed, with `self`
   bound, the predicate checked as a clause condition, and the
   stability rule for the base and the paths the predicate reads.
   **Built**, for a base that is a number, a boolean, a `String`, an
   enum, a record or a tuple (step 5), or a distinct type or a
   refinement over one. The predicate is
   a contract clause of its own kind (`ContractKind.Where`), so that a
   cast can compile to the check a clause compiles to. The stability
   rule is the purity analysis's (pure-functions.md): the predicate
   must be pure, which means that it changes nothing and reads no
   variable, field or element that can change, in itself or in what it
   calls. The formatter prints the clause.
2. Subtyping to the base; `as R` as a checked cast compiled through the
   clause check; `is R` as a test; erasure to the base in codegen.
   **Subtyping to the base and erasure are built.** Assignability has
   the one-directional rule, and the checker gives each operand of a
   built-in operation its base type (`checkOperand`), on the operand's
   node as well, so that lowering compiles `p + 1` as it compiles an
   `i32` addition and needed no change. **The cast and the test are
   built.** The checker records on the cast or the test which
   predicates it runs (`refinementChecksFor` in
   `checker/relations.zena`, `SemanticModel.refinementChecksOf`).
   Lowering compiles each as a clause check with `self` bound to the
   operand (`lowerRefinementChecks` and `lowerRefinementTest` in
   `codegen/ir/contracts.zena`), and records a cast's check with the
   function's other clause checks, which is how the verifier sees it.
   Reachability follows what a predicate calls from each cast and test
   that is reached (`noteRefinementChecks`), since a predicate is in no
   function's body.
3. Narrowing from `is R`, in `if`, `requires` and `match`. **Built.**
   The flow graph narrowed on `is` already. What was added is the rule
   for a `var`
   ([Narrowing a variable that can change](#narrowing-a-variable-that-can-change);
   `#keepsRefinement` in `checker/context.zena`). For a `match` arm the
   checker records the predicates on the pattern's name, as it does on
   a test (`checkRefinementPattern` in `checker/patterns.zena`), and
   lowering compiles the pattern's test from them (`lowerPatternTest`
   in `codegen/ir/patterns.zena`).
4. Literals: the evaluator for numeric and string predicates, and
   contextual typing. With it, `static type`: the predicate restricted
   to the evaluator's subset. **The evaluator and contextual typing are
   built** (`checker/refinement-literals.zena`, called from
   `checkExpression`), for integers, strings and booleans, and for a
   literal as the operand of a cast: `8080 as Port` has no check at
   run time, `70000 as Port` is an error, and a literal whose predicate
   the evaluator gives up on keeps the cast's check. `static type` is
   not built.
5. Records, tuples and immutable classes as bases; generic refinements.
   **Records and tuples are built**: a record type that names all its
   fields and a tuple that is not `inline`
   (`isRefinableBase` in `checker/declarations.zena`). Lowering needed
   no change, since a record's or a tuple's refinement is erased to the
   record or the tuple. What the checker added is that a pattern and an
   index read such a value as its base, and that a cast, a test or a
   `match` arm runs a predicate only on a value held as the base
   (`isReadAs` in `checker/relations.zena`). The adaptation that copies
   a wider record or packs a tuple's elements is applied after the
   cast's own lowering, so the predicate would otherwise read the value
   before the copy. Classes, the array types and generic refinements
   are not built.
6. Structural subtyping, `distinct`/`opaque` barriers, unannotated
   `var` widening, and specified local flow rules. **Built.**
   `checker/refinement-subtyping.zena` checks structural implication
   between plain `where` refinements; `checker/refinement-flow.zena`
   collects predicate facts from `FlowPredicate` and `FlowMutation`
   nodes (`analysis/flow.zena`) across guards, early exits, contracts
   (unmarked and `spec`), class invariants, `var` bindings, array
   index bounds, non-wrapping arithmetic, counted loops, pure calls,
   and string concatenations. Built-in immutable views
   (`StringUtf8View`, `StringUtf16View`) are recognized as pure in
   `analysis/purity.zena` so `where` clauses can inspect
   `self.utf8.length` and `self.utf16.length`.
7. The formatter, the language reference and the website. **Built for
   what the steps above built**: the formatter prints the clause, and
   the language reference, the website's page on type declarations, its
   quick reference and the skill for agents (`skills/zena`) describe
   the declaration, casts, tests, narrowing, literals and specified
   flow rules.

Each step lands with portable tests; the first two are enough to write
`Positive` and use it across a program.
