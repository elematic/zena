# The verifier

Status: **Proposed.** Nothing in this document is implemented.

The verifier proves, before a program runs, that conditions written in
it hold on every execution:

```zena
function clamp(n: i32, hi: i32): i32
  requires (hi >= 0)
  static ensures (result >= 0 && result <= hi)
{
  if (n < 0) { return 0; }
  if (n > hi) { return hi; }
  return n;
}
```

The body has three paths to a `return`. The verifier turns each into a
formula, such as `hi >= 0 ∧ n < 0 ⇒ 0 >= 0 ∧ 0 <= hi` for the first,
and asks a solver whether any values of `n` and `hi` make one false.
None do, so the `static ensures` is proved. When values exist, the
verifier reports them:

```zena
function next(n: i32): i32
  static ensures (result > n)
{
  return n + 1;
}
```

```
next.zena:2:3: 'static ensures (result > n)' is not proved.
  It fails for n = 2147483647, where result = -2147483648.
```

This is the third step of
[formal-verification.md](./formal-verification.md). The first two are
the conditions it proves: [contracts.md](./contracts.md) for clauses,
and [refinement-types.md](./refinement-types.md) for types with a
predicate. [pure-functions.md](./pure-functions.md) says which
functions a condition may call.

## Overview

- The verifier works on one function at a time. It knows a call by the
  callee's clauses and types, and does not read the callee's body. This
  is how Dafny and SPARK verify, and it means an edit to a body
  invalidates the proof of that function only.
- Its input is the compiler's own intermediate representation, ZIR
  ([ir.md](./ir.md)), taken before the compiler specializes it to one
  program. The verifier has no lowering of its own.
- It translates a function's ZIR to formulas and gives them to an SMT
  solver. Integers are bit-vectors, so a proof is about the arithmetic
  that runs.
- The first version reports and changes no code. Every run-time check
  stays where it is.
- Where the solver cannot find a proof alone, the author adds
  proof-only code: an intermediate assertion, or a lemma. See
  [Proof-only code](#proof-only-code).

## Obligations

An obligation is a condition the verifier has to show at a point in a
body. There are three sources.

| source                        | where the obligation is                   | not proved                 |
| ----------------------------- | ----------------------------------------- | -------------------------- |
| a `static` clause             | see below                                 | an error                   |
| a cast to a refinement        | at the cast                               | the run-time check stays   |
| an unmarked or `debug` clause | where a `static` one of its kind would be | nothing changes; see below |

A `static` clause produces obligations by kind:

- `static requires`: at every call of the function.
- `static ensures`: at every `return` of the function.
- `static invariant`: where the loop is entered, and at the end of its
  body.
- `static assert`: at the statement
  ([Intermediate assertions](#intermediate-assertions)).

A `debug ensures` and a `debug invariant` are attempted the same way.
Proving one lets the verifier assume it ([Assumptions](#assumptions));
failing to is not an error. An unmarked clause is already checked at
run time, so the verifier attempts it only when asked, to report which
checks a later version could remove.

## Assumptions

An assumption is a condition the verifier may take as true at a point.
The rule is that it assumes what is checked at run time or proved:

| condition                                 | assumed                                   |
| ----------------------------------------- | ----------------------------------------- |
| the function's own unmarked `requires`    | at entry: it was checked                  |
| the function's own `static requires`      | at entry: every caller proved it          |
| the function's own `debug requires`       | never: a release build does not check it  |
| a callee's unmarked or `static` `ensures` | after the call                            |
| a callee's `debug ensures`                | after the call, if it was proved          |
| a callee's unmarked `requires`            | after the call returns: it was checked    |
| an unmarked `invariant`                   | at the top of each iteration              |
| a `static` or `debug` `invariant`         | at the top of each iteration, once proved |
| a refinement's predicate                  | wherever a value of the type appears      |
| the condition of a branch taken           | on that branch                            |
| an operation that would have trapped      | after it: `a[i]` means `i` was in bounds  |

The `debug requires` row matches the checker, which does not narrow
from one (contracts.md, "Kinds of clause").

A library can use the `debug ensures` row to give its callers facts at
no run-time cost. `debug ensures (this.length == old(this.length) + 1)`
on `push` runs in the library's tests, is proved once when the library
is verified, and is assumed at every call.

## Input

### One lowering

The compiler lowers a checked syntax tree to ZIR, a control-flow graph
of basic blocks in SSA form, and generates WebAssembly from that. In
ZIR, `match`, `for`/`in`, destructuring, `??` and pattern guards are
already branches, block parameters and calls.

A verifier that translated the syntax tree itself would need its own
account of each of those constructs. Where that account differed from
the compiler's, the verifier would prove a property of a program that
is not the one that runs. So the verifier reads ZIR, and what a
construct means is decided in one place.

### ZIR before whole-program decisions

Today's lowering runs after reachability analysis has seen the whole
program, and uses what it found. For example:

```zena
class Counter {
  var count: i32 = 0;
  bump(): void { this.count = this.count + 1; }
}

function twice(c: Counter): void {
  c.bump();
  c.bump();
}
```

In a program where nothing extends `Counter`, `c.bump()` is lowered as
a direct call of `Counter.bump`. In a program with a subclass that
overrides `bump`, it is a call through the vtable. A proof built on
ZIR that depends on the program holds for that program only, and a
library could not be verified without a program around it.

The verifier's input is therefore ZIR lowered without those answers.
Wherever lowering uses a whole-program fact today, it emits an
operation that leaves the question open, and a later pass resolves each
one for the program at hand. This document calls the two stages _open
ZIR_ and _resolved ZIR_. The same lowering serves a per-library
compile cache and parallel compilation; it is planned with template ZIR
([template-zir.md](./template-zir.md), #595).

The verifier gives each open operation a meaning from declarations:

| open operation                                   | what the verifier takes it to mean                              |
| ------------------------------------------------ | --------------------------------------------------------------- |
| a call of a method, accessor or interface method | the clauses of the declaration the call names ([Calls](#calls)) |
| `==` on a record, tuple or case class            | equal field by field                                            |
| `==` on a `String`                               | equal contents                                                  |
| `==` on a class that declares `operator ==`      | a call of that operator                                         |
| `==` on any other class                          | the same object                                                 |
| `is` and `as` on a class or interface            | a test of the object's class; a failed `as` ends the path       |
| a record field read through a wider record type  | the field's value                                               |
| `hashCode`, conversion to a string               | a value the verifier knows nothing about                        |

The resolver expands the same operations into instructions. Those two
readings have to agree, so each operation's meaning is written down
once, in ir.md, for both.

### What open ZIR has to carry

- **Every clause, in every build**, as its own operation with the
  clause's kind (unmarked, `debug`, `static`) and whether it is an
  assumption or an obligation at that point. Resolution drops the
  clauses a build does not run. A clause's condition is lowered once,
  as a function of the values it names, and each use calls it.
- **Declarations behind WebAssembly types.** A parameter of type
  `Positive` is an `i32` in ZIR. A parameter, a field read, an element
  read and a call's result each have to lead back to the declaration
  they came from, so the verifier can find the source type and its
  predicate.
- **Source positions and variable names**, to report a path and the
  values that break a condition in the program's own terms.
- **`await` and `yield` as operations.** The verifier reads a body
  before the compiler rewrites an `async` function or a generator into
  a state machine.

### Before open ZIR exists

A first version can read the ZIR the compiler lowers today, one
function of one program at a time. Its proofs hold for that program,
and a generic function is proved once per specialization. That is
enough to build and test the translation to formulas, the solver
process and the reports, all of which carry over to open ZIR unchanged.

## Verification conditions

### A function body

A ZIR body is a graph of blocks. A block has parameters, a list of
instructions that each define one value, and a branch to its
successors with arguments for their parameters. The verifier
translates:

- an instruction to an equation that defines its value;
- a conditional branch to an assumption on each side;
- a branch with arguments to equations between the arguments and the
  successor's parameters;
- a clause operation to an assumption or an obligation.

For each obligation the verifier asks the solver whether the equations
and assumptions on the paths that reach it can hold while the
obligation is false. "No" proves the obligation. A set of values is a
counterexample. Each obligation is its own query, so one that fails or
runs out of time does not hide the others.

### Loops

A loop is a block that one of its own successors branches back to. ZIR
graphs are reducible (ir.md §3), so each loop has one such header.

The header's parameters are the variables the loop assigns. The
verifier treats them as unknown values at the header and assumes the
loop's invariants about them. It proves the `static` invariants on the
edge that enters the loop and on each edge that branches back.
Everything a loop does to its variables is therefore known only
through its invariants:

```zena
function countTo(limit: i32): i32
  requires (limit >= 0)
  static ensures (result == limit)
{
  var i = 0;
  while (i < limit) static invariant (i <= limit) {
    i += 1;
  }
  return i;
}
```

After the loop the verifier knows `i <= limit` from the invariant and
`!(i < limit)` from the exit, which give `i == limit`. Without the
invariant it would know only the second.

A range loop needs no invariant for its index: in the body of
`for (let i in lo..hi)` the verifier assumes `lo <= i && i < hi`.

### Calls

At a call the verifier:

1. proves the callee's `static requires`;
2. forgets what the callee may have written ([What a call may
   write](#what-a-call-may-write));
3. takes the result as an unknown value of its type;
4. assumes the callee's `ensures` clauses, by the rule under
   [Assumptions](#assumptions), about the result and the state after
   the call.

A callee with no `ensures` therefore tells the caller only the type of
its result.

### Pure functions in conditions

A condition often calls a function: `static requires (isPort(n))`. The
function has no clause that says what it computes, and its meaning is
its body. The verifier unfolds such a call when the function is pure,
by translating its body in place with the call's arguments. This is
the one case where the verifier reads a callee's body.

A recursive pure function is unfolded only if it has a `decreases`
clause ([Termination](#termination)). Without one the verifier treats
a call as an unknown function of its arguments: two calls with equal
arguments are equal, and nothing else is known.

## The theory

The verifier models ZIR's values, which are WebAssembly's.

- **Integers** are bit-vectors of their width. Arithmetic wraps, and
  signed and unsigned comparisons are distinct operations, as in ZIR.
  `x + 1 > x` is not provable for an `i32`, because it is false for
  one value. A function that needs it writes
  `requires (x < 2147483647)`.
- **Booleans and enums** are their integer values.
- **Floats** are values the verifier knows nothing about in the first
  version. A condition that depends on a float computation is reported
  as not proved.
- **References** are members of one unbounded set, with `null`, and a
  function from each non-null reference to its class.
- **Immutable fields**, and so records, tuples and case classes, are
  functions of the reference. No call or assignment changes them, and
  an allocation produces a reference whose fields are the values
  given.
- **Mutable fields** are one map per field declaration, from reference
  to value. An assignment `a.count = v` produces a new map that differs
  at `a`. A later read of `b.count` then gives `v` if `b` is `a` and
  the old value otherwise, which is how two names for one object are
  handled. The key is the field's declaration, so a read through a
  subclass uses the same map.
- **Arrays** are a map from reference to contents and a length. An
  immutable array's contents never change.
- **Module variables** declared `var` are one value each, changed by
  assignment and forgotten after a call that may assign them.
- **Strings** are values with equality. Two different literals are
  different strings. The first version knows nothing else about them.

## State and calls

### What a call may write

After a call, a fact about a mutable field, array or module variable
survives only if the callee could not have written it. The verifier
needs a bound on what each callee writes.

For a call of one known function (a top-level function, a constructor,
a method that cannot be overridden) the bound is inferred. Purity
inference already decides whether a function writes anything
(pure-functions.md, "Inference"). It is extended to keep the set of
fields and module variables a function and its callees may write, and
the verifier forgets those maps and keeps the rest.

For a call that dispatches, the function that runs is not known when a
library is verified alone, so the bound has to be declared:

- A method declared `pure` writes nothing, and every override has to
  be pure (pure-functions.md, "Declaration"). The verifier forgets
  nothing.
- Any other dispatched call may write any mutable field, array or
  module variable. The verifier forgets them all.

A call of a function value is treated as a dispatched call that is not
pure.

Two things are never forgotten. Immutable fields cannot change. And an
object the body allocated and has not yet stored in a field, passed to
a call or returned is unknown to every callee, so its fields keep their
values across calls.

### Overrides

A method that overrides another, or implements an interface method,
takes on the clauses of the method it overrides. It may add `ensures`
clauses and may not add `requires` clauses. A caller holding the
supertype has proved only the supertype's preconditions, and a
`requires` the override added would be one the caller never met.

A dispatched call is verified against the clauses of the declaration
the call names. Each override is verified against the inherited
clauses and its own. Together these make the proof of the caller hold
whichever override runs.

### Other tasks

At an `await`, other tasks run and may write anything. The verifier
forgets every mutable field, array and module variable there, as after
a dispatched call that is not pure. A `yield` in a generator is the
same.

### Exceptions and traps

A `throw`, and a call that throws, follow ZIR's edge to the handler, or
leave the function. A path that leaves by throwing has no `ensures`
obligation: a postcondition is about a function that returns.

An operation that traps (an index out of bounds, a failed cast, a
division by zero) ends the path. The first version does not prove that
a function cannot trap or throw.

## Generic code

Open ZIR has one body of a generic function for each way its type
parameters can be represented: one for every class argument, one for
every interface argument, and one for each primitive or structural
type used (template-zir.md calls these pins). The verifier proves each
body it is given.

In the body for class arguments, a value of type `T` is a reference
the verifier knows nothing more about, and every operation that depends
on `T` is an open operation. A proof of that body holds for every
class.

A library verified alone proves the bodies for class and interface
arguments, and for the primitive types its own code uses. A program
that instantiates the function at another primitive or structural type
proves that body then. An obligation in a generic body can therefore
fail in a program for a type argument the library never used, and the
report names the instantiation.

## Proof-only code

The solver proves many conditions unaided and fails on others that are
true: ones that need a fact it did not think to derive, or an argument
by induction. Proof-only code is how an author, or a tool acting for
one, supplies the missing step. It is type-checked like any code, is
never run, and compiles to nothing.

The parts below are listed in the order they would be built.

### Intermediate assertions

`assert (c);` is a clause in statement position. It has the three
kinds every clause has:

- `assert (c);` is checked at run time and throws a `ContractError`;
- `debug assert (c);` is checked in test and debug builds;
- `static assert (c);` is proved, and never run.

After any of them the verifier assumes `c`, by the rule under
[Assumptions](#assumptions). A `static assert` is the simplest way to
help the solver: it splits one hard obligation into two easier ones,
and when a proof fails it shows which half failed.

```zena
function midpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  static ensures (lo <= result && result <= hi)
{
  static assert (hi - lo >= 0);
  return lo + div(hi - lo, 2);
}
```

### Lemmas

A lemma is a function that exists for its clauses. Calling it gives
the caller its `ensures`, having proved its `requires`:

```zena
/** How many of the first `n` items are negative. */
function negatives(items: ImmutableArray<i32>, n: i32): i32
  requires (0 <= n && n <= items.length)
  decreases (n)
{
  if (n == 0) { return 0; }
  let rest = negatives(items, n - 1);
  return if (items[n - 1] < 0) rest + 1 else rest;
}

lemma negativesIsBounded(items: ImmutableArray<i32>, n: i32)
  requires (0 <= n && n <= items.length)
  ensures (0 <= negatives(items, n) && negatives(items, n) <= n)
  decreases (n)
{
  if (n > 0) {
    negativesIsBounded(items, n - 1);
  }
}
```

The lemma's body is its proof. Here it calls itself for `n - 1`, which
gives the solver `negatives(items, n - 1) <= n - 1`. With one unfolding
of `negatives(items, n)` that is enough for the `ensures`. A recursive
call of a lemma is an argument by induction, and the `decreases` clause
is what makes it valid.

- `lemma` is a declaration kind, as `decorator` is. It says what the
  thing is and what its body may do: change nothing, terminate, and
  return nothing.
- A lemma's clauses are written without a modifier and are all proved.
  Nothing in a lemma runs, so there is no check for an unmarked clause
  to mean.
- A lemma may be called only from proof-only code: another lemma, or a
  `static` statement.
- A lemma is a declaration, so it can be written next to the code it
  is about or in a library of its own. Keeping proofs in a separate
  library leaves the code readable without them.

### Proof-only statements

`static` in front of a statement makes it proof-only:

```zena
static negativesIsBounded(items, items.length);
static let before = total;
static {
  …
}
```

A proof-only statement may call lemmas, declare variables that only
conditions and other proof-only statements can name, and assign to
those variables. It may not change anything the program can observe.
`static assert (c);` is one such statement.

### Termination

`decreases (e)` is a clause on a function or a loop. `e` is an integer
expression. The verifier proves that `e` is at least zero where the
clause applies, and smaller at each recursive call or at the end of
each iteration.

The clause is required in two places, and optional elsewhere:

- on a recursive lemma, since a lemma that calls itself forever proves
  anything;
- on a recursive pure function the verifier is to unfold, for the same
  reason.

Ordinary code does not have to terminate. A proof of an `ensures` says
what is true if the function returns.

### Quantifiers

A condition such as "every item is at most `max`" ranges over a
collection. The verifier needs it as a quantified formula, and a test
build needs to run it. Both are possible when the quantifier is
bounded:

```zena
static ensures (forall (i in 0..items.length) (items[i] <= result))
```

A quantifier ranges over an integer range or a collection, so a `debug`
copy of the clause is a loop. Its syntax is not settled; see
[Open questions](#open-questions).

Quantifiers are the last part to build. A solver instantiates a
quantified fact by matching patterns, and small changes to a program
can change what matches, so a proof that passed can fail after an
unrelated edit. Lemmas and assertions cover many cases without that
risk.

## The solver

The verifier writes each query in SMT-LIB 2 and sends it to a solver
process. The formulas without quantifiers are in a fragment solvers
decide: bit-vectors, arrays and uninterpreted functions.

- **Which solver.** Z3, at a version the repository's Nix flake pins.
  The text format keeps the choice open; Bitwuzla and cvc5 read the
  same queries.
- **How it runs.** `zena verify` spawns the solver and talks to it over
  pipes, as Zebra spawns build steps. The compiler module does not link
  a solver, so the playground and other hosts without processes have
  no verifier.
- **Limits.** Each query has a budget in the solver's own resource
  count, not in seconds, so one solver version gives one answer on any
  machine. A query that exhausts it is reported as "not proved within
  the limit", which is a different message from a counterexample.

Bit-vector multiplication and division are slow for solvers. A
condition that multiplies two unknowns may exhaust the limit where the
same condition over mathematical integers would be easy. See
[Integers as mathematical integers](#integers-as-mathematical-integers).

## Running the verifier

`zena verify [paths]` checks the named libraries, lowers their
functions and verifies each one. It exits with an error when a
`static` obligation is not proved.

### Reports

A report names the condition, the values that break it, and the path
that leads there. When the counterexample depends on something the
verifier forgot or never knew, the report says what:

```
counter.zena:14:3: 'static ensures (this.count > old(this.count))' is not proved.
  It fails for this.count = 5 after line 16.
  Nothing is known about 'this.count' after the call of
  'this.listener.changed' on line 16: the call dispatches, and 'changed'
  is not declared pure.
  Path: line 15, line 16, return on line 17.
```

`zena verify --json` prints the same facts as data: the clause, the
function, each value, each step of the path, and each forgotten fact
with the call that caused it. A person or an agent adding an assertion
or a lemma works from that output, one failed obligation at a time.

### What the compiler does

`zena build` and `zena test` do not run the solver. The checker keeps
its own, smaller prover, the evaluator of pure-functions.md:

- a `static` condition the evaluator finds true is proved;
- one it finds false is an error;
- one it cannot decide is left to `zena verify`.

The first version changes no generated code. A clause or cast the
verifier proves keeps its run-time check, and the checker does not
narrow from a `static requires`. Both wait for builds that can read
the verifier's results; see [Open questions](#open-questions).

## What is trusted

A proof is as good as the things it rests on without checking:

- the lowering to open ZIR;
- the meaning given to each open operation, and the resolver that
  expands them;
- everything the compiler does after resolution;
- the translation of ZIR to formulas;
- the solver;
- purity inference, for what a call may write. It reads the syntax
  tree today and has known gaps (pure-functions.md, "What the analysis
  does not follow"). Moving it onto open ZIR would remove a second
  reading of the source.

Two things test this. While open ZIR is being introduced, the compiler
lowers each function both ways and fails the build when resolved ZIR
differs from today's lowering. And a test build keeps the run-time
check of every clause the verifier proved, so a wrong proof fails a
test.

## Alternatives considered

### Verification conditions from the syntax tree

The checker has the syntax tree and its types as soon as a library is
checked, with no dependence on a program, and purity inference works
there today. A verifier there would need its own translation of
`match`, `for`/`in`, destructuring, generators and `async`, kept equal
to the compiler's by hand. See [One lowering](#one-lowering).

### Integers as mathematical integers

SPARK and Dafny reason about unbounded integers, which solvers handle
faster and with fewer surprises, and add an obligation that no
operation overflows. In Zena an `i32` addition that wraps is defined
behavior that hash functions and checksums rely on, so "no overflow"
would be a new rule that correct programs break. With bit-vectors the
verifier needs no rule the language does not have. A later version
could use mathematical integers for a function where it first proves
that nothing overflows.

### Proofs as terms

Lean, Agda and F\* make a proof a value of a type, built by the author
with tactics. That reaches properties no SMT solver proves alone. It
also asks for a pure functional core, dependent types, and a second
language of tactics. Lemmas give a way to write an inductive argument
without those, and the conditions contracts state are mostly bounds,
ranges and relations between fields, which solvers decide.

### An external verifier

The compiler could translate Zena to Dafny, Boogie or Why3 and use
their verifiers. That replaces the translation to formulas with a
translation to another language, which has the problem of
[One lowering](#one-lowering) again, and adds a toolchain. Their
integers are mathematical by default.

### A solver written in Zena

A solver in the compiler module would run everywhere the compiler
does, the playground included. A bit-vector solver that performs
acceptably is a large project of its own. The evaluator covers the
conditions that need no search.

### Callee bodies

The verifier could read the body of a callee that cannot be
overridden, and need fewer `ensures` clauses. A caller's proof would
then depend on the callee's body, and an edit to one function could
break proofs of functions that call it. See
[Open questions](#open-questions) for the case of a helper in the same
library.

## Open questions

- **Builds that use proofs.** Removing the check of a proved clause or
  cast, and narrowing from a `static requires`, need `zena build` to
  know what `zena verify` proved. A cache keyed by a function's open
  ZIR, the clauses and write bounds of what it calls, and the solver's
  version would hold that. A solver bug would then produce wrong code,
  where today it produces a wrong report.
- **Finer write bounds.** A dispatched call that is not `pure` forgets
  everything. A method that writes only its receiver's fields is the
  common case, and a declared bound for it (the effect-free grade of
  pure-functions.md, or a list of what the method modifies) would keep
  most facts.
- **Helpers without clauses.** A private function called from one
  place gives its caller nothing unless it has an `ensures`. Reading
  the body of a non-recursive function in the same library would avoid
  writing clauses for every helper, at the cost of proofs that depend
  on those bodies.
- **Quantifier syntax, and patterns.** Whether a quantifier is an
  expression form, as sketched, or a call of a standard library
  function over an arrow function. And whether authors write the
  patterns the solver matches, as in Dafny, or the verifier chooses
  them.
- **Function values.** A call of one forgets everything and promises
  nothing. Clauses and purity on function types would fix both, and
  are a larger change to the type system (pure-functions.md, "Open
  questions").
- **Floats and strings.** SMT has a theory of IEEE floats and one of
  strings. Both are slow, and neither is in the first version.
- **Absence of traps.** Proving that an index is in bounds, or a cast
  succeeds, would let the compiler remove those checks too.
- **Class invariants.** A condition that holds of an object between
  its methods (refinement-types.md, "`where` on a class declaration")
  is a clause the verifier would assume at entry to each method and
  prove at each return.
- **Where else the verifier runs.** The language service could show
  unproved obligations in an editor on hosts that can spawn a solver.
- **Which solver.** Z3 is the default choice for its counterexamples
  and its use in Dafny and Boogie. Bitwuzla specializes in
  bit-vectors, and may answer the queries without quantifiers faster.

## Implementation steps

1. Clauses in ZIR as obligations and assumptions, `static` ones
   included, and the `assert` statement in its three kinds.
2. `zena verify` over the ZIR the compiler lowers today: integers,
   booleans, enums, immutable records and tuples; branches, loops with
   invariants, direct calls by their clauses; the solver process;
   reports as text and as data. A read of mutable state is an unknown
   value.
3. Casts to refinements as obligations, and predicates as assumptions,
   once refinement types exist.
4. Mutable state: field maps, arrays, the set of fields a function may
   write, objects that have not left the body, and `await`.
5. Open ZIR as the input: a library verified alone, dispatched calls by
   their clauses, overrides verified against inherited clauses, `pure`
   as the bound on a dispatched call, and one proof per body of a
   generic function.
6. Lemmas, `decreases`, proof-only statements, and unfolding of
   recursive pure functions.
7. Quantifiers.
8. Builds that use proofs.

Steps 1 and 5 depend on work in the compiler's lowering. The others
are the verifier's own.
