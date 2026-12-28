# Pure functions

Status: **Partly implemented.** Inference, and the check on `static`
clauses and `old`, are in the compiler
(`packages/compiler/src/lib/analysis/purity.zena`), and so is the
`readonly` modifier with its rules for interfaces and overrides. The
rules for getters, `==` and `hashCode`, the evaluator and the hover are
not; see [Implementation steps](#implementation-steps).

A pure function is one the compiler may reason about as a mathematical
function: its result depends on its arguments alone, and calling it
changes nothing.

```zena
function isPort(n: i32): boolean {
  return n > 0 && n < 65536;
}

type Port = i32 where (isPort(self));

function listen(port: i32) spec requires (isPort(port)) { ... }
```

The compiler infers purity from a function's body: `isPort` reads only
its parameter and calls nothing, so it is pure, and the predicate and
the `spec` clause may call it. A pure function may be called from the
places where the compiler has to do more than run code: `static`
contract clauses, which are proved rather than checked at run time
([contracts.md](./contracts.md), "Kinds of clause"); the predicates of
refinement types ([refinement-types.md](./refinement-types.md)); and
`old(…)` in a postcondition.

A weaker promise is needed far more often: that a call changes
nothing, whatever it reads. A method that returns an array's length is
not pure, since the length can change, and calling it still leaves the
program as it was. That promise has a modifier, `readonly`, for the
places where the compiler cannot see the body. This document sets out
the two properties, how they are inferred and where one is declared,
what they unlock, and why it is purity and not compile-time
evaluation.

## Why purity

A `spec` clause is proved, not run. When `listen` says
`spec requires (isPort(port))`, the compiler has to show the
condition for every call, with `port` unknown, and it can only do that
by unfolding `isPort`: reasoning about its body with `n` standing for
the argument. That is possible only when the body means the same
thing every time it is called, which is what purity guarantees.
Constant evaluation, the first prover, is the special case where the
argument is a literal: unfolding `isPort(8080)` is running it. So the
one property the compiler needs is that the function has no effects
and reads nothing that can change; being evaluable at compile time
follows from it.

The same property is what a refinement predicate needs.
refinement-types.md allows a predicate to call methods only on
immutable values, because the checker cannot see from a signature
whether a method reads mutable state, and leaves "a notion of a pure
method" as an open question. Purity is that notion: a class method the
compiler knows to be pure may appear in a predicate, and the stability
rule (refinable means immutable in what the predicate reads) extends
through the call to what the method reads.

Dafny separates `function` (pure, usable in specifications) from
`method`; SPARK has expression functions and `Pure` aspects; Liquid
Haskell reflects a pure Haskell function into its logic. Each of them
found that the specification language and the programming language can
be one language, with purity as the border between them.

## Two properties

A program states two things about a function, and one is a case of the
other:

| property      | the body                                                                                       | who needs it                                                                    |
| ------------- | ---------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------- |
| **read-only** | reads anything; writes nothing that existed before the call; has no effect outside the program | `spec` conditions, `old`, getters, `==`, `hashCode`, the verifier at every call |
| **pure**      | read-only, and reads nothing that can change                                                   | predicates of refinement types, evaluation at compile time, memoization         |

A read-only function leaves the program as it found it. Its result can
still differ from one call to the next, because what it reads can
change in between: `index < this.length` on a growable array is
read-only and not pure. That is what a condition on a mutable object
looks like, as a Dafny function with a `reads` clause is, and it is
the property most of the language asks for.

A pure function is referentially transparent: its result is a function
of its arguments' immutable contents, so a call can be replaced by its
value, evaluated at compile time, memoized or reordered.

Read-only has a modifier, `readonly` ([Declaration](#declaration)).
Pure has none. The compiler infers it and demands it where it is
needed, which so far is a refinement type's predicate, whose body the
compiler always has.

Two more notions are the compiler's own, and no program states them:

- **Effect-free.** A body that reads and writes nothing but its
  parameters, what they reach, and what it allocates.
  `GrowableArray.push` is effect-free: it writes through `this` and
  touches nothing else. The analysis needs this to let a pure function
  call `push` on an array it has just allocated
  ([Calls and fresh objects](#calls-and-fresh-objects)). Macros and
  dead-code elimination want something like it, and each will say what
  it needs in its own design when it is built
  ([macros.md](./macros.md),
  [dead-code-elimination.md](./dead-code-elimination.md)).
- **A function the prover can unfold.** A pure function that
  terminates and uses only what the solver understands. The prover
  decides that from the body ([Evaluation and proof](#evaluation-and-proof)).

Earlier versions of this document made these four into three grades
with a keyword for the strictest. One modifier for the promise that is
asked for most is less to learn.

## Inference

Whether a function is read-only or pure is a fact about its body, and
the compiler computes both in one pass: a function is pure when its
body follows [the rule](#the-rule) below and every function it calls
is pure, or effect-free where the rule allows. The computation is
a walk of the body and a fixpoint over the callees, in the shape of the
capture analysis (`analysis/capture.zena`); a cycle of recursive
functions is assumed pure while it is being decided and demoted if any
member turns out not to be. The answer is remembered per function and
asked for on demand: when a `spec` clause or a
predicate calls `isPort`, the checker walks `isPort`'s body then, which
lazy body checking ([lazy-body-checking.md](./lazy-body-checking.md))
already allows, and the same on-demand walk is what the evaluator
needs. The clauses of a compilation are judged after every library in
it is checked, since a body a clause calls may be in a library that
is checked later, and an incremental check judges them again each
time, without checking their libraries again: a body can change without
its library's export signature changing.

Two kinds of call cannot be inferred from the caller's side. A call
through an interface, or of a method a subclass can override, reaches
bodies the checker cannot enumerate without the whole program. It is
read-only when the member is declared `readonly`, or is one of the
members that are read-only without saying so
([Declaration](#declaration)), which obliges every implementation. It
is never pure, since nothing declares that. A call through a function
value reaches code the compiler does not see, so it is neither, until
function types carry the promise (see
[Open questions](#open-questions)).

The same answers are what the verifier asks at a call, and there they
are a summary of the callee: what it may write. For a function with
one body the summary is inferred, in another package as much as in
this one.

Inference means the standard library needs no annotation for its
functions to be usable in predicates and `spec` clauses: of its
roughly nine hundred top-level functions and a thousand methods, the
ones a predicate calls are pure already, and the compiler sees that.
The negative answer is as useful as the positive one, and the compiler
keeps the reason: _not pure: assigns `this.#count` (line 12)_, or _not
pure: calls `log`, which calls `print`, which writes to the console_.
That trace is the error a `spec` clause gets when it calls an impure
function, the language service's answer on hover over a function, and
the explanation a lint gives.

## Declaration

Where the compiler has a function's one body, it needs no declaration:
what the body does is inferred. A declaration is for a member with
many possible bodies, where a caller cannot know which one runs: a
method of an interface, and a method or accessor that a subclass can
override. There the promise has to be in the signature, and every
implementation and override has to keep it.

### `readonly`

`readonly` is a modifier in the position `async` takes, before
`function` on a declaration and before the name of a member:

```zena
interface Sequence<T> {
  readonly contains(value: T): boolean;
  readonly operator [](index: i32): T;
  push(value: T): void;
}

class Interval {
  var lo: i32;
  var hi: i32;
  new(this.lo, this.hi);
  readonly contains(x: i32): boolean { return this.lo <= x && x <= this.hi; }
}
```

The compiler checks the body against the promise with the same rule
that infers it, so a `readonly` body that assigns a field, or calls
something that is not read-only, is an error at that function, with the
trace. A `readonly` member of an interface requires every
implementation to be read-only, and a `readonly` method of a class may
be overridden only by a read-only one. The verifier uses the promise
at a call that dispatches: it keeps what it knew about mutable state
when the member is read-only, and forgets it otherwise
([verifier.md](./verifier.md), "What a call may write").

A method that is inferred read-only and does not say so may be
overridden by one that is not, and a call through the superclass type
is then not read-only.

`readonly` is a contextual keyword. It is read as a modifier only
directly before `function`, or before a member's name in a class or
interface body, so a variable or field named `readonly` keeps working.

### Members that are read-only without saying so

Some members make the promise by what they are:

- **A getter.** Reading `x.length` looks like reading a field, and a
  class can turn a field into a getter, or a subclass override one with
  the other, without its callers knowing. So a getter is read-only by
  default, checked as a `readonly` method is. A field's own read
  changes nothing by nature, and with this rule the accessor that
  replaces it changes nothing either.
- **`operator ==` and `hashCode`.** Collections call them implicitly
  and repeatedly, and a table whose keys' hashes change under it is
  broken. Both are always read-only, with no way to opt out.

A getter that has to change something says so with `mutating`, as
Swift spells it:

```zena
class Visits {
  var #count: i32 = 0;

  next: i32 {
    mutating get {
      this.#count += 1;
      return this.#count;
    }
  }
}
```

Counting reads, filling a cache on first use and logging are the uses.
A `mutating` getter is an ordinary method to the analysis: the
verifier forgets what such a method may write.

A getter that is not `mutating` can be overridden only by one that is
not, as a `readonly` method can. A field can be overridden by any
accessor, a `mutating` one included: an accessor in place of a field is
part of how fields work in Zena, and this design does not narrow it.

That has a cost, which is written down here and not prevented. Reading
a field counts as read-only. Where a subclass overrides the field with
a `mutating` getter, code that reads it through the superclass can
change something after all:

- A whole-program build is unaffected. The compiler sees the override
  and lowers the read as a call of the getter, and the verifier treats
  it as one.
- A `readonly` member or a getter that reads the field passes its
  check, and in such a program a call of it can change something. A
  `spec` condition that reads the field passes its check too. No
  build runs a `spec` condition, so there the cost is to its proof
  alone.
- A proof made for a package alone, for every program that uses it,
  does not hold for a client's subclass that does this
  ([verifier.md](./verifier.md), "A verified package").

A `#` field, and a field that is `final` once that stops an override
(#1409), cannot be overridden at all, so none of this touches them.

### Arrow functions

Arrow functions are not marked. They are values, and a call through a
function value is a call to code the compiler does not see, so a
read-only function cannot call one. It may take a function-typed
parameter only to return it or store it in its result. Function types
do not carry the promise in this design; see
[Open questions](#open-questions).

### Which interfaces promise

A `readonly` member of an interface binds every class that implements
it, for good. So the promise goes on an interface only where no
implementation should ever want out of it.

`Map` and `Set` do not make it. A map that counts
its lookups, or that computes a value on the first `get` and keeps it,
is a reasonable `Map`, and `readonly get` on the interface would rule
it out. `Array` keeps the promise on its index read, its slice and
`contentEquals`: methods that take an `Array` and read it, as
`contentEquals` and `String.fromParts` do, could not be known to
change nothing without it.

What says a lookup changes nothing, then:

- **The class.** `HashMap`, `OrderedMap`, `HashSet` and
  `OrderedHashSet` declare their lookups `readonly`, which holds a
  subclass to it too. A value held as the class is known.
- **A stricter interface.** An interface that extends another can
  restate a member as `readonly`. A function that needs the promise of
  whatever it is handed takes that interface, and a class that
  implements only the plain one cannot be passed to it. The error for
  a counting map is then at the call that passes it.
- A call through an interface that says nothing is an effect, as a
  call of a function value is.

Considered and turned down, for a call through an interface that makes
no promise:

- **Judge it by every class in the compilation that implements the
  interface.** One counting map anywhere in a program would then make
  every `spec` condition and `readonly` body that looks a `Map` up
  through the interface an error, far from the class that caused it.
- **The same after reachability**, by the classes the program uses as
  the interface. That leaves out a class that is loaded and not used.
  It does not help the program that uses its counting map, which is
  the one that wrote it. The answer would also differ between two
  programs for one library function, and a library by itself has no
  program to ask.

A requirement written where it is needed, without a named interface,
is under [Open questions](#open-questions).

### Across packages

Under the rule that only contracts cross a package boundary
([checks-and-proofs.md](./checks-and-proofs.md#packages)), purity
inference stays within a single package. A function in another package
called from a `spec` clause must declare `readonly` in its signature
rather than having the compiler peek into the dependency's body.

Today's compiler still infers cross-package purity from dependency
bodies while the verifier is being built; switching cross-package
callers to require `readonly` removes the body-peeking instability
where an internal change in a dependency (such as adding a log line or
cache) breaks a consumer's build.

### The hover

The language service shows the answer on hover over a function or
method: _pure_, _read-only_ or neither, inferred or declared, with the
trace. A function's author sees why it could not be called from a
predicate before writing the predicate.

## The rule

One walk of a body records four facts about it, each with the first
place the walk found it:

| fact             | the body                                                                                                                                                                                                               |
| ---------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **effect**       | changes something outside its arguments, or does something the analysis does not follow: assigns a module or static variable, calls a host function, a function value or a method through an interface, awaits, yields |
| **state read**   | reads a module or static `var`, or a module-level value that can change, such as a module `let` that holds an array                                                                                                    |
| **write**        | assigns a field or an element of an object that existed before the call                                                                                                                                                |
| **mutable read** | reads a `var` field, or an element of an array that can change, of an object that existed before the call                                                                                                              |

A body with no effect and no write is **read-only**: it changes
nothing, which is what a `spec` condition, the argument of `old`, a
getter and a `readonly` member need. A body with none of the four is
**pure**. A body with no effect and no state read is **effect-free**,
which the next section uses. A module `let` of an immutable type, a number or a `String`
or a record of them, is a constant, and reading it is none of the four.

### Calls and fresh objects

A call gives the calling body the callee's effect and state read. The
callee's write and mutable read are about the objects it was handed,
so whether they are the caller's depends on what the caller handed
over:

```zena
function squares(n: i32): GrowableArray<i32> {
  let out = new GrowableArray<i32>();
  for (var i = 0; i < n; i += 1) {
    out.push(i * i);
  }
  return out;
}
```

`push` writes through `this`. Here `this` is an array `squares`
allocated, which no caller has seen, so `squares` is pure. With a
parameter `items`, `items.push(x)` is a write.

The walk tracks which locals hold **fresh** objects: a `let` local
bound to a `new` expression, an array literal or an array allocation.
A `var` local is never fresh, since it can be reassigned to alias a
parameter, and a call's result is not fresh, since a function may
return an object it did not allocate, such as a module `let`. A value
is **detached** when the caller cannot reach it by another path: a
value of an immutable type, an allocation whose arguments are
detached, or something reached from a fresh local. An assignment to a
field or element of a fresh local is not a write, and a call whose
receiver and arguments are all detached takes on neither the callee's
write nor its mutable read. So a pure function may hand a fresh array
to a helper that fills it.

A fresh object can come to hold something the body did not make:

```zena
function clobber(items: FixedArray<i32>): boolean {
  let holder = new Holder(items);
  holder.items[0] = 0; // the caller's array
  return true;
}
```

`new Holder(items)` is not detached, because `items` is not. When a
body binds a fresh local to an allocation that is not detached, or
stores a value that is not detached in an object it allocated, the
walk counts only the fresh locals themselves as the body's own, in the
whole of that body: `holder` is, and `holder.items` is the caller's.
This is coarser than tracking which local holds what: one such store
anywhere in a body makes every path through every fresh local of that
body the caller's.

A callee can also reach module state by itself:

```zena
let shared = new Counter();

function plant(slot: Slot): void {
  slot.counter = shared;
}

function planted(): boolean {
  let slot = new Slot();
  plant(slot);
  return slot.counter.increment() > 0; // increments `shared`
}
```

`plant` has a state read and a write, and its verdict does not say
whether it wrote the module's object or stored it in what it was
handed. So at a call that hands over only detached values, a callee
with both a state read and a write counts as an effect of the caller.
The cost is a function that reads a module-level table and fills an
array it was given: calling it is an effect even with a fresh array.
For the same reason a `new` expression is detached only when the
constructor has no state read.

A constructor's body is walked with `this` as an object the body
allocated, which is what the usual initializer list assigns.

### What the analysis does not follow

Each of these is recorded as an effect, or as the fact named, where a
finer analysis could show there is none:

- A call through a function value, and iteration with `for`/`in` over
  anything but an array or an `i32` range, which calls the iterator
  through an interface.
- A use through an interface of a member the interface does not
  promise is read-only. One it does promise is followed by the
  promise: a `readonly` method or operator, a getter that is not
  `mutating`, and a field. Such a use reads what can change and
  changes nothing. A member used on a value of a type parameter is
  looked up on the parameter's bound, and a method called on an array
  on the class that backs it. In the standard library `Array` marks
  its index read, its slice and `contentEquals` `readonly`; `Map` and
  `Set` mark nothing, and their classes mark their lookups
  ([Which interfaces promise](#which-interfaces-promise)).
- The `to_string` intrinsic on a value of a type parameter, which
  calls a method the analysis cannot name. So a template literal that
  formats a value that is not a number, a `boolean` or a `String` is
  an effect. The `eq` and `hash` intrinsics are not, and neither is
  `==` on values of a type parameter, an interface or a union:
  `operator ==` and `hashCode` are read-only for every class, so a
  lookup in a `HashMap` changes nothing.
- A write of linear memory, and growing it. A read of it, and of its
  size, is a read of state that can change.
- A module variable a function fills on first use. Whoever calls the
  function sees one result, and the analysis sees an assignment.
- `items.push(shared)` on a fresh `items` makes `items` hold a value
  the body did not make, and the walk does not see through `push` to
  know it, so it counts as a write.
- In a constructor, a call of a method or setter on `this`, and an
  assignment to an element of one of its fields, count as writes.
- Destructuring a value whose type the analysis cannot name is a
  mutable read, and a destructuring assignment is a write.
- A field assignment that a subclass's setter overrides is counted as
  the field's own.
- Constructing an `Error` captures a stack trace, which is not counted.

For an inferred function, the first of each fact is kept as the
reason, for the trace. For a body that has to be read-only (a
`readonly` member, a getter, `operator ==`, `hashCode`), each write
and each effect is an error at the expression, naming what it writes
or calls. The checker applies the rule by walking the
body, which the clause checks already do for assignment and `await`
(`checker/contracts.zena`). A `requires` or `ensures` clause on a pure
function may call only pure functions as well, since the clause is
part of the function's meaning.

The fresh-local rule is a syntactic stand-in for escape analysis. It
covers building a result in a `GrowableArray` or a `StringBuilder`,
with or without a helper, and returning it, which is most of what a
pure function would want to mutate. What it gives up is listed under
[Open questions](#open-questions).

Throwing is allowed in both grades. A pure function that throws is partial, and the
prover treats a call that throws as a condition that does not hold.
Trapping arithmetic (`div` by zero, an out-of-range cast) is the same
case.

## Where purity is required

- **`spec` clauses.** The condition of a `spec requires`, `ensures`
  or `invariant` may change nothing: it may read fields, elements and
  module variables that can change, and call functions that do, and it
  may not have an effect or write to an object. A proof is about the
  state at the clause, as it is for a comparison of two `var` fields,
  so a read needs no restriction; a write or an effect would make the
  program depend on a condition that a release build does not run. The error carries
  the trace:

  ```
  A 'spec requires' condition cannot have effects: it calls
  'positive', which assigns the module variable 'calls'.
  ```

  The compiler checks this and still does not prove the condition;
  that is the evaluator's step, below.

- **Refinement predicates.** A predicate may call pure functions, and
  pure methods on `self` or on what it reads from `self`, on top of
  what refinement-types.md allows. A `static type`'s predicate must be
  pure throughout; an ordinary refinement's predicate too, since a
  predicate with effects would make a type test change the program,
  and the checker rejects an impure call in either.
- **`old(…)`.** The argument of `old` is evaluated at entry and kept.
  It may change nothing, so that evaluating it early cannot be
  observed. It exists to read state that the body is about to change,
  so reads of that state are what it is for.
- **Unmarked and `debug` clauses.** Unchanged: they may call any
  function, as contracts.md says, and nothing checks for effects.
- **Getters, `operator ==` and `hashCode`.** Read-only, as
  [Declaration](#declaration) says: a getter unless it is `mutating`,
  the other two always.
- **`readonly` members.** A body under the modifier is read-only, and
  so is every implementation and override of it.
- **Isolated functions.** Functions extracted to run in another
  execution context — ZenaFX window components, worker tasks, macros,
  and GPU shaders — require a body with no effects outside its
  arguments, together with capture and target-profile checks; see
  [isolated-functions.md](./isolated-functions.md).

## Evaluation and proof

Purity gives the compiler two things, in two layers.

**Evaluation.** A pure function whose arguments are known at compile
time can be run there. That is how a `spec` clause is proved before
there is a verifier, and how a cast to a refinement with a known
operand is decided: `8080 as Port` evaluates `isPort(8080)`, and
`70000 as Port` is an error at the cast. The evaluator is the literal
evaluator the checker already has for `Positive`-style predicates,
extended to calls: it interprets the body of a pure function over a
value domain of primitives, `String`, enums, records, tuples and arrays
of those, and instances of classes with pure constructors. It lives in
the checker because that is where casts and `spec` clauses are
checked; a cast's operand is known there and the predicate's body is
available through lazy body checking
([lazy-body-checking.md](./lazy-body-checking.md)).

The evaluator has a fuel limit. A call that runs out of fuel is not
proved. A `spec` clause the evaluator cannot decide, for that reason
or because an operand is not known, is left to the verifier
([verifier.md](./verifier.md), "Builds"); one it
evaluates to false is an error. The limit is a count of steps, generous enough
for anything a predicate should do and small enough that a compile
never hangs on a loop that was not meant to end.

The same interpretation, run over ZIR instead of the AST, would give
the optimizer interprocedural constant folding: a call to a pure
function with constant arguments folds to its result in every build,
not only in a clause. That is a separate piece of work on
[optimization-pipeline.md](./optimization-pipeline.md), and purity is
what makes it sound.

**Proof.** With a verifier, a pure function's body can be unfolded
with symbolic arguments. `isPort(port)` for an unknown `port` becomes
`port > 0 && port < 65536`, which the solver decides from what it
knows about `port`. That needs more than purity: the body has to be in
the fragment the solver handles, and it has to terminate. Such a
function is called a specification function here, after Dafny's, and
the compiler tells it from any other pure function by looking at the
body ([Two properties](#two-properties)):

| the body is              | the compiler can                              |
| ------------------------ | --------------------------------------------- |
| pure                     | evaluate it on known arguments                |
| a specification function | evaluate it, and reason about it symbolically |

A `static type` requires a specification function for its predicate,
which is what refinement-types.md means by "what the compiler can
evaluate": with pure functions the phrase becomes "pure, total, and in
the prover's fragment". An ordinary refinement needs only a pure
predicate. A predicate that calls a regex match is pure and evaluable
on a literal, and is out of any bit-vector solver's reach; it may
refine a type, and may not refine a `spec` one. Writing to a fresh
`GrowableArray` is pure and likewise outside the fragment, so a
specification function is in practice an expression over its
arguments, calls to other specification functions, and recursion. The
fragment is the verifier's design ([verifier.md](./verifier.md), "The
theory" and "Pure functions in conditions"); the literal evaluator's
subset is its first approximation.

## Totality

A pure function that does not terminate is a problem for proof and not
for evaluation: the evaluator runs out of fuel and reports it, while a
prover that unfolds `f(x)` without knowing `f` terminates can derive
anything. Dafny requires a decreasing measure on every recursive
function and checks it; Liquid Haskell does the same with a
termination metric, and both let the author turn the check off.

Until the verifier, fuel is the whole story. The verifier's rule
([verifier.md](./verifier.md), "Termination") is a measure the author
writes: a recursive pure function is unfolded only when it has a
`decreases (e)` clause, which the verifier proves. Without one a call
is an unknown function of its arguments. Being pure does not imply
that a function terminates.

## Alternatives considered

### A compile-time marker

Zig's `comptime` and C++'s `constexpr` name the ability to run a
function during compilation. That ability is what `spec` clauses use
today, so marking it directly was the obvious design. It names the
wrong property. Proof, which `spec` clauses are for, needs a function
that can be unfolded with unknown arguments, and a compile-time marker
promises nothing about a call with unknown arguments; purity does, and
compile-time evaluation follows from it. Zig's marker is also at the
call site, so an impure body would be reported wherever a `static`
clause calls it, far from the body. And Zig's `comptime` is a
metaprogramming system, with types as values and comptime parameters
in place of generics, of which this design would borrow one feature.

### Dart's `const`

Dart's `const` makes canonical, deeply immutable object values, built
by `const` constructors from a fixed grammar of expressions, with no
user functions in it at all. Zena's records, tuples and case classes
are already immutable values, a module `let` with a literal
initializer is already a constant, and a constant expression in Zena
would be exactly an expression over literals and pure functions. The
keyword would name a consequence of this design.

### Declared purity only

Dafny, SPARK, D and Rust (`const fn`) require the mark: a function is
usable in a specification only when it says so, and the mark is the
function's promise, as `async` is in Zena. The argument for it is the
boundary case under [Across packages](#across-packages): without a
mark, a `spec` clause in one package depends on a body in another.
Against it is the standard library, whose roughly nineteen hundred
functions and methods would each need the mark before a predicate
could call them, and every new one after; a property the compiler can
compute should not be typed by hand nineteen hundred times. Koka
infers effects and lets authors annotate, and TypeScript infers return
types and lets authors declare them at the boundaries they care about.
This design infers everywhere it can, and asks for a declaration only
where there is no one body to infer from.

### A keyword for each property

An earlier version had `pure` as the modifier, for the strict
property, and no way to declare the read-only one. That made the
modifier useless where a declaration is needed most. An interface's
`length` reads state that can change, so it could never be declared
pure, and every call of it would have told the verifier nothing about
what it left alone. Two modifiers, `pure` and `readonly`, would cover
both, at the cost of a second word for a promise that only predicates
ask for and that the compiler can always infer for them.

### Getters that are unrestricted by default

A getter could be an ordinary method to the analysis, read-only only
when it says `readonly`. Then every accessor in every interface would
carry the modifier, or reading a property through an interface would
make the verifier forget what it knew. The getters that count, cache
or log are the few, and `mutating` marks them.

### An effect system

Read-only and pure are points on an effect lattice, and
[ai-first-language.md](./ai-first-language.md) sketches tracking
effects in the type system (`IO<String>` as a result type). A general
effect system (`throws`, `allocates`, `reads`, `writes` as tracked
effects, with per-parameter write sets) would subsume this design, and
would be a far larger change to the type system, the standard library's
signatures and every function type. Nothing in contracts, refinements
or the verifier needs more than the two properties yet, and
`readonly` can become an effect annotation later without changing what
it means.

## Open questions

- **A requirement where it is needed.** A function that needs the
  `get` of the map it is handed to change nothing has to name an
  interface that says so, and only a class that implements that
  interface can be passed. A requirement written at the use would
  accept any value whose `get` is known to change nothing, a
  `HashMap` among them, with no interface to name:
  `map: Map<K, V> where (readonly get)`, say, or as a clause,
  `requires (readonly map.get)`. It is a fact about the type of what
  is passed and cannot be checked when the program runs, so the caller
  shows it from the static type of its argument. A parameter is not
  the only place it is needed: a field that holds the map, a result
  and a type parameter's bound want it too, which is the case for
  writing it in the type. Not decided.
  [unit-analysis.md](./unit-analysis.md), "Requirements", places it
  beside the two ways that exist.
- **Data flow inside a package.** Which classes reach a value can be
  worked out for a package by itself, taking whatever a client
  supplies as unknown: a public function's parameter, a subclass of a
  class that is not `final`, a type argument. A `HashMap` made inside
  the package and handed to a helper typed `Map` is then known there,
  and only a value from outside needs a requirement. That would move
  part of the read-only rule from the checker to a stage that analyses
  a package or a program as a whole.
  [unit-analysis.md](./unit-analysis.md) proposes it. Not decided.
- **Widening freshness.** A verdict says that a function writes and
  not through which parameter, or whether what it stores came from
  module state. So one store of a shared value in a body's own object
  costs every fresh local of that body its paths, a helper that reads a
  module-level table and fills the array it is handed is an effect at
  every call, and a call's result is never fresh. A per-parameter
  notion of which arguments a function writes through and what it
  returns (D's `pure` with mutable parameters, Rust's `&mut`) would
  remove all three, at the cost of that information in every verdict
  and, for declared functions, on every signature.
- **Macros and mutation of their arguments.** An effect-free macro may
  write through the syntax it is given, which hygiene (macros.md, "No
  Variable Capture") may or may not want. Whether a macro's parameters
  are immutable syntax, so that a macro is in effect pure over them, is
  macros.md's question.
- **Function types.** A read-only function cannot call a function
  value. `readonly (x: i32) => boolean` as a type would let a read-only
  higher-order function (`all`, `any` over an array) exist, and let a
  clause pass an arrow. The cost is the promise on every function type
  and arrow. [sendable-functions.md](./sendable-functions.md),
  "`readonly` function types", proposes the syntax and the conversion
  rules, shared with `sendable` function types, and leaves open what a
  function like `map` should promise.
- **Finding a measure.** The verifier requires a `decreases` clause
  where it needs termination ([Totality](#totality)). Whether the
  checker can supply one for a structurally decreasing argument, which
  would cover most predicates, is open.
- **Stability across packages.** A package's clauses and proofs can
  depend on the inferred behavior of a dependency's functions
  ([Across packages](#across-packages)), and that is accepted for now.
  Two ways to make it stable, when it starts to hurt:
  - a lint that writes `readonly` on the public functions of a package
    that are read-only, so the promise is in the source, a change to it
    shows in a diff, and the error for breaking it is at the function
    that changed;
  - publishing the inferred answers with a package, and having the
    release tooling report a version that weakens one.
    Rust's `Send` and `Sync` are inferred in the same way, and a private
    field added to a type can break every crate that uses it.
- **How strict `==` and `hashCode` should be.** They are read-only,
  which lets an `==` compare fields that can change: two growable
  arrays can be equal by their contents. Holding them to pure would
  forbid that, and would also rule out the bug where an object is
  changed while it is a key in a table.
- **Logging in read-only code.** A log line is an effect outside the
  program, so a read-only body cannot have one, and a getter that only
  logs has to be `mutating`. D lets code inside a `debug` statement
  ignore purity. A statement that test and debug builds run and
  release builds drop could be exempt here in the same way.
- **A modifier for pure.** Nothing declares that a member with no one
  body is pure, so a pure function cannot call through an interface,
  and a pure function over `T` cannot call a method of `T`. Refinement
  predicates are where that would be felt first. A `pure` modifier, or
  a bound on a type parameter, would be the fix.
- **A field overridden by a `mutating` getter.** It is allowed, and
  the read-only check and a package's proofs do not account for it
  ([Members that are read-only without saying so](#members-that-are-read-only-without-saying-so)).
  Three ways to close the gap when verified packages need it: forbid
  the override; have `zena check --verify` report it in the client that makes
  it, naming the proofs it breaks; or have the verifier suppose nothing
  about a read of a public field of a class a client can extend.
- **A method that changes only its receiver.** `mutating` on a getter
  says it may write anything. A bound that says what a method writes,
  its receiver's fields or a list of them, would let the verifier keep
  the rest ([verifier.md](./verifier.md), "Open questions").

## Implementation steps

1. Inference: the body walk and the callee fixpoint, remembered per
   function and asked for on demand, with the trace for a negative
   answer; the intrinsics and constructors it treats as pure. **Done.**
2. The requirement: `spec` clauses and `old` arguments may change
   nothing, with the trace in the error. **Done.** Refinement
   predicates, which must be pure, get the same check when refinement
   types are implemented.
3. `readonly`: parsed before `function` and before a member's name,
   stored on the declaration and the signature, checked against the
   body, printed by the formatter, and the interface and override
   rules. **Done**, with the analysis following what an interface
   promises. The standard library's interfaces do not say `readonly`
   yet: the bootstrap compiler has to know the word first.
4. Getters, `operator ==` and `hashCode` checked as read-only, and
   `mutating` on a getter. The standard library's getters that fail
   the check get `mutating` or become methods in the same change.
5. The evaluator: the literal evaluator extended to calls, with fuel;
   `spec` clauses proved by evaluation where their operands are
   known, casts to refinements decided at compile time where theirs
   are, and an error where a `spec` clause evaluates to false. A
   clause the evaluator cannot decide is the verifier's
   ([verifier.md](./verifier.md)).
6. The hover in the language service, and the language reference and
   website.

Each step lands with portable tests. The first two are what
`static type Port = i32 where (isPort(self))` needs from this design to
be declared and checked against an unmarked `isPort`; the fifth makes
`8080 as Port` free and `70000 as Port` an error. The third and fourth
are what the verifier needs to keep what it knows across a call that
dispatches.
