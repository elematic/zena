# The verifier

Status: **Implemented core verifier, quantifiers, model fields, and collection contracts on pre-reachability Open ZIR; incremental proof caching and package-registry verification remain.**
The bit-vector/array SMT solver (`packages/sat`, `packages/smt`) and verifier
(`packages/verifier`) run directly on pre-reachability Open ZIR
(`OpenProgram`, `OpenWriteBounds`, `OpenValueAnalysis`) for both
`zena check --verify` (files, libraries, and packages) and
`zena build --verify` (which strips proved runtime clauses and casts via
`ProvedChecks` and `stripClauses`). Built features include bounded and
type-domain `forall`/`exists` quantifiers, `spec` model fields (`spec` and
`spec var`) with `ImmutableList`/`ImmutableMap`/`ImmutableSet` theories,
polymorphic collection contracts on `Array`, `MutableArray`, `Map`, and `Set`,
multi-lane inline-tuple-union `ensures`, `spec` functions and statements,
lexicographic `decreases`, mutable `#`-private class invariants, and
`ProofRecord` serialization (`zena.proofs.json`).
`packages/verifier/README.md` lists current capabilities and limits.
Per-function incremental proof caching, published package proof verification
in the registry and CLI, executable `spec` checks in `zena test`, and
ownership-backed aliasing for derived model fields remain to be built.

The verifier proves, before a program runs, that conditions written in
it hold on every execution:

```zena
function clamp(n: i32, hi: i32): i32
  requires (hi >= 0)
  spec ensures (result >= 0 && result <= hi)
{
  if (n < 0) { return 0; }
  if (n > hi) { return hi; }
  return n;
}
```

The body has three paths to a `return`. The verifier turns each into a
formula, such as `hi >= 0 ∧ n < 0 ⇒ 0 >= 0 ∧ 0 <= hi` for the first,
and asks a solver whether any values of `n` and `hi` make one false.
None do, so the `spec ensures` is proved. When values exist, the
verifier reports them:

```zena
function next(n: i32): i32
  spec ensures (result > n)
{
  return n + 1;
}
```

```
next.zena:2:3: 'spec ensures (result > n)' is not proved.
  It fails for n = 2147483647, where result = -2147483648.
```

This is the solver-backed tier of Zena's verification architecture
([checks-and-proofs.md](./checks-and-proofs.md)). It proves conditions
written with [contracts.md](./contracts.md) and
[refinement-types.md](./refinement-types.md).
[pure-functions.md](./pure-functions.md) says which functions a
condition may call.

## Overview

- The verifier works on one function at a time. It knows a call by the
  callee's clauses and types, and does not read the callee's body. This
  is how Dafny and SPARK verify, and it means an edit to a body
  invalidates the proof of that function only.
- Its input is the compiler's own intermediate representation, ZIR
  ([ir.md](./ir.md)), taken before the compiler specializes it to one
  program. The verifier has no lowering of its own.
- It translates a function's ZIR to formulas and gives them to a
  solver. Integers are bit-vectors, so a proof is about the arithmetic
  that runs.
- The solver is a Zena library in the compiler, so the verifier runs
  wherever the compiler does. Two cheaper provers run before it: an
  evaluator, and an analysis of integer ranges. See
  [Provers](#provers).
- The compiler never relies on a `spec` condition it has not
  established. Every build proves each one or fails, a test build
  included, and no build runs one. See [Builds](#builds).
- Where the solver cannot find a proof alone, the author adds
  proof-only code: an intermediate assertion, or a lemma. See
  [Proof-only code](#proof-only-code).

## Obligations

An obligation is a condition the verifier has to show at a point in a
body. There are three sources.

| source                        | where the obligation is                 | not proved               |
| ----------------------------- | --------------------------------------- | ------------------------ |
| a `spec` clause               | see below                               | an error in every build  |
| a cast to a refinement        | at the cast                             | the run-time check stays |
| an unmarked or `debug` clause | where a `spec` one of its kind would be | no error; see below      |

A `spec` clause produces obligations by kind:

- `spec requires`: at every call of the function.
- `spec ensures`: at every `return` of the function.
- `spec invariant`: where the loop is entered, and at the end of its
  body.
- `spec assert`: at the statement
  ([Intermediate assertions](#intermediate-assertions)).

An unmarked or `debug` clause is attempted the same way, and does not
have to be proved: the builds that run it check it, and where a `debug`
clause is not checked nothing rests on it. Proving a `debug` one lets
the verifier assume it ([Assumptions](#assumptions)), and proving an
unmarked one shows that its check could be removed.

What such a clause must not be is shown to fail. When the verifier
finds arguments, allowed by the function's `requires` clauses, with
which the body reaches the check and the condition is false, the
program stops there for those arguments, or would in a build that runs
the clause. That is a fault in the program whatever the clause's
marker. A failure the verifier can only show by giving a value to
something it does not know, such as a call's result, is not one: the
clause is then simply not proved. So after it finds a failure it asks
whether, with the same arguments, any values of what it does not know
would avoid it. When none would, the failure is every run's with those
arguments, and is a fault. That covers a function that misuses an
object it made itself, where what the object holds is known from its
constructor and from what the calls on it ensure. For a private
function, such as a method whose name starts with `#`, one more thing
has to hold: the verifier finds a call of the function that leads to
the failure
([Failures in a private function](#failures-in-a-private-function)).

## Assumptions

An assumption is a condition the verifier may take as true at a point.
The rule is that it assumes what is checked at run time or proved:

| condition                               | assumed                                   |
| --------------------------------------- | ----------------------------------------- |
| the function's own unmarked `requires`  | at entry: it was checked                  |
| the function's own `spec requires`      | at entry: every caller proved it          |
| the function's own `debug requires`     | never: a release build does not check it  |
| a callee's unmarked or `spec` `ensures` | after the call                            |
| a callee's `debug ensures`              | after the call, if it was proved          |
| a callee's unmarked `requires`          | after the call returns: it was checked    |
| an unmarked `invariant`                 | at the top of each iteration              |
| a `spec` or `debug` `invariant`         | at the top of each iteration, once proved |
| a refinement's predicate                | wherever a value of the type appears      |
| the condition of a branch taken         | on that branch                            |
| an operation that would have trapped    | after it: `a[i]` means `i` was in bounds  |

The `debug requires` row matches the checker, which does not narrow
from one (contracts.md, "Kinds of clause").

A library can use the `debug ensures` row to give its callers facts at
no run-time cost. `debug ensures (this.length == old(this.length) + 1)`
on `push` runs in the library's tests, is proved once when the library
is verified, and is assumed at every call.

## Input

What lowering produces, and what each instruction means, is written in
[ir.md](./ir.md) and [library-proofs.md](./library-proofs.md). This
section says what the verifier reads of it, and links there for the
rest.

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

### What the ZIR carries

The verifier's compile is `compileForVerification` ([ir.md](./ir.md)
§4.2). It hands over each function's body as lowering made it, before
any pass, with where the body's parts came from (`IrSources`):

- **Every clause, as a recorded check.** In this compile lowering makes
  a check of every clause, `spec` and `debug` ones included, and
  records each one (`IrSources.clauses`): the clause, the branch on its
  condition, the edge taken when it holds, and for an invariant its
  loop's header. The values of `old(e)` are recorded with them
  (`IrSources.olds`). Whether a check is something to prove or something
  to suppose at that point is the verifier's to decide, from the
  clause's kind and marker ([Obligations](#obligations),
  [Assumptions](#assumptions)). An ordinary build lowers the clauses it
  runs, as before.
- **Source nodes and variable names** (`IrSources.nodes`, `names` and
  `variables`), to report a path and the values that break a condition
  in the program's own terms.
- **Declarations behind WebAssembly types.** A parameter of type
  `Positive` is an `i32` in ZIR. A body comes with its function's
  declaration and the checked model of its library, and a call names
  its callee, so the verifier can find a value's source type and its
  predicate.
- **`await` and `yield` in place.** A body arrives before the compiler
  rewrites an `async` function or a generator into a state machine.

### A program's ZIR, and a library's

Lowering runs after reachability analysis has seen the whole program,
and uses what it found. For example:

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
ZIR that depends on the program holds for that program only.

That is the ZIR the verifier reads today: one program's, one function
at a time. Its proofs hold for that program, and a generic function is
proved once per specialization. That is what a build of the program
needs.

A package's author wants more: proofs that hold in every program that
uses the package. For those the verifier reads the ZIR of a _library
compile_ ([library-proofs.md](./library-proofs.md)), which differs from
a program's in three ways:

- reachability starts from the package's public API;
- where lowering would decide something from a class a client can
  extend, or from a type parameter, it emits an _open operation_ that
  leaves the question open;
- a public generic is specialized with stand-in type arguments
  ([Generic code](#generic-code)).

This document calls a body with open operations _open ZIR_. Which
classes and members are open, the list of operations, and the check
that an open operation resolves to what an ordinary build lowers are
in library-proofs.md. Each operation's meaning is written once, in
ir.md, for the verifier and the resolver both.

What the verifier makes of them:

- **A call that is left open** is known by the declaration it names:
  that declaration's clauses ([Calls](#calls)), and its write bound
  ([What a call may write](#what-a-call-may-write)).
- **A read or write of an open member** is the field or a call of an
  accessor a subclass declares, so it is known by no more than a call
  of that accessor would be.
- **`is` and `as`** test the object's class, and a failed `as` ends the
  path.
- **`==`, `hashCode` and conversion to a string** on a value of an open
  class or of a type parameter are calls of whatever the value's class
  declares, and their results are values the verifier knows nothing
  about.

Equality on values without an open class does not depend on the
program. `==` on a record, a tuple, a case class or a `String` is a
call of a generated function, and the call's source node says which
`==` it came from: equal field by field, or equal contents.

The translation to formulas and the reports are the same for both
kinds of ZIR. A library compile adds meanings for the open operations
and nothing else.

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
loop's invariants about them. It proves the `spec` invariants on the
edge that enters the loop and on each edge that branches back.
Everything a loop does to its variables is therefore known only
through its invariants, written or found by the verifier
([Loop facts the verifier finds](#loop-facts-the-verifier-finds)):

```zena
function countTo(limit: i32): i32
  requires (limit >= 0)
  spec ensures (result == limit)
{
  var i = 0;
  while (i < limit) spec invariant (i <= limit) {
    i += 1;
  }
  return i;
}
```

After the loop the verifier knows `i <= limit` from the invariant and
`!(i < limit)` from the exit, which give `i == limit`. Without the
invariant it would know only the second.

The index of a range loop needs no written invariant. In the body of
`for (let i in lo..hi)` the verifier knows `i < hi` from the loop's
test. The verifier guesses `lo <= i`, as for any counter, and proves
the guess when a clause needs it
([Loop facts the verifier finds](#loop-facts-the-verifier-finds)).
Another way is not built: the verifier could assume
`lo <= i && i < hi` without a proof, because the compiler made the
loop. The same assumption would serve a loop over an array, where
lowering turns the loop into a count from zero to the array's length.
Where termination is checked ([Termination](#termination)), a loop
the compiler made as a count needs no `decreases` either: the count
ends.

A loop forgets only what it may change. A variable the loop does not
assign is no parameter of the header, so it keeps its value, and a
field keeps what is known of it unless the loop's body, or a function
called in it, may write the field.

### Loop facts the verifier finds

Look at `countTo` above. A reader sees at once that `i` never passes
`limit`: `i` starts at 0, and the loop adds 1 only while `i < limit`.
The verifier sees this too. With the `invariant` clause removed, the
`ensures` of `countTo` is still proved. This section describes what
is built.

#### What the verifier guesses

A counter is a loop variable that only goes one way. Every assignment
to the variable inside the loop adds a positive constant, or every
assignment subtracts one. For a counter that goes up, the verifier
makes two kinds of guess:

- The counter never drops below its starting value. In `countTo`, `i`
  starts at 0, so the guess is `i >= 0`.
- The counter never passes a limit that the loop tests the counter
  against. `countTo` tests `i < limit`, and the loop never changes
  `limit`, so the guess is `i <= limit`. The guess is `<=` and not
  `<` because the loop ends with `i` equal to `limit`.

For a counter that goes down, the guesses are mirrored. For
`var i = n; while (i > 0) { i -= 1; }` the guesses are `i <= n` and
`i >= 0`.

The verifier makes these guesses by looking at the loop's
instructions. The solver is not involved yet.

Some details:

- An assignment in a nested loop counts as an assignment in the outer
  loop too.
- The test can be anywhere in the loop, not only at its top, and can
  use `<`, `<=`, `>` or `>=`.
- The limit can be any value that the verifier can write down at the
  top of the loop, before a turn has run:
  - a constant, and a value computed before the loop;
  - the length of a `FixedArray` or an `ImmutableArray`;
  - a field of an object, and a module variable;
  - a sum, a difference or a product of such values.

  The loop may compute the limit again in each turn. In
  `while (i < this.items.length - 1)` the test reads `this.items` and
  its length and subtracts 1 each time round. The guess is
  `i <= this.items.length - 1`.

- The guess is about what the limit is at the top of each turn. The
  verifier does not look at whether a turn changes the limit. The
  proof of the guess settles that
  ([Why a guess needs a proof](#why-a-guess-needs-a-proof)). For
  `while (i < this.used)`, where `used` is a field with `var`, the
  guess is `i <= this.used`:
  - When no turn assigns `used`, the guess is proved as it is for a
    limit that cannot change.
  - `while (i < this.used) { this.used -= 1; i += 1; }` breaks the
    guess in its first turn. The solver finds that, and the guess is
    dropped.
  - A loop can assign `used` and keep the guess. One that sets `used`
    to `i + 1` wherever `used` is not above `i` does.

- A limit that reads another loop variable gets no guess. In
  `while (i < current.length) { current = other; ... }` the limit
  reads `current`, which the loop assigns. The guess would be a
  relation between two loop variables
  ([What the verifier does not find](#what-the-verifier-does-not-find)).

- The guess has to be true when the loop begins with `i` at 0, so the
  limit must be known not to be negative there. For the length of an
  array that is always known. For a field without `var` it is known
  when every constructor of the class requires it, as
  `new(this.slots) requires (slots >= 0)` does
  ([class-invariants.md](class-invariants.md), "Facts from
  constructors"). For a field with `var` nothing says it unless the
  function does, with `requires (this.used >= 0)` or by what the
  function assigned before the loop.
- As built, the verifier guesses the starting-value bound only when
  the ZIR enters the loop from one place.

#### Why a guess needs a proof

A guess can be wrong:

- `i <= limit` is wrong when the loop adds 2 each time round: `i` can
  step over `limit`.
- `i <= limit` is wrong at the start if `limit` can be negative.
- `i >= 0` is wrong for `while (true) { i += 1; }`: the addition
  wraps past the largest `i32`.

So the solver has to prove each guess, the same way the solver proves
a written invariant. A _turn_ is one run of the loop's body. The
verifier asks two questions:

1. Can the guess be false when the loop starts?
2. If the guess is true when a turn starts, can the guess be false
   when the turn ends?

A `continue` gives a turn a second way to end, and the verifier asks
question 2 for each way. If the solver finds a counterexample to
either question, or gives up, the verifier drops the guess. Nothing
ever relies on a dropped guess. So a wrong guess wastes some time and
cannot make a false clause look proved.

#### Guesses that depend on each other

One guess can be true only because another guess is true:

```zena
var tally = 0;
for (let row in 0..rows) {
  for (let column in 0..columns) {
    if (tally < 1000) {
      tally += 1;
    }
  }
}
```

`tally` is a counter of both loops, because the only assignment to
`tally` adds 1. For the outer loop the verifier guesses `tally >= 0`.
For the inner loop the verifier guesses that `tally` never drops
below the value `tally` had when the inner loop started. The outer
guess is only true because the inner guess is true. (The `if` keeps
the addition from wrapping. Without the `if`, both guesses would be
wrong.)

The verifier does not try to work out which guess depends on which.
The verifier proves all the guesses of a function together, in
rounds:

1. Ask the two questions about every guess. In each question the
   solver may assume all the guesses, with one restriction that the
   next heading explains.
2. Drop every guess that got a counterexample.
3. If step 2 dropped a guess, go back to step 1 with the guesses that
   remain. Some of them may have relied on a dropped guess.

When a round drops nothing, the remaining guesses are proved.

#### Why assuming unproved guesses is safe

This looks circular. Guess A is proved by assuming guess B, and guess
B by assuming guess A. Two false guesses could prop each other up.

The restriction prevents that. A question may assume the guesses at
earlier moments only, and never at the moment the question asks
about.

Take the question "can `tally >= 0` be false when a turn of the outer
loop ends?" The solver may assume `tally >= 0` when that turn started.
The solver may also assume the inner loop's guess whenever the inner
loop was at its top during the turn. The solver may assume nothing
about the end of the turn. The end of the turn is what the question
asks about.

The solver does not follow the loop turn by turn. The solver looks at
one turn, and considers every value the variables could have at the
earlier moments, as long as the guesses hold there.

Now suppose a remaining guess is false at some moment in a real run
of the program. Look at the first moment in that run where any
remaining guess is false. Every remaining guess was true at every
earlier moment of the run. So the run's own values are among the
values the solver considered for the question about this moment, and
with the run's values the guess is false. The run is a counterexample
to that question. But the last round found no counterexample to any
question. So there is no such moment, and every remaining guess is
true in every run.

#### When the verifier proves the guesses

Most clauses need no guess. Proving every guess of every function
with an unproved clause was measured on `packages/verifier`. The
verifier proved 59 guesses, no clause's result changed, and the run
took 38 seconds in place of 28. So the verifier proves the guesses
only when a clause needs them. For each clause:

1. Ask whether the clause can fail, assuming every guess without a
   proof. If the solver finds a counterexample, the verifier reports
   the clause as not proved, and never looks at the guesses. Extra
   assumptions can only hide a counterexample, so a counterexample
   found with them is also a counterexample without them.
2. If step 1 finds no counterexample, the clause is not proved yet,
   because the guesses are not proved. Ask again with no guesses. If
   there is still no counterexample, the clause is proved and the
   guesses did not matter.
3. Otherwise the guesses decide. Prove the guesses in rounds, as
   above. Then ask about the clause one last time, assuming only the
   proved guesses.

If the solver gives up in step 1, the verifier goes on to step 2. If
the solver gives up in step 2, the verifier goes on to step 3.

Step 3 proves the guesses at most once per function. Afterwards every
guess is proved or dropped, and the questions about the function's
other clauses assume the proved guesses from the start.

Step 1 comes before step 2 because most clauses today are not proved:
270 of the 287 in `packages/verifier`. Before guesses existed, an
unproved clause cost one question. An unproved clause usually still
costs one, because step 1 finds the counterexample. A clause that is
proved without guesses now costs two questions. On
`packages/verifier` the difference does not show: the run takes 28
seconds either way.

A report does not mention guesses, neither the proved ones nor the
dropped ones.

#### What the verifier does not find

These still need a written `invariant`:

- a relation between two loop variables, such as `sum == i`, or
  `low <= high` in a loop that moves both;
- a bound on a variable that the loop changes by something other than
  a constant, even when the bound is true;
- a bound by the result of a call. The length of a `GrowableArray` is
  one: the loop's test calls the getter `length` in each turn. The
  verifier knows that two calls with the same arguments and state
  give one result
  ([The same call gives the same result](#the-same-call-gives-the-same-result)),
  and could guess from that. That is not built;

- anything about a loop inside a callee's body, when the verifier
  reads that body ([Reading a callee's body](#reading-a-callees-body)).

[Interval analysis](#interval-analysis) is another way to find a
counter's bounds. [Open questions](#open-questions) has the choice
between interval analysis and guesses.

### Calls

At a call the verifier:

1. proves the callee's `spec requires`;
2. forgets what the callee may have written ([What a call may
   write](#what-a-call-may-write));
3. takes the result as an unknown value of its type;
4. assumes the callee's `ensures` clauses, by the rule under
   [Assumptions](#assumptions), about the result and the state after
   the call.

A callee with no `ensures` therefore tells the caller only the type of
its result. When a clause is not proved with that much, the verifier
may read the callee's body, as the next section says.

### Reading a callee's body

What this section describes is built, for the calls that can run only
one function, two levels deep ("Levels" below says what a level is).
"What is built, and what it costs" below says which
of those calls the verifier reads and which it does not.

In this section a _question_ is one request to the solver about one
clause: can the clause fail? A clause is _proved_ when the solver
finds no values that make it fail. To _read_ a body is to turn it
into formulas that become part of the question.

```zena
class Counter {
  count: i32;
  new(this.count);
}

function make(n: i32): Counter {
  return new Counter(n);
}

function double(n: i32): i32 {
  return n + n;
}
```

None of the three has an `ensures`. By the steps under
[Calls](#calls), a function that calls `double(3)` knows only that
the result is an `i32`, and a function that calls `make(3)` knows
only that the result is a `Counter`. Yet each call can run one
function only, and that function's body says what the result is: 6,
and a new `Counter` whose `count` is 3. An `ensures` that said so
would repeat the body.

**Which calls.** The verifier may read the body of the function that
a call runs when three things hold:

- **The call can run only that function.** That is so for a call of a
  top-level function, of a static method, of a constructor
  (`new Counter(3)` runs `Counter`'s constructor and no other), and of
  a method, getter or setter that no class overrides. It is not so
  for a call that dispatches: a call through an interface, a call of
  a method that a subclass overrides, and a call of a method that a
  class of another package could override, when the package is
  verified without the programs that use it (library-proofs.md, "Open
  operations"). It is not so for a call of a function value either,
  such as a closure held in a variable. The verifier knows a call
  that dispatches by the clauses of the method it names
  ([Overrides](#overrides)), and a call of a function value by
  nothing.
- **The function has a body.** A function that the host provides has
  none.
- **The function is in the package being verified.** What a body says
  is a derived fact, and the verifier uses a derived fact only inside
  the package being verified
  ([Facts across a package boundary](#facts-across-a-package-boundary)).

**When: only for a clause that is not proved without it.** The
verifier first asks about every clause as [Calls](#calls) describes.
Each call's result is an unknown value, and the callee's `ensures`
clauses are supposed. An unknown value stands for every value the body
could return. So a clause that is proved this way is proved whatever
the bodies say, and no body is read for it.

For a clause that is not proved, the verifier asks a second question,
and in it reads the bodies of the calls that the question depends on.
A question depends on a call when its formulas mention the call's
result, or a field, module variable or array element that the call
may write. The
verifier already knows what each function may write
([What a call may write](#what-a-call-may-write)). Reading the body of
any other call would change no formula of the question. Reading one
body can make the question depend on another call: in `g(f(x))`, the
body of `g` uses its parameter, which is the result of `f`. The
verifier then reads the body of `f` too, before it asks.

Two kinds of formula mention a call's result on every path past the
call, whether or not the code there uses the result. A question that
mentions a call's result only inside such formulas does not depend on
the call:

- That a new object is a different object from the older ones. After
  `let a = new A(); let b = new B();` the verifier knows that `b` is
  not `a`, and that formula is part of every question about the code
  that follows. A clause that reads a field of `b` and nothing of `a`
  does not depend on the call that made `a`.
- What the call's own callee ensures about the result. It is part of
  every question about the code after the call, whether or not that
  code uses the result.

Without this exception, every clause of a function that makes ten
objects would read ten constructors.

So when the verifier looks for the calls a question depends on, it
does not search inside these formulas. It passes over them for every
call whose body may be read, whichever call it is looking for, and
only in the place where the formula is supposed after its call. The
same formula can also be the condition that a question asks about,
and there the verifier does search inside it.
Suppose `keeps(tally)` has `requires (tally.count == 5)` and
`ensures (tally.count == 5)`, and assigns no field. Then `tally.count`
is one value before and after the call, and the verifier keeps one
copy of each formula, so the two conditions are one formula. At
`keeps(new Tally(5))` the question about the `requires` asks whether
that formula can be false. The formula reads `count` of the object
that the `new` made, and the first question does not know what that
object holds. So the question depends on the `new`, and the second
question reads the constructor.

A call that may write many fields is one that many questions depend
on. Reading only the bodies that a question depends on saves the
least for such calls.

A clause whose failure is certain gets a second question too, and
that question reads every call of the function whose body may be
read. When a clause can fail, the solver's answer has values for the
arguments of the function being verified. The failure is certain
when, with those arguments, the clause fails whatever the calls
return (`packages/verifier/CONTEXT.md`, "When a failure is a real
one"). Such a question depends on no call, and whatever value a body
shows a call to return, the clause still fails. A body can show one
other thing: that a call before the clause does not return for those
arguments, so that no run with them gets to the clause.

```zena
function mustBePositive(n: i32): void {
  if (n <= 0) {
    throw new Error('not positive');
  }
}

export function afterMust(n: i32): i32
  ensures (result > 0)
{
  mustBePositive(n);
  return n;
}
```

The first question follows the call as if it returns, and its answer
is a negative `n`. No value in that answer is unknown, so the failure
is certain. With the body of `mustBePositive` read, the question is
about the runs in which the body returned, and the clause is proved.
A function has few clauses whose failure is certain, so these
questions cost little.

Where the body of such a callee may not be read, as for a function of
another package, the report of a failure for a negative `n` stays,
and it is wrong. An `ensures (n > 0)` on the callee says what the
caller needs.

The verifier asks no second question in three cases:

- The failure is not certain, and the question depends on no call
  whose body may be read.
- The solver reached its limit on the first question, and gave no
  answer. A later question has the first one's formulas and more, and
  the verifier does not spend the limit again on a clause the solver
  could not settle.
- The clause is a callee's `requires`, and its condition has a value
  that no body gives. One kind is the result of a call whose callee's
  body may not be read, such as a function of another package:
  `packages/verifier` calls the methods of `Terms`, of `packages/smt`,
  and most of them have `requires (this.sort(a) == this.sort(b))` or
  the like. The other kind is an operation that the verifier has no
  formula for, such as a comparison of floats. "What is built, and
  what it costs" below has how many clauses of two packages are of
  this kind.

  A call in a callee's `requires` whose callee's body may be read is
  not of this kind. For `function takesSmall(n: i32) requires
(isSmall(n))`, the second question about the clause at
  `takesSmall(double(2))` reads the body of `double`, which gives the
  argument, and the body of `isSmall`
  ([Pure functions in conditions](#pure-functions-in-conditions),
  "Unfolding").

**What reading a body gives.** The verifier turns the callee's body
into formulas as it does the body of the function being verified, with
the call's arguments in place of the parameters. Then:

- the call's result is the value the body returns, where it was an
  unknown;
- a field or module variable that the body assigns holds the value
  assigned, where it was unknown after the call. One that neither the
  body nor a call inside the body may write keeps the value it had
  before the call;
- an object that the body makes and returns is new: it is a different
  object from every object that the caller already had a reference
  to;
- a loop in the body is known by its invariants, as a loop of the
  function being verified is ([Loops](#loops)). The verifier does not
  follow a loop turn by turn. So a function that computes its result
  in a loop still needs an `ensures` to tell its callers about the
  result;
- what the callee may write still says which objects it left alone
  ([What a call may write](#what-a-call-may-write)). Past a loop that
  assigns a field, the verifier knows nothing of that field, of any
  object. Suppose `fillTo(tally, 10)` assigns `tally.count` in a
  loop, and assigns `count` of no other object. Then the `count` of
  another object is what it was before the call, whether the body of
  `fillTo` is read or not;
- a call inside the body is known by its clauses, as under
  [Calls](#calls);
- a clause inside the body is not asked about again. The callee's
  `requires` is asked about at the call, as today. The callee's own
  `ensures` clauses, and the loop invariants and assertions in its
  body, are asked about when the callee is verified. Where the body
  is read for a caller, the verifier supposes each of those by the
  rule under [Assumptions](#assumptions).

What the verifier learns from a body is true if the call returns. A
call that never returns is no fault of the caller's clause, which
says what is true when the caller returns
([Termination](#termination)).

The verifier follows a call as if it returns, and it does so whether
or not it reads the call's body. After `fillTo(tally, 10)`, which
ensures `tally.count == 10`, a clause that says `tally.count == 5`
fails in every run in which `fillTo` returned. The verifier reports
that failure as certain. The body of `fillTo` has a loop, and nothing
in the body says that the loop ends. So with the body read, whether
the call returns depends on something the verifier does not know. That
does not make the failure less certain: "certain" means that the
clause fails in every run in which the calls before it returned.

What a body that is read can show is that, for the arguments of a
report, there is no such run. `mustBePositive(n)` above does not
return for a negative `n`, whatever else is unknown. A failure for
those arguments is then no failure, and with the body read the
verifier reports none: its question is about the runs in which the
body returned, and for a negative `n` there are none. That is why a
failure that is certain is asked about again with the bodies read.

**The callee's clauses stay.** The callee's `ensures` clauses are
supposed in the first question and in every later one. Reading the
body adds to them and replaces none of them. So:

- When the caller's clause follows from the callee's `ensures`, the
  first question proves it, and the body is never read.
- An `ensures` can tell the caller what reading the body cannot: a
  fact about a result that a loop computed, or one that comes from
  calls further down than the verifier reads. The callee's own
  verification proved that `ensures`, or the program checks it when it
  runs ([Assumptions](#assumptions)).
- Writing a clause on a function does not stop the verifier from
  reading the function's body. If it did, adding
  `ensures (result % 2 == 0)` to `double` could break the proof of a
  caller that needs `double(3) == 6`.

**Levels.** `make(3)` returns the result of `new Counter(n)`, a call
inside `make`'s body. Reading `make`'s body shows that the result is
a new `Counter`. It does not show what `count` holds, because the
call of the constructor is known by the constructor's clauses, and it
has none. So when the second question does not prove the clause, the
verifier asks a third question. In it the verifier also reads the
bodies of the calls inside the bodies it read, where the question
depends on them.

The calls written in the function being verified are level one, and
the calls inside their bodies are level two. The verifier reads two
levels in the first version, so it asks at most three questions about
a clause. A call below the last level is known by its clauses. A
function that calls itself is read like any other: its call of itself
is one level further down, so the reading ends at the last level.
When a proof needs a fact from further down, the author writes it as
an `ensures` on one of the functions in between. The callers of that
function then have the fact without reading further.

The third question follows the rules of the second. It reads the body
of a call of level two only where the second question depends on that
call: the formulas of the second question have in them a value that
is unknown because that body was not read. The one exception is again
a clause whose failure is certain after the second question: its
third question reads the body of every call of both levels that may
be read. In the example below, `relayed` calls `mustBePositive`,
which throws unless `n > 0`.

```zena
function relayed(n: i32): void {
  mustBePositive(n);
}

function afterRelayed(n: i32): i32
  ensures (result > 0)
{
  relayed(n);
  return n;
}
```

The second question reads the body of `relayed`. It does not read the
body of `mustBePositive` for the call inside `relayed`, so it takes
that call to return, and its answer is still a negative `n`. The
third question reads the body of `mustBePositive` and proves the
clause.

The verifier asks no third question when there is no call whose body
the third question would read and the second did not. It asks none
either when the solver reached its limit on the second question.

The reading also ends at level two when a function calls itself.
`countDown(n)` returns 0 when `n <= 0` and otherwise returns
`countDown(n - 1)`. Suppose another function has a clause that says
`countDown(1) == 0`. The call written in that function is level one,
and the call inside its body, `countDown(0)`, is level two. The third
question reads the body for both calls and proves the clause. A
clause that says `countDown(2) == 0` is not proved. There
`countDown(0)` is a call of level three, so its body is not read, and
the verifier does not know what it returns.

Reading a body also makes a callee's own unmarked `ensures` clause
tell the caller more, when the clause's condition calls a function.
Where the callee is known by its clauses alone, the verifier does not
know what the call in the condition returns, so the clause tells the
caller nothing
([Pure functions in conditions](#pure-functions-in-conditions)). But
the program checks an unmarked clause when it runs, with instructions
in the function's own body ([Assumptions](#assumptions)). When the
verifier reads the body, it finds those instructions, the call in the
condition among them. That call is then a call of level two like any
other in the body, and the third question may read its body.

For example, `Scored` extends `Tally`, which declares `var count`,
and `Scored`'s constructor has `ensures (this.count >= 0)`. A read of
an inherited field through the subclass, with `var` or without, is a
call of an accessor that the compiler makes for the subclass, so this
condition calls a function. Another function returns `new Scored(1, 2).count` and has
`ensures (result >= 0)`. The second question about that clause reads
the constructor's function. The call of the accessor is in that
function, and the second question does not know what it returns. The
third question reads the accessor's body for that call, and that
proves the clause. `zena check --verify` does not ask the third question
here yet. The compiler records that accessor as a function of another
file than the one `Scored` is in, so the verifier takes the accessor
for a function outside the files being verified and does not read its
body ([#1610](https://github.com/elematic/zena/issues/1610)). The
verifier's tests show the proof by counting every file of the compile
as a file being verified.

**What keeps the cost down:**

1. No body is read for a clause that the callees' clauses prove.
2. Only the bodies of the calls that the question depends on are
   read. The one exception is a clause whose failure is certain. Its
   second question reads the body of every call written in the
   clause's function that may be read, and its third question also
   the body of every such call inside those bodies.
3. No body is read for a callee's `requires` whose condition contains
   a call.
4. The number of levels is fixed.
5. A loop in a body that is read is not followed turn by turn.
6. Each question has the solver's limit, as today
   ([Cost, the cache and parallel proofs](#cost-the-cache-and-parallel-proofs)).
   When a question reaches that limit, the verifier asks no further
   question about the clause.
7. Only bodies of the package being verified are read.

The number of levels is a count, and the solver's limit is a count of
steps in its search. Neither is a time. So a clause is proved on a slow machine exactly
when it is proved on a fast one.

A clause that no question proves, and whose questions depend on a
call whose body may be read, is asked about up to three times. Most
clauses that are not proved are unmarked, which means neither `spec`
nor `debug`. The program checks an unmarked clause when it runs, so an
unmarked clause that is not proved is no fault. Whether such a clause
should get the second and third question is open
([Open questions](#open-questions), "Reading a callee's body").
"What is built, and what it costs" below has the cost measured for
the part that is built.

**Why the verifier does not read every body in the first question.**

- Every question would carry the formulas of every callee, and of the
  callees' callees down to the last level, whether or not the proof
  needs them. Before it searches, the solver turns every formula of a
  question into gates on single bits. A multiplication of two 32-bit
  numbers becomes thousands of them, needed or not.
- No proof would say which bodies it needs. Every proof of a function
  would have to be made again after an edit to the body of any
  function it calls, down to the last level. Dafny's guide to proofs
  that break under unrelated edits recommends hiding the bodies that
  a proof does not need
  ([Avoiding verification brittleness](https://dafny.org/blog/2023/12/01/avoiding-verification-brittleness/)).
- Because the verifier chooses which bodies to read, it knows which
  bodies each proof read. `zena check --verify --verbose` prints them beside
  "is proved". The key of a proof in the proof cache has those bodies
  in it and no others. Whether the command also says which clauses
  and invariants a proof used is open
  ([Open questions](#open-questions), "What a proof used").

**What this gives up.** A proof that read the body of `double` depends
on that body. An edit to `double` can then break a proof in a
function that calls `double`, and `zena check --verify` reports the failure
at the caller. With clauses alone, an edit to a body can break only
the proofs of the function it is in. The design accepts this inside a
package, where the person who edits `double` is the person who runs
`zena check --verify` and sees the report, and where `--verbose` shows which
bodies each proof read.

**What is built, and what it costs.** Both levels are built, for the
calls that "Which calls" above allows (`packages/verifier/CONTEXT.md`,
"How a callee's body is read").

Of those calls, two kinds that a programmer can write are not read: a
call of an `async` function and a call of a generator. Such a call
returns a `Future` or an iterator before the statements of the body
run. So the value that the body returns is not the value of the call.

One more kind is not read, and no function written in source is of
that kind. The compiler makes small functions that only pass a call
on to another function, such as the function behind a closure. Such a
function returns with a tail call: it calls the other function and
returns what that call returns. The verifier does not read the body
of a function that returns that way.

A function that returns several values is read like any other. One
that is declared to return `inline (i32, i32)` is such a function, and
so is the function that the compiler makes from a superclass's
initializer list, which "Constructors" below describes. Suppose
`bothOf(n)` is declared to return `inline (i32, i32)` and its body is
`return (n, n + 1);`. After `let (low, high) = bothOf(3);`, where the
body of `bothOf` is read for the call, the verifier knows that `low`
is 3 and `high` is 4.

A clause gets its second and third question whatever its marker:
`spec`, `debug` or none. Whether an unmarked clause should get them
is still open
([Open questions](#open-questions), "Reading a callee's body").

In `packages/smt` the first questions prove 38 of 205 clauses and
leave 167. 154 of the 167 get a second question, two of them because
their failure is certain, and 65 of the 154 get a third. One of the
167 is a callee's `requires` with a value that no body gives, and the
last 12 get no second question for one of the other two reasons
above. In `packages/verifier` the first questions prove 30 of 289
clauses and leave 259. 203 of the 259 are a `requires` with a value
that no body gives: nearly all are what a method of `Terms` requires,
and `packages/smt` is another package. 47 clauses get a second
question, none of them for a failure that is certain, and 25 of the
47 get a third.

Most of the second questions in `packages/smt` are about a callee's
`requires` whose condition calls a function, such as
`requires (this.sort(term).isBitVector)`, and read the body of that
function
([Pure functions in conditions](#pure-functions-in-conditions),
"Unfolding"). They are what the further questions cost there. The
second questions take about 2.8 times as long as the first questions,
and the third questions about 1.7 times as long. `zena check --verify` on the
package takes 4.0 seconds, and took 1.65 seconds when no body was read
for a call in a callee's clause. In `packages/verifier` the second
questions take about 26% as long as the first, and the third
questions about 24% as long. The command takes 43 seconds there, and
took 38.5.

Those counts were taken while a bit-vector's width was an `i32` with
`requires (width >= 1 && width <= MAX_WIDTH)` on each function that
takes one. The width now has the refinement type `Width`
([refinement-types.md](refinement-types.md)), so those clauses are
gone: `packages/smt` has 179 clauses, of which the first questions
prove 36, and `packages/verifier` has 265, of which they prove 15.

The second questions prove 12 clauses of `packages/smt` and the third
questions four. Ten of the 16 are a `requires` that calls one
function, at a call whose argument the function being verified just
tested with another function. `Rewriter.#isValue` returns
`terms.isConstant(term) && terms.constantValue(term) == value`, and
`constantValue` has `requires (this.kind(term) == TermKind.Constant)`.
The bodies of `isConstant` and `kind` say that the first operand of
the `&&` is that condition. Four more are in `Terms.unsignedGreater`
and the three methods like it, which are in
[Unfolding](#unfolding). The last two are casts to `Width`, which is
`i32 where (self >= 1 && self <= MAX_WIDTH)`, such as the one in
`Terms.concat`:

```zena
concat(high: Term, low: Term): Term
  requires (this.sort(high).isBitVector && this.sort(low).isBitVector)
  requires (this.width(high) + this.width(low) <= MAX_WIDTH)
{
  let sort = Sort.bitVector((this.width(high) + this.width(low)) as Width);
  // ...
}
```

The second `requires` of `concat` gives the upper limit, because the
two calls of `width` in it are the two calls in the body
([The same call gives the same result](#the-same-call-gives-the-same-result)).
The lower limit comes from the bodies of `Terms.sort`,
`Sort.isBitVector` and `Terms.width`, which the second question reads:
a term whose sort is a bit-vector has a width of at least 1. The cast
is proved to pass, and the program still runs its check
([refinement-types.md](refinement-types.md), "The verifier's
obligations").

No clause of `packages/verifier` is proved by a second or third
question. Nearly all of its clauses are what a method of `Terms`
requires of a term's sort, and the verifier does not read the bodies
of another package. A width there is tested with `is Width` where it
may be 0, the width `termWidth` gives a type that is no integer, and
the test narrows the variable, so the call of `Sort.bitVector` past
the test has nothing to prove.

**Constructors.** `new Counter(3)` is a call that can run one function
only, so everything above applies to it.

The compiler lowers a constructor to one function. The function
checks the constructor's `requires` clauses, computes what the
initializer list gives each field, makes the object, and runs the
statements of the constructor's body. The first question about a
clause knows that the object `new` returned is new, and what the
constructor's `ensures` clauses say. The second question reads the
function, so it knows what each field holds as the function returns:
the argument for a parameter written `this.count`, the product for an
entry `width = w * scale`, and whatever the body assigned to a `var`
field.

For a class with a superclass, the function does not hold the
superclass's part. The compiler makes two more functions from the
constructor of each class above: one for its initializer list and one
for the statements of its body. Call the first the class's
initializer function and the second its body function. In a report
their names are `Floor.<ctor-init>` and `Floor.<ctor-body>` for a
class `Floor`. An initializer function checks the constructor's
`requires` clauses and returns a list of values: what the initializer
list gives each field that the class declares, and then the arguments
of its `super(...)` call, when the class has a superclass of its own.
In the compiler's output it is a function that returns several
values, also when the list has one value. A body function runs the
statements of the constructor's body and then checks the
constructor's `ensures` clauses. The compiler makes one only for a
constructor that has a statement in its body or an `ensures` clause.

The subclass's function calls those functions itself, for every class
above it. Suppose `Lowest` extends `Lower`, which extends `Floor`.
The function of `Lowest`'s constructor computes the values of
`Lowest`'s own fields. It calls `Lower`'s initializer function, which
returns the values of `Lower`'s fields and the arguments of `Lower`'s
`super(...)` call. It hands those arguments to `Floor`'s initializer
function, which returns the values of `Floor`'s fields. It makes the
object from all of those values. Then it calls the body functions,
`Floor`'s first and `Lower`'s after it. All of those calls are
instructions of the function of `Lowest`'s constructor, however many
classes are above `Lowest`. So for a function in which `new Lowest(1)`
is written, the `new` is a call of level one and each of those calls
is of level two, and the third question is the first that can read
them.

Both kinds of function are read like any other. Suppose `Floor` has
the field `var level: i32`, a method `reading()` that returns
`this.level`, and the constructor

```zena
new(start: i32) : level = start {
  if (this.level < 0) {
    this.level = 0;
  }
}
```

and `Raised` extends `Floor` with `new(start: i32) : super(start) {}`.
A function returns `new Raised(3).reading()` and has
`ensures (result == 3)`. The second question about that clause reads
the function of `Raised`'s constructor, in which the value for
`level` is what a call of `Floor`'s initializer function returned.
The third question reads the body of that initializer function, which
returns its argument, 3. It also reads `Floor`'s body function, whose
statements do not assign `level` when it holds 3. The clause is
proved.

The body of an initializer function or of a body function is not read
for a call of level three, which is what its call is when the `new`
of the subclass is itself inside a callee's body. It is also not read
when the class that the function was made from is in another
package. Such a call is known the way any call whose body is not read
is known: past it the verifier supposes the clauses that the function
checks, and forgets what the function may write
([What a call may write](#what-a-call-may-write)).

**What other verifiers do.**

- SPARK analyses a local subprogram that has no contract in the
  context of each call, because every call of a local subprogram is
  known. It does that only for a subprogram without a contract
  ([Contextual analysis of subprograms without contracts](https://blog.adacore.com/contextual-analysis-of-subprograms-without-contracts)).
- Dafny shows a caller the body of a function, and has `opaque` to
  hide one.
- Corral, a checker for programs in Boogie, starts with no body read
  and reads bodies as its search needs them. Its authors call this
  stratified inlining
  ([Corral: A Solver for Reachability Modulo Theories](https://www.microsoft.com/en-us/research/publication/corral-a-solver-for-reachability-modulo-theories/)).

### Pure functions in conditions

A condition often calls a function: `spec requires (isPort(n))`. The
function has no clause that says what it computes, and its meaning is
its body. The verifier can know such a call in two ways. Without
reading the body, it knows that the call has the result of another
call with the same arguments in the same state. And it can read the
body.

Across a package boundary, non-`@transparent` callees remain opaque: the
verifier uses only their signatures, write bounds, and contract clauses.
A dependency can opt a concrete `readonly` function, `readonly` method,
or non-`mutating` getter into cross-package unfolding with the
`@transparent` decorator. A `@transparent` body must be a single
`return <expr>;` statement (or expression body); multi-statement bodies
use an explicit `spec ensures` clause. The checker also forbids `#`-private
member accesses in a `@transparent` body and enforces read-only purity on
`@transparent` getters. In generated API documentation (`zenadoc`) and IDE
hover, a `@transparent` declaration is rendered as a synthesized
`spec ensures (result == (<expr>))` clause with `@transparent` omitted, so
callers see the guarantee directly and refactors to an explicit `spec ensures`
keep rendered docs identical. When a proof reads a `@transparent` callee,
the verifier records it in `ClauseResult.bodiesRead` and `zena-proofs.json`
hashes the callee's full normalized body so edits to it invalidate
downstream proof records.

#### The same call gives the same result

Before any body is read, one thing is already known about a function
that changes nothing: called again with the same arguments, while what
it reads is unchanged, it returns the same value.

```zena
if (terms.kind(term) == TermKind.Variable) {
  return terms.variableNumber(term);
}
```

`variableNumber` has `requires (this.kind(term) == TermKind.Variable)`.
The `if` already called `kind(term)`, and nothing was written between
that call and the call of `variableNumber`. So the `kind(term)` in the
clause has the result the `if` tested, and the clause is proved. The
body of `kind` is not read. This is built.

The verifier gives two calls one unknown for their result when all of
this holds:

- Both call the same function, and the call can run only that
  function ([Reading a callee's body](#reading-a-callees-body), "Which
  calls").
- The function writes nothing a caller can see and never suspends.
- On every path to a return, the function reads only fields, module
  variables and array elements that the verifier keeps track of. A
  call of a host function, a call through a function value and a read
  of linear memory are none of those.
- The function returns one integer or boolean. A function that returns
  an object may make a new one each time.
- The arguments are the same, and each field, module variable and
  array type that the function reads holds the same at both calls.

What a function writes and reads comes from its write bound
([What a call may write](#what-a-call-may-write)), which now also has
what the function reads on a path that returns. A read on the way to
a `throw` does not count: an index out of bounds makes an error that
records a stack trace, and the host function for that would otherwise
make almost every function read everything.

"The same" is decided without the solver. The verifier keeps one term
for each distinct formula, so two arguments are the same when they are
one term, and a field holds the same at two calls when no write to it,
through any reference, lies between them. So `f(a)` and `f(b)` are two
unknowns even where `a == b` is known. Unknown functions in the solver
([The solver](#the-solver), "Parts") would say that the two are equal,
and are not built.

The two calls can be anywhere the verifier translates a call: in the
function being verified, in a callee's clause, in a body that is read,
or in the constructor that made an object
([Facts across a package boundary](#facts-across-a-package-boundary),
"From a class's constructors"). A constructor with
`requires (isPort(n))` that stores `n` in a field without `var` says
that `isPort(port.n)` holds of every object, when `isPort` reads
nothing that can change.

When a clause is not proved this way and the body of one of the calls
is read, what the body returns is said of every call with that
result.

Like a write bound, what a function reads comes from its body, in
another package as much as in this one ([Open questions](#open-questions),
"Proofs that depend on a dependency's bodies").

#### Unfolding

The verifier reads the body of a function called in a condition, with
the call's arguments in place of the parameters. This document calls
that _unfolding_. The call is inside a clause, and the rules of
[Reading a callee's body](#reading-a-callees-body) apply to it as to a
call in code: the body is read when the clause is not proved with the
call's result unknown. Whether the body of a function of another
package may be unfolded is open ([Open questions](#open-questions),
"Reading a callee's body").

As built, two kinds of call in a clause are unfolded. A call in a
clause of the function being verified is an instruction of that
function like any other call. A call in a callee's `requires` is
unfolded where the clause is asked about, at each call of the callee:

```zena
function isSmall(n: i32): boolean {
  return n < 10;
}

function takesSmall(n: i32): i32
  requires (isSmall(n))
{
  return n;
}
```

At `takesSmall(3)` the first question has an unknown for the result
of `isSmall(3)` and does not prove the clause. The second question
reads the body of `isSmall` for the call in the clause, and proves it.
`takesSmall(30)` is then reported as failing every time. The levels
count as they do in code
([Reading a callee's body](#reading-a-callees-body)): a call in the
clause is of the level of the call of `takesSmall`, and a call inside
the body of `isSmall` is one level further down.

Unfolding matters most where two calls differ only in how they are
written. In `packages/smt`:

```zena
unsignedGreater(a: Term, b: Term): Term requires (this.#sameWidth(a, b)) {
  return this.unsignedLess(b, a);
}
```

`unsignedLess` has the same clause, so the call requires
`#sameWidth(b, a)`. That is another call than `#sameWidth(a, b)`: the
arguments are other terms. The body of `#sameWidth`, read for both
calls, says that the two give one result.

When a clause needs the body of a function that a callee's `requires`
calls, the verifier reads that function's body at every such call of
it in the function being verified, and not only at the call the clause
depends on. A function often makes many calls whose clauses call the
same few functions. Read one call at a time, each of those clauses
would need its own copy of the function's formulas and its own solver.

Four things are not built:

- A call in a callee's `ensures` is not unfolded. Its result is an
  unknown that only the rule above says anything of.
- Whether a function called in a condition is pure is not checked. A
  call that writes is read as a call in code is.
- The rule for recursive functions below. The language has no
  `decreases` clause yet, and a recursive function is unfolded like
  any other, down to the two levels.
- A failure in the code after `takesSmall(n)` is not reported as
  certain when it rests on what the body of `isSmall` says of `n`.
  The path past the call has what the unfolded body says. The facts
  that decide whether a failure is certain do not have it yet.

A function called in a condition has to be pure. A recursive one has
one more rule, which the next paragraph states. The reason for it: in
code, what the verifier learns from a body is true if the call
returns, and a call that never returns breaks no clause. A condition
has to have a value, and a call that never returns gives it none.

A recursive pure function is unfolded only if it has a `decreases`
clause ([Termination](#termination)). Without one a call of it is
known only as a call that is not unfolded is: by the result it shares
with the same call made elsewhere.

Unfolding a recursive function has to stop somewhere. The verifier
unfolds a fixed number of levels, and below that the call is the
unknown function again. Dafny and F\* call the number fuel. A proof
that needs more levels says so with a lemma or an assertion, which is
an edit the author can see, where a larger default would make every
question about the function larger.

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
  function from each non-null reference to its class. An allocation
  gives a reference that differs from every reference there was
  ([Objects the body made](#objects-the-body-made)).
- **Immutable fields**, and so records, tuples and case classes, are
  functions of the reference. No call or assignment changes them, and
  an allocation produces a reference whose fields are the values
  given. In the solver such a field is a map that is never stored
  into, which costs what an unknown function costs: a value for each
  read, and equal values for equal references.
- **Mutable fields** are one map per field declaration, from reference
  to value. An assignment `a.count = v` produces a new map that differs
  at `a`. A later read of `b.count` then gives `v` if `b` is `a` and
  the old value otherwise, which is how two names for one object are
  handled. The key is the field's declaration, so a read through a
  subclass uses the same map.
- **Arrays** are a map from reference to contents and a length, and
  the three kinds of array cost differently:
  - an `ImmutableArray`'s contents and length are functions of the
    reference, as an immutable field is;
  - a `FixedArray`'s length is such a function too, and its contents
    are one map per element type from a reference and an index to the
    element. An element assignment changes the map at one place, and
    a call forgets it as it forgets a mutable field;
  - a `GrowableArray` is a class over a `FixedArray` and a length
    field, and is read as that class. What its clauses can say about
    its contents is open ([Open questions](#open-questions)).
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
a method that cannot be overridden) the bound is inferred: the set of
fields and module variables the function and the functions it calls
may write. The verifier forgets those and keeps the rest.

The verifier infers the set from the ZIR it is handed, which names
each field and module variable written and each function called
(`packages/verifier/src/writes.zena`). This is a second inference
beside the checker's (pure-functions.md, "Inference"), which reads
syntax and answers whether a function writes anything. The two have to
agree where both speak, and a later step can have the checker's
inference keep the set too, so that a hover and the verifier say the
same. [unit-analysis.md](./unit-analysis.md) proposes the reverse: one
inference on ZIR, which the checker's rule reads.

The set also says of which objects each field may be written. Most
methods write the fields of the object they are called on and nothing
else, and the ZIR shows it: the object written is the function's first
parameter. For such a write the verifier keeps the field's map and
forgets its value at the argument alone, so what was known of every
other object's field holds after the call. A write through a reference
the callee read out of a field can be to any object, and forgets the
whole map.

For a call that dispatches, the function that runs is not known when a
library is verified alone, so the bound has to be declared:

- A member that is read-only writes nothing, and every implementation
  and override has to be read-only too (pure-functions.md,
  "Declaration"). That is a method or accessor declared `readonly`, a
  getter that is not `mutating`, `operator ==` and `hashCode`. The
  verifier forgets nothing.
- Any other dispatched call may write any mutable field, array or
  module variable. The verifier forgets them all.

So reading a getter through an interface, or of a class a client can
extend, costs the verifier nothing, and neither does `==`. A call of a
method that is not marked does.

A field is read as read-only too. A subclass may override a field with
a `mutating` getter (pure-functions.md, "Members that are read-only
without saying so"). In a program's own compile the read is then a
call of that getter, and the verifier forgets what it has to. In a
library compile the verifier does not know of the subclass, and a
proof that kept a fact across the read does not hold for it.

A call of a function value is treated as a dispatched call that is not
read-only.

A bound that is inferred comes from the callee's body, in another
package as much as in this one. A proof can therefore depend on a body
in a dependency, and that is accepted for now (pure-functions.md,
"Across packages").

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

### Objects the body made

An object the body allocated differs from every object there was
before, so a write to it changes nothing the function was given, and a
write to anything else does not change it. The verifier says this at
the allocation: the new reference is unequal to each reference the
body holds at that point. A reference the body reads later, out of a
field that was written before the allocation, is an older object too.
Saying that needs a record of which objects exist at each point, and
is left until a proof needs it.

While such an object has not left the body (it has not been stored in
a field, passed to a call or returned), no callee can reach it, and
its fields keep their values across calls. The verifier can go
further for it and keep its fields as plain values, one per field,
with no map at all. Compilers call this scalar replacement, and the
optimizer's escape analysis is the same question. It is worth doing
when the questions about maps become the slow ones, and not before.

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

A generic function has one body for each way its type parameters can
be represented: one for every class argument, one for every interface
argument, and one for each primitive or structural type used
(template-zir.md calls these pins). The verifier proves each body it is
given.

A library compile makes the body for class arguments by specializing
the function with a stand-in class, and the one for interface
arguments with a stand-in interface
([library-proofs.md](./library-proofs.md), "Stand-in type arguments").
In those bodies a value of type `T` is a reference the verifier knows
nothing more about, and every operation that depends on `T` is an open
operation. A proof of the body for class arguments holds for every
class.

A package verified alone proves the bodies for class and interface
arguments, and for the primitive and structural types its own code
uses. A nullable class, `Foo | null`, is one of the structural types:
the body for class arguments does not cover it. A program that
instantiates the function at another primitive or structural type
proves that body then. An obligation in a generic body can therefore
fail in a program for a type argument the package never used, and the
report names the instantiation.

## Proof-only code

The solver proves many conditions unaided and fails on others that are
true: ones that need a fact it did not think to derive, or an argument
by induction. Proof-only code is how an author, or a tool acting for
one, supplies the missing step. It is type-checked like any code and
compiles to nothing in a release build.

The parts below are listed in the order they would be built.

### Intermediate assertions

`assert (c);` is a clause in statement position. It has the three
kinds every clause has:

- `assert (c);` is checked at run time and throws a `ContractError`;
- `debug assert (c);` is checked in test and debug builds;
- `spec assert (c);` is proved, and a release build does not run it.

After any of them the verifier assumes `c`, by the rule under
[Assumptions](#assumptions). A `spec assert` serves two purposes:
it splits one hard solver obligation into two easier ones, and once
proved it supplies `c` as a fact to the specified flow rules and value
analysis below it ([value-analysis.md](./value-analysis.md)), letting
complex arithmetic satisfy refinement types without a run-time `as`
cast.

```zena
function midpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  spec ensures (lo <= result && result <= hi)
{
  spec assert (hi - lo >= 0);
  return lo + div(hi - lo, 2);
}
```

### Lemmas and `spec` functions

A `spec` function (or `spec` method) exists only for verification. It is
type-checked like any function, verified by the verifier, and erased from
run-time WebAssembly output. A `spec` function whose body establishes a
postcondition acts as a lemma: calling it from proof-only code gives the
caller its `ensures`, having proved its `requires`:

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

spec function negativesIsBounded(items: ImmutableArray<i32>, n: i32): void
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

- `spec` modifies `function`, `export function`, and class/interface
  methods. Inside `spec` code, bare `requires`, `ensures`, `invariant`,
  and `assert` clauses are implicitly `spec` clauses; `debug` clauses
  are rejected.
- A `spec` function or method may be called only from `spec` clauses,
  other `spec` functions/methods, or `spec` statements.
- A recursive `spec` function or method must declare a `decreases` clause.
- A `spec` function or method may not mutate non-`spec` state or throw.

### Proof-only statements

`spec` in front of a statement makes it proof-only and erases it from
run-time code:

```zena
spec negativesIsBounded(items, items.length);
spec let before = total;
spec var steps = 0;
spec {
  steps += 1;
  assert (steps > 0);
}
```

A proof-only statement may call `spec` functions/methods, declare `spec`
variables that only `spec` clauses and proof-only statements can name,
and assign to those `spec` variables. It may not mutate non-`spec` state,
throw, or jump out via `return`, `break`, or `continue`. `spec assert (c);`
is one such statement.

### Model fields

A class's clauses have to say what its methods do without saying how
the class stores things. A `GrowableArray` keeps a buffer that is
longer than what it holds, and a count. Its users think of it as a
list of elements. `push` should promise "the list is the old list with
`value` at the end", and should not mention the buffer, which `push`
may replace with a larger one.

A model field is that list, written down. It is a member of the class
that exists only for proofs: `spec` clauses, lemmas and proof-only
statements can read it, the program cannot, and it takes no memory in
any build. Dafny calls such a field a ghost field, and JML a model
field. This design calls it a model field because it holds the model
of the object its users reason with.

```zena
final class GrowableArray<T> {
  var #buffer: FixedArray<T>;
  var #length = 0;

  /** The elements, first to last. */
  spec contents = ImmutableList.of(this.#buffer, this.#length);

  push(value: T): void
    spec ensures (this.contents == old(this.contents).push(value))
  { … }

  readonly operator [](index: i32): T
    requires (0 <= index && index < this.length)
    spec ensures (result === this.contents[index])
  { … }
}
```

`ImmutableList<T>` (in `zena:core`, re-exported by `zena:collections`),
`ImmutableMap<K, V>`, and `ImmutableSet<T>` (in `zena:collections`) are
ordinary run-time immutable value collections with extensional `operator ==`
and pure update methods (`push`, `pop`, `set`, `slice`, `concat`, `has`,
`get`, `keys`, `remove`, `add`, `union`, `intersect`, `difference`,
`isSubsetOf`). Because they are real collection types rather than proof-only
duplicates, the same types work both in run-time code and in `spec` clauses
and model fields.

A caller then proves things about an array from its clauses alone:

```zena
items.push(4);
items.push(9);
spec assert (items[items.length - 1] == 9);
```

**Two ways to give a model field its value.** A class picks one for
each `spec` model field.

- **Derived (`spec name = expr;` or `spec name: T = expr;`)**: the field
  is a pure expression over the class's fields, evaluated on demand
  against the current heap (and against the entry heap inside `old(...)`).
  Nothing has to be kept up to date, and the field cannot disagree with
  the object. `push`'s body is proved against its clause by evaluating the
  definition: after the body, the first `#length` elements of `#buffer`
  are the old ones followed by `value`.
- **Mutable ghost (`spec var name = init;` or `spec var name: T = init;`)**:
  the field is initialized at construction and updated inside `spec { ... }`
  statements (`spec { this.entries = this.entries.set(k, v); }`). This
  suits a class whose storage is too irregular to describe in one
  expression; the verifier tracks it per object in the heap just like a
  mutable field, while runtime codegen erases it completely (zero bytes in
  Wasm structs and zero runtime instructions).

**A model field is the class's choice, and a class can have several.**
Nothing is called `contents` or `view` by rule, and a model field is
not one per collection inside the object. `StringBuilder` is the
example: one target keeps a list of chunks and another a host string,
and in both the model is one field, the text appended so far. The
chunks are how it is stored, and no clause of `append` or `toString`
mentions them. A map might have one model field of type
`ImmutableMap<K, V>`, or separate fields for keys and values. A list of
lists has its own `ImmutableList`, whose elements have model fields of
their own: `outer.contents[i].contents`.

**Names.** A `spec` model field declared in a class is named like any
member of the class, and its author picks a name that is free there. An
interface can declare its model field under a regular name (as the standard
library does on `Array<T>`, `Map<K, V>`, and `Set<T>`) or under a symbol
when avoiding name collisions with implementing classes:

```zena
interface Array<T> {
  spec contents: ImmutableList<T>;
  length: i32 { get; }
  readonly operator [](index: i32): T
    requires (index >= 0 && index < this.length)
    spec ensures (result === this.contents[index]);
}

interface MutableArray<T> extends Array<T> {
  operator []=(index: i32, value: T): void
    requires (index >= 0 && index < this.length)
    spec ensures (this.contents == old(this.contents).set(index, value));
}

interface Map<K, V> {
  spec entries: ImmutableMap<K, V>;
  size: i32 { get; }
  get(key: K): inline (true, V) | inline (false, _)
    spec ensures (this.entries == old(this.entries) && this.size == old(this.size))
    spec ensures (
      if (let (true, v) = result)
        (this.entries.has(key) && v === this.entries[key])
      else
        !this.entries.has(key)
    );
  operator []=(key: K, value: V): void
    spec ensures (this.entries == old(this.entries).set(key, value));
}
```

A call through an interface is known by the interface's clauses
([Overrides](#overrides)), so the interface is where the shared model
has to be declared for polymorphic code to reason about any `Array`,
`MutableArray`, `Map`, or `Set`. A class gives its concrete definition for
the field by a derived definition or a `spec var` field (for example,
`GrowableArray` derives `contents` from its backing buffer, `HashMap`
maintains `spec var entries`, and `MapBackedSet` derives
`spec elements = this.#map.entries.keys()`). When checking an implementing
class method against inherited interface clauses, the verifier dispatches the
model field to the class's concrete `spec` field; when verifying an abstract
caller against the interface, the model field is tracked as a per-object
slot preserved across `readonly` calls and updated by the interface method's
`ensures` clauses on mutating calls.

**What the solver does with immutable collections.**

- **`ImmutableList<T>`**: length in the shared lengths array (`>= 0`) and
  elements in a dedicated array keyed by `(ref, index)`. `empty`, `of`,
  `length`, `[]`, `set`, `push`, `pop`, `slice`, and `concat` emit direct
  element/length facts plus copy axioms instantiated over the candidate
  index pool; extensional `==` uses a Skolem witness index and
  candidate-index instantiation.
- **`ImmutableMap<K, V>`**: size (`>= 0`), membership (`(ref, key) -> bv1`),
  and values (`(ref, key) -> val`) for 32-bit keys (`i32`, `u32`, `boolean`,
  `String`, and references). `empty`, `size`, `has`, `get`, `[]`, `set`,
  `remove`, `keys` (producing an `ImmutableSet<K>` with matching membership
  and size), and extensional `==` instantiate frame and extensionality
  axioms over the candidate key pool (shared with quantifier indices when
  quantifiers are present).
- **`ImmutableSet<T>`**: size (`>= 0`) and membership (`(ref, elem) -> bv1`)
  for 32-bit elements. `empty`, `size`, `has`/`[]`, `add`, `remove`,
  `union`, `intersect`, `difference`, `isSubsetOf`, and extensional `==`
  use Skolem witnesses and candidate-element instantiation.

**What has to hold for the model to be the class's own.** `a.push(x)`
must not change `b.contents` for another array `b`. With a `spec var`
ghost field, per-receiver write bounds already preserve `b`'s field when
`a !== b`. With a derived model defined over `#buffer`, that is true only
if no two arrays share a buffer, and nothing outside the array writes to
its buffer. The same question arises for any class that keeps its state in
another object. The verifier needs it as a fact: the object a private field
holds is reached through that field alone. A field whose value is only
ever a new object or one handed over for good has that property, which is
what an `Own` of an ordinary class says
([Open questions](#open-questions), "What an `Own` says"). This part
is not designed, and it decides how useful a derived model's clauses are
to a caller that holds two collections.

### Termination

`decreases (e1, e2, ...)` is a proof-only clause on a function, method,
or loop. Each `e_i` is a pure integer expression; a multi-element tuple
is ordered lexicographically. The verifier computes strongly connected
components of the call graph and proves that every component is
non-negative at entry and strictly decreases (lexicographically) at each
recursive call in the same SCC or at each loop back-edge.

The clause is required in two places, and optional elsewhere:

- on a recursive `spec` function or method, since a lemma that calls
  itself forever proves anything;
- on a recursive pure function the verifier is to unfold in contract
  clauses, for the same reason.

Ordinary code does not have to terminate. A proof of an `ensures` says
what is true if the function returns.

### Quantifiers

A condition such as "every item is at most `max`" ranges over a
collection or over all values of a type. `forall` and `exists` expressions
are valid inside contract clauses (`requires`, `ensures`, `invariant`,
`assert`, `where`) and `spec` code:

```zena
spec ensures (forall (let k in 0..items.length) (items[k] <= result))
spec ensures (exists (let x in items) (x == result))
spec ensures (forall (let e in map) (e.value > 0))
spec ensures (forall (let k: i32) (result.has(k) == (m.has(k) || k == key)))
```

A bounded quantifier ranges over a bounded `i32` range (`lo..hi`), an array
(`FixedArray<T>`, `ImmutableArray<T>`, `GrowableArray<T>`, `Array<T>`,
`MutableArray<T>`), an immutable collection (`ImmutableList<T>`,
`ImmutableSet<T>`, `ImmutableMap<K, V>`), or (at run time) any
`Iterable<T>`, and may be nested arbitrarily. Unbounded ranges (`0..`,
`..n`, `..`) are rejected. Type-domain quantifiers
(`forall (let x: T) (body)` and `exists (let x: T) (body)`) are permitted
only in `spec` clauses and `spec` code.

- **Run time**: In unmarked and `debug` clauses, a bounded quantifier
  lowers to a short-circuiting loop.
- **Verification**: For integer ranges, arrays, `ImmutableList`,
  `ImmutableSet`, `ImmutableMap`, and `spec`-only type domains, the
  verifier skips the lowered loop and translates the quantifier body once
  over a placeholder variable (or synthetic `MapEntry` for `ImmutableMap`),
  emitting sound equivalence axioms via Skolem witnesses and candidate-term
  instantiation (array indices, map/set keys, parameters, loop variables,
  bounds, constants, and Skolem neighbors `k ± 1`), including post-edge
  cloning for inductive loop invariants.

## Provers

An obligation goes to three provers in turn, cheapest first, and stops
at the first that proves it:

1. **The evaluator** of pure-functions.md runs a condition whose
   operands are all known at compile time. It needs no lowering, and
   answers true or false.
2. **Value analysis** ([value-analysis.md](./value-analysis.md))
   proves facts along control flow in one pass over open ZIR using
   fixed rules (ranges, Pentagons ordering, short-circuit tests and
   pure-call congruence). It answers "proved" or nothing.
3. **The solver** decides the rest, and is the only one that produces a
   counterexample.

### Value analysis (interval and relational analysis)

The analysis computes, for each integer value in a function's ZIR, a
range the value always lies in:

```zena
var i = 0;
while (i < items.length) {
  total += items[i];
  i += 1;
}
```

`i` starts at 0 and only grows, and inside the body it is below
`items.length`, which is at most the largest `i32`. So `i` is in
`0..2147483647` at the top of the loop, `i += 1` cannot wrap, and
`i >= 0` holds at `items[i]`. An author would otherwise have to write
`invariant (i >= 0)` for the solver to know that.

The analysis walks the graph once per loop nest:

- a constant, a refinement's predicate and a `requires` such as
  `n >= 0` give a value its first range;
- an operation gives its result a range from its operands' ranges, and
  the full range of the type when the operation could wrap;
- a branch narrows the ranges on each side by its condition;
- where paths meet, the range is the smallest that covers both;
- at a loop header it repeats until the ranges stop changing, and moves
  a bound that keeps growing straight to the type's limit, so the
  repetition ends.

This is abstract interpretation over intervals, which compilers use to
remove bounds checks. Here it does two things:

- **It proves obligations.** A condition that compares a value with a
  constant, or two values whose ranges do not overlap, is proved from
  the ranges alone.
- **It gives the solver loop invariants.** The ranges at a loop header
  are facts the analysis has proved, and the solver assumes them. The
  bounds of a counter are the commonest invariant an author has to
  write, and these need not be written.

A range relates a value to constants. A fact that relates two values,
such as `lo <= hi`, is beyond it and goes to the solver. Domains that
track such relations exist, and are a later step if the solver's share
of the work turns out to be large.

Interval analysis is not built. Interval analysis would have given
the solver loop invariants. The verifier gets a counter's bounds
another way:
[it guesses them, and the solver proves the guesses](#loop-facts-the-verifier-finds).

## The solver

The solver is written in Zena and is part of the compiler. It decides
formulas over bit-vectors, arrays and uninterpreted functions, without
general quantifiers, which is the fragment
[The theory](#the-theory) needs.

### Why the compiler has its own

A build has to prove `spec` conditions ([Builds](#builds)), so the
solver has to be wherever the compiler is: the `zena` command, the
language service, and the playground in a browser. An external solver
is a separate program to install, cannot be spawned in a browser, and
changes its answers between versions on a schedule the compiler does
not control. See [An external solver](#an-external-solver) and
[A solver compiled to WebAssembly](#a-solver-compiled-to-webassembly).

A solver for this fragment is small next to a general one. MiniSat,
the SAT solver many others began from, is 2,200 lines for its core and
5,300 in all. Bitwuzla, a leading bit-vector solver, is 102,000 lines,
of which 4,600 turn bit-vector operations into circuits and 13,500
simplify terms. The parts below come to about 10,000 lines of Zena.
The rest of a solver like Bitwuzla or Z3 is general quantifiers,
floats, strings, and heuristics for hard instances, none of which this
design uses.

### Parts

- **Terms.** Formulas as shared nodes with a type: booleans,
  bit-vectors of a width, arrays, and applications of unknown
  functions. The verifier builds terms directly.
- **A rewriter.** Constant folding and simplification, before anything
  else sees a term.
- **A bit-blaster.** Each bit-vector operation becomes a circuit of
  boolean gates: an adder for `+`, a shift-and-add multiplier for `*`,
  a divider, a barrel shifter, comparators.
- **A SAT solver.** Conflict-driven clause learning with watched
  literals, restarts, and deletion of learned clauses. It solves under
  assumptions, so the obligations of one function share one instance.
- **Arrays and unknown functions.** A read from an array after writes
  to it, and two applications of one function, are constrained by the
  facts that relate them, added as the solver finds it needs them.
  Which applications must be equal is tracked by congruence closure.
- **Models.** When a formula can be satisfied, the values of its
  variables, arrays and functions, which become the counterexample in
  a report.
- **An SMT-LIB printer and reader.** Standard solvers read SMT-LIB 2.
  The printer writes any query for one of them, and the reader runs
  published benchmarks through this solver.

The SAT solver is a package of its own, `packages/sat`, since it is
useful apart from the verifier. It was built and measured before the
rest, because a SAT solver's inner loop works on flat arrays of
integers and nobody had measured that kind of code in Zena. It is a
port of MiniSat's core that makes the same search, decision for
decision, so the two can be timed against each other on equal work:

| engine   | instances                                                     | time against native MiniSat |
| -------- | ------------------------------------------------------------- | --------------------------- |
| wasmtime | 399 random 3-SAT from SATLIB and 73 from SAT competitions     | 1.7                         |
| V8       | one generated instance of 800,000 conflicts (1.7 on wasmtime) | 1.2                         |

The extra time on wasmtime is in how that engine compiles a read or
write of an array element. The package's README (#1364) has the method
and the numbers per family.

### Checked answers

A solver the compiler's soundness rests on has to be checkable, and
both of its answers are:

- "Satisfiable" comes with a model. Evaluating the formula on the
  model confirms it.
- "Unsatisfiable", which is what proves an obligation, comes with a
  proof from the SAT solver: the clauses it learned, in order. A small
  checker replays them. The checker is independent of the solver's
  search, so a bug in the search cannot make a false proof pass.

The rewriter and the bit-blaster are not covered by either check. They
are tested by comparison: the test suite prints every query it makes in
SMT-LIB and runs Z3 on it, and the two solvers have to agree.

### Limits

Each query has a budget counted in SAT conflicts. The count does not
depend on the machine, so one compiler version gives one answer
everywhere. A query that exhausts it is reported as "not proved within
the limit", which is a different message from a counterexample. For
scale, on wasmtime the SAT solver gets through over 100,000 conflicts
a second on small random instances and about 13,000 on large
structured ones.

Bit-vector multiplication and division make large circuits. A
condition that multiplies two unknowns may exhaust the limit, and this
solver will give up on some conditions that Z3 or Bitwuzla would
prove. `zena check --verify --solver z3` runs an installed Z3 on the queries
that were not proved and reports its answers, which tells the author
whether a condition is false or only needs an intermediate assertion.
Only the built-in solver's answer counts for a build, so that a build
does not depend on what is installed.

## Builds

The compiler never relies on a `spec` condition it has not proved,
and no build runs one. `zena build --verify` runs the verifier and strips
proved runtime clauses and casts; running verification automatically in
every build awaits per-function incremental proof caching.

### What each marker means

| marker   | when the program runs            | proof                                                  |
| -------- | -------------------------------- | ------------------------------------------------------ |
| unmarked | checked, in every build          | attempted by `zena check --verify`; never required     |
| `debug`  | checked in test and debug builds | attempted; never required; relied on when it is proved |
| `spec`   | never                            | required, in every build                               |

`spec` means "prove this", and `debug` means "run this in tests".
An earlier version of this section had test builds run every `spec`
condition in place of proving it. That works only while every
condition can be run, and a condition will not always be: one may hold
an unbounded quantifier or a value that exists only for proofs
([Two kinds of condition](#two-kinds-of-condition)), and one that can
be run may cost a pass over an array at every call.

A condition can have no value. `div(total, n) >= 0` has none when `n`
is 0, `values[i] > 0` has none when `i` is not an index of `values`,
and a condition that calls a function has none when the call throws.
What that means for a proof depends on whether the program computes
the condition:

- A build that runs a clause computes its condition, and the run stops
  where the computing traps or throws. No run goes on past the clause
  without a value for it. So an unmarked clause is proved when the
  condition is true in every run that gets a value for it.
- No build runs a `spec` clause, and a release build runs no `debug`
  one. A call of `share(total: i32, n: i32)`, which has
  `spec requires (div(total, n) >= 0)`, with `n` 0 goes on into the
  body of `share`. So a `spec` or `debug` clause is proved only when
  the verifier shows two things: that the computing of the condition
  gets to its end, and that the condition is true. `share(10, 0)` is
  reported as a call that does not meet the clause.

The body of `share` may then use both: past the clause, `n` is not 0.
A `debug requires` is different: the body is not verified with it
supposed, and in a release build nothing computes it. So the code
after it is verified without anything that the computing of its
condition would show. The same holds for the code after a `debug` or
`spec` clause that is not proved, and for an `old(e)` in such a
clause: no build that leaves out the clause computes `e` when the
function is entered.

Only what can stop the computing has to be shown: a divisor that may
be 0, an index that may be out of bounds, a reference that may be
null, a call that may throw. A fact that is true whether or not the
condition is computed is used as it is in any other proof. An array's
length is not negative. A value whose type has no null is not null. A
call that returns keeps what its callee ensures. So
`spec ensures (values.length >= 0)` is proved for a parameter
`values: FixedArray<i32>`: the read of the length cannot trap, and no
length is negative.

As built, "the computing gets to its end" covers a division, an array
read, a read through a reference whose type allows null, and a call
whose body the verifier reads. A call whose body is not read is taken
to return, as everywhere else. A cast that fails because the object
is of another class is not modelled anywhere yet.

### What a build proves

Every build proves the `spec` conditions of the functions it
compiles, and fails when one is not proved: `zena build`, `zena run`
and `zena test` alike. A test build is no exception, because it relies
on the same facts a release build does.

A proof that is broken in the middle of an edit would then stop the
tests from running. For that there is a flag (its name is open) that
lets a build go on with the unproved conditions supposed true. It
prints each one, and it is for the author's own loop, not for CI or a
release. A supposition that is false can give a wrong value or a trap.
It cannot break memory safety: WebAssembly still checks every cast and
every index.

With its `spec` conditions proved, the compiler can use what they
say:

- a `spec requires` narrows in the body, as an unmarked one does;
- a cast to a refinement that is proved has no check;
- an unmarked clause that is proved can lose its check, where the
  author asks for that.

A build attempts the `debug` clauses too, since a proved one is a fact
that the proof of a `spec` condition may need
([Assumptions](#assumptions)). Failing to prove one is not an error.
It does not attempt unmarked clauses: the program checks them, so what
follows them supposes them already, and whether one could fail is
`zena check --verify`'s to report.

### `zena check`, `zena build` and `--verify`

Verification shares one pipeline and one cache with `zena check` and
`zena build` ([checks-and-proofs.md](./checks-and-proofs.md#commands)):

|                          | `zena check`                                 | `zena check --verify`        | `zena build`                                 | `zena build --verify`        | `... --trust-spec`                |
| :----------------------- | :------------------------------------------- | :--------------------------- | :------------------------------------------- | :--------------------------- | :-------------------------------- |
| What is compiled         | One package, from its public API             | The same                     | One program, from its entry                  | The same                     | Same as the base command          |
| What the solver is asked | `spec` clauses with no cached/recorded proof | Every clause and cast        | `spec` clauses with no cached/recorded proof | Every clause the program has | Nothing (prints unproved `spec`s) |
| Fails when               | A `spec` clause is not proved                | Also when a clause is broken | A `spec` clause is not proved                | Also when a clause is broken | Type or flow-rule errors only     |

- **`--verify=strict` (SPARK Silver)** tightens `--verify` into a
  zero-runtime-error gate: verification fails if any unmarked
  `requires` call, explicit `as` cast, or trap in the package remains
  unproved, without changing language semantics for casual consumers.
- **`--verify --replay`** ignores shipped dependency proof records and
  re-runs the solver on them to confirm.
- **`--trust-spec`** skips the solver on uncached
  `spec` clauses during rapid local iteration and prints the skipped
  obligations.
- `zena check --verify <paths>` verifies every function of the named
  libraries, reached or not; with no paths it verifies the package
  from its public API ([A verified package](#a-verified-package)) and
  writes the package's proof record.

Both forms exist. A function with no body in a compile of libraries is
reported as not verified: a mixin's method, an interface's constructor,
a generic method, and a generic that lowering could not make a body of
at stand-in type arguments (library-proofs.md, "Roots", "Stand-in type
arguments"). The form with no paths proves a package as it is compiled
on its own, reading each recorded open operation as a client's class
could make it. Where lowering still decides something from the
compile's own classes outside a recorded operation, that is not yet a
proof for every program that uses the package (library-proofs.md,
"Open operations").

### Failures in a private function

A failure inside a private function is a fault only when a call leads
to it. This section says which functions are private, how the
verifier looks for such a call, and what it reports. It is built:
`Boundary` (`packages/verifier/src/boundary.zena`) says which
functions are private, and `Verifier.#settlePrivate`
(`packages/verifier/src/verify.zena`) looks at their calls.

`zena check --verify` verifies each function by itself, for every argument
that the function's `requires` clauses allow. That is right for a
function that any code can call. For a helper that only the code
being verified calls, verifying it by itself finds failures for
arguments that no call may ever pass:

```zena
final class Rewriter {
  #terms: Terms;

  new(this.#terms);

  #zero(width: i32): Term {
    return this.#terms.bitVectorConstant(0, width);
  }

  #clear(a: Term): Term {
    return this.#zero(this.#terms.width(a));
  }
}
```

In this example `bitVectorConstant` takes its width as an `i32` and
has `requires (width >= 1 && width <= 64)`. Verified by itself, `#zero` breaks that clause when `width` is 0,
whatever `this.#terms` holds. Without the rule of this section,
`zena check --verify` reports the call inside `#zero` as a fault. But `#zero`
is called only inside `Rewriter`, and the one call there passes
`this.#terms.width(a)`. Nothing shows that this value is ever 0. To
get rid of the report, the author would have to give `#zero` the same
`requires` that `bitVectorConstant` has. No caller needs to be told
that: no other code can call `#zero`.

**The edge.** The code that `zena check --verify` verifies has an edge, a
list of libraries. A library is one source file.

- For `zena check --verify` run in a package, the edge is the package's
  public libraries: the ones that the `exports` of its manifest
  names.
- For `zena check --verify <paths>`, the edge is the named files.

Code outside can call a top-level function by name only when a
library at the edge exports it. A library exports a function that it
declares with `export`, and one that it re-exports from another
library. The rule below is the same for a package and for named
files. Only the list of libraries at the edge differs.

**Which functions are private.** A function is _private_ when it is
one of these two kinds:

- a top-level function that no library at the edge exports. In a
  package this takes in a function that an internal library exports
  for the package's other libraries;
- a method, getter or setter whose name starts with `#`.

Every call of a private function is written in the code being
verified, so the verifier can find them all. Four kinds of function
are of one of those two kinds and are still not private:

- **A function that is used as a value.** A function that is passed
  as an argument, or kept in a variable, can be called by any code
  that gets hold of the value.
- **A function that the initializer of a module variable or of a
  static field mentions.** The initializers run in the program's
  start code. The verifier is not handed the start code, so it cannot
  look at a call written there.
- **A function with a call that the verifier cannot ask about**,
  such as a call in a clause of a method without a body.
- **A constructor**, also a named one whose name starts with `#`
  (`new #fromBytes(...)`). The compiler lowers a constructor to
  several functions, and the constructor of a subclass calls them
  too. The rule does not follow those calls. Whether it should is an
  [open question](#open-questions).

A method without `#` is not private either, also when no library at
the edge exports its class. Code outside can hold an object of the
class through an interface, a superclass or a type that the compiler
infers, and can call the method on the object without naming the
class. This is an [open question](#open-questions) too.

**The rule.** Take a failure inside a private function that would be
a fault in a function that is not private
([Obligations](#obligations)), of an unmarked or `debug` clause. It
is a fault only when the verifier finds a call that _leads to_ the
failure: the failure is certain in the function that has the call
too, once the verifier reads the body of the private function at the
call. The steps below say how the verifier looks, and how far. The
clause can be the private function's own `ensures`, or the `requires`
of a function that it calls, as in `#zero`.

**How the verifier decides.** In these steps a failure is _certain
in a function_ when the function has arguments with which every run
that gets to the clause's check fails it. What a field holds and
what a call returns are values that the verifier does not know, and
the failure has to be the same for every value of them
([Obligations](#obligations)). A function with no parameters has one
set of arguments, the empty one.

1. The verifier verifies the private function by itself, as it does
   every function. The next steps are only for a clause whose failure
   is certain in the private function, as the failure in `#zero` is
   for `width` 0. For every other clause nothing changes.
2. The verifier takes each call of the private function in turn. It
   translates the function that has the call once more, this time
   with the private function's body read at that call
   ([Reading a callee's body](#reading-a-callees-body)). The check
   inside the private function is then one of the calling function's
   own checks, and the verifier finds out whether its failure is
   certain in the calling function. Only that one check is looked
   at: the calling function's own clauses are not reported again.
   A call at which the solver reaches its limit is not shown to lead
   to the failure.
   - In `#clear` the argument is `this.#terms.width(a)`, and the
     verifier does not know its value. The check fails for some
     values of it and holds for others. So the failure is not certain
     in `#clear`, and this call leads to no fault.
   - Suppose `Rewriter` also had a method `reset(): Term` that returns
     `this.#zero(0)`. The check fails in every run of `reset` that
     gets to it, so the failure is certain in `reset`. `reset` is not
     private, so the failure is a fault.
   - Suppose `Rewriter` had a method `sized(width: i32): Term` that
     returns `this.#zero(width)`. The failure is certain in `sized`,
     for `width` 0. `sized` is not private, and any code may call
     `sized(0)`, so the failure is a fault. With
     `requires (width >= 1 && width <= 64)` on `sized`, 0 is no
     argument that `sized` allows, and the fault is gone.
3. Where the failure is certain in a calling function that is private
   too, the verifier does step 2 for the calls of that function, with
   both bodies read. `reset` and `sized` are one call up from
   `#zero`. A function that calls a private function which calls
   `#zero` is two calls up. The verifier stops there, because two
   bodies inside one another is as deep as it reads. If the failure
   is certain in a function two calls up and that function is private
   as well, the failure is a fault, and the report says where the
   verifier stopped. A `requires` on one of the private functions on
   the way then says what the calls have to pass, and the verifier
   asks about that clause at each call.

A private function that nothing calls therefore has no fault of this
kind.

**Where the failure stays a fault.** In two cases the verifier cannot
ask whether a call leads to the failure. The failure is then a fault,
as in a function that is not private, and a `requires` on the private
function is how to say what its calls pass.

- The body of the private function may not be read at a call
  ([Reading a callee's body](#reading-a-callees-body)), as for an
  `async` function.
- The clause is the invariant of a loop in the private function. A
  body that is read at a call has no question for an invariant.

**What the verifier misses.** In these cases a call leads to a
failure, and `zena check --verify` still reports no fault:

- The call is written in a function that has no body in the compile,
  such as a generic method ([`zena check --verify`](#zena-check---verify)). The
  verifier does not see that call.
- The call is written in a test of the package. A test can import an
  internal library and call what the library exports. `zena check --verify`
  does not verify tests.

A program that runs the clause still stops at its check.

**What the report says.** A fault is reported at the check inside the
private function. The report names the call that leads to the
failure and the function the call is written in:

```
src/rewriter.zena:7:12: Rewriter.#zero: the call of 'Terms.bitVectorConstant': 'requires (width >= 1 && width <= 64)' is not proved. The call at src/rewriter.zena:15:17, in 'Rewriter.reset', always leads to the failure.
```

Where the failure needs an argument of the calling function, the
report gives one. This is the report for `sized`:

```
... is not proved. The call at src/rewriter.zena:19:17, in 'Rewriter.sized', leads to the failure when 'Rewriter.sized' is called with width = 0.
```

For a fault at the limit of step 3, the report adds a sentence:
`'Rewriter.#inner' is private too, and the verifier does not look at
the calls of it.`

When the verifier finds no call that leads to the failure, the
failure is no fault. `--verbose` prints the failure with the
arguments of the private function that break the clause, and the
reason:

```
src/rewriter.zena:7:12: Rewriter.#zero: the call of 'Terms.bitVectorConstant': 'requires (width >= 1 && width <= 64)' is not proved. It fails for width = 0. No call of 'Rewriter.#zero' is shown to lead to that.
```

**What does not change.**

- **No proof changes.** A program checks its unmarked clauses when it
  runs, and nothing rests on a `debug` clause that is not proved. The
  rule decides only which failures `zena check --verify` calls faults.
- **A function that is not private** is verified for every argument:
  a function that a library at the edge exports, a method without
  `#`, a constructor, and a function used as a value. The verifier
  cannot see every call of it. A `requires` on such a function is how
  its callers learn what they have to pass.
- **A private function with a `requires`** is treated as any
  function with one. At each call of the function, the verifier asks
  whether the call meets the clause.
- **A `spec` clause inside a private function** still has to be
  proved in the function by itself. Proving it at each call instead
  is an [open question](#open-questions).

**What it costs.** Nothing for a private function with no failure
that is certain in it. For one that has such a failure, the calling
function is translated once more for each call. `packages/smt` and
`packages/verifier` have five private functions with such a failure.
Each of them used to have a `requires` that repeated its callee's.
Without those clauses `zena check --verify` reports no fault in either
package, and takes as long as it did with them: 4.3 seconds for
`packages/smt` and 46 for `packages/verifier`.

**Alternatives.**

- **Require the `requires`.** This is what the verifier did before
  the rule. Each of those five functions had a `requires` that
  repeated its callee's.
- **Never report a failure inside a private function.** Then the
  call `this.#zero(0)` in `reset` is reported nowhere. Verified by
  itself, `reset` has no check that fails: `#zero` has no `requires`
  for the verifier to ask about at the call.
- **No fault for a failure that is still certain in a private
  function two calls up.** A call further up that leads to the
  failure would then be reported nowhere. The cost of the fault is
  one `requires`, in code where a value is passed down through three
  private functions, one calling the next.
- **Call a function private only when its own library does not
  export it.** The edge would then be each file. A package's internal
  libraries export functions for each other, and each of those would
  need the `requires`. The verifier knows which libraries are at the
  edge either way.
- **Have a tool write the `requires`.**
  [Clauses written by a tool](#clauses-written-by-a-tool) is for a
  package's public API, where another package needs the clause. On a
  private function the clause would be read by no one.

### Cost, the cache and parallel proofs

Most conditions cost little. The first verifier proves or breaks
nearly every clause of its test files in milliseconds, and the whole
command takes a fifth of a second on one of them, the compile
included. The cost is in the rare condition the solver cannot settle,
which runs to the limit. The limit counts the solver's conflicts, not
time, so a build gives the same answer on a slow machine as on a fast
one.

**The local cache and published proof records.** On one machine, a
proof is kept in the compile cache under a key made from what it
depends on: the function's open ZIR, the clauses and write bounds of
what it calls, the compiler's version and the limit. An edit to one
function proves that function again, and its callers only when its
clauses or what it writes changed. A condition that was not proved is
kept too, with its report, so a second build does not run the solver
to its limit again. Published proof records shipped with a package
instead key verdicts on **source and semantic hashes**, storing the
compiler version and solver limit as metadata so compiler upgrades do
not invalidate dependency proof records
([library-proofs.md](./library-proofs.md#published-proof-records)).

**Parallel proofs.** The questions about one function do not depend on
those about another, and each is a formula that stands by itself. The
compile translates every body to formulas, which is cheap, and hands
the formulas to worker copies of the command, as `zena test` runs test
files. How formulas travel to a worker is not designed.

A new version of the compiler can change the solver's search, and a
condition that was proved within the limit may then exhaust it. The
program is still correct, and the build fails until the author adds an
assertion or the limit is raised. Proofs that sit near the limit are
the ones at risk, and `zena check --verify` reports how much of the budget
each proof used.

### Two kinds of condition

A condition is ordinary Zena: an expression that reads the program's
state with the program's own arithmetic, and that could be run. That
is the common kind, and the built-in solver proves it. Because it can
run, it can be tested before anyone tries to prove it, and a wrong
specification is as common as wrong code.

Later a condition may also use things that exist only for proofs:
unbounded `forall` and `exists`, mathematical integers, sets and
sequences as values. Such a condition cannot be run, and the built-in
solver, which reasons about machine integers bit by bit, cannot prove
it either. Frama-C draws the same line between its logic and the
subset of it that can be run. Where the line falls in Zena's syntax is
not designed ([Proof-only code](#proof-only-code)).

For that second kind, and for any obligation the solver gives up on,
the plan is to hand the obligation to a proof assistant instead of
building a second, stronger solver. Each question is a formula with a
meaning of its own, so it can be written out as a theorem for Lean,
proved there by a person or an agent, and accepted by a build as a
checked result under the same cache key. SPARK does this with Coq. A
proof checked by a small kernel also stays proved, where a solver's
search can time out after an unrelated change.

**A cross-check.** Running a proved condition and seeing it hold is a
test of the verifier. `zena test` can have a mode that runs the
`spec` conditions that can be run. What a `spec` condition means
does not depend on that mode.

The checker also has the evaluator of pure-functions.md, which needs
no lowering: a `spec` condition it finds true is proved, one it
finds false is an error in every build, and the rest go to the solver.

Until builds verify, a `spec` condition affects nothing the compiler
generates, as today. See [Implementation steps](#implementation-steps).

## A verified package

With a library compile, `zena check --verify` can say something about a
package that holds in every program that uses it, and a registry can
show it. This section says what that statement is. None of it is
built.

A package is _verified_ when `zena check --verify`, run in it, finds no fault:

- every `spec` clause of the functions its public API reaches is
  proved;
- no clause of those functions, of any kind, is shown to fail. An
  unmarked or `debug` clause inside a private function is shown to
  fail only when the verifier finds a call of the function that
  leads to the failure
  ([Failures in a private function](#failures-in-a-private-function)).

It is not a claim that every clause is proved. A clause the program
checks may be left unproved, and the program then checks it.

The statement holds for:

- **every class and interface argument** of the package's generic
  functions and classes, and the primitive and structural type
  arguments the package's own code uses ([Generic code](#generic-code));
- **every subclass a client writes** of a class the package lets it
  extend, since the proofs read such a class only through open
  operations. One kind of subclass is excepted: one that overrides a
  field with a `mutating` getter
  ([What a call may write](#what-a-call-may-write)).

It is relative to:

- **the compiler's version**, since a new one can change the solver's
  search ([Builds](#builds)) and the lowering;
- **the target**, since a virtual library is a different file on each;
- **the exact versions of the package's dependencies**, since a proof
  can rest on what a dependency's function is inferred to write, which
  comes from its body ([Open questions](#open-questions)).

It does not say:

- **that a client calls the package correctly.** A `spec requires`
  of a public function is each caller's to prove, in the caller's own
  build;
- **anything about a generic at a type argument the package never
  uses** when that argument is a primitive or structural type. A
  client that makes such an instantiation proves it in its own build;
- **that a function returns.** The verifier does not prove that a
  function ends, or that it cannot trap or throw
  ([Exceptions and traps](#exceptions-and-traps));
- **anything about the host.** A function the host provides is known
  by its declaration, and the statement supposes the host keeps to it.

How a registry records the statement, and whether it runs the command
or accepts the publisher's word, are for
[package-manager.md](./package-manager.md).

## Facts across a package boundary

The verifier knows some things that no clause states. This document
calls them _derived facts_. There are two kinds:

- **From a class's constructors.** Suppose the only constructor of
  `Table` is `new(rows: i32) requires (rows >= 0) : rows = rows`. Every
  `Table` was made by that constructor, so the verifier knows
  `table.rows >= 0` in any function that is handed a `Table`
  ([class-invariants.md](./class-invariants.md), "Facts from
  constructors").
- **From how one function is written, about one call of it.**
  `function double(n: i32): i32 { return n + n; }` has no `ensures`.
  A verifier that reads the function's body knows that `double(3)` is
  6 ([Reading a callee's body](#reading-a-callees-body)). A constructor
  is a function too, and its result is the new object. After
  `new Counter(3)`, a verifier that reads the constructor
  `new(count: i32) : count = count` knows that this object's `count`
  is 3. That is built.

Nothing in the source says that other code depends on these. `Table`'s
`requires` is written as a condition on the constructor's argument,
and nothing says that a function elsewhere uses it as a fact about the
field `rows` of every `Table`. Nothing marks `n + n` as something a
caller depends on. So the author of `Table` or of `double` can edit
either one without knowing that a proof somewhere will break.

This section says where the verifier may use a derived fact. It has
three parts:

- [The rule](#the-rule): the verifier uses a derived fact only inside
  the package being verified. This is decided. The verifier follows it
  for `table.rows >= 0` and for the `count` of `new Counter(3)`. The
  end of that section lists two derived facts that the verifier still
  uses from another package.
- [Clauses written by a tool](#clauses-written-by-a-tool): a command
  writes a package's derived facts into its source as clauses, so that
  other packages can use them. This is decided, and the command does
  not exist yet.
- [Clauses for a dependency](#clauses-for-a-dependency): a package
  states clauses for a package it depends on. This is a proposal, and
  nothing of it exists yet.

`zena check --verify` is run on one package, and the files it verifies are
that package's files. So in the verifier's code "a class of another
package" is a class whose file is not one of the files being verified.

### The rule

In the package being verified, the verifier uses every derived fact.
If an edit to the package removes a fact that a proof needed, the
proof that breaks is in the same package, and `zena check --verify` reports
it to the person who made the edit.

Of a class or a function of another package, the verifier uses only
its contract. A function's contract is the types of its parameters
and its result, its `requires` and `ensures` clauses, and whether it
is declared `readonly`. A class's contract is the contracts of its
members and its invariants. A clause may read private members, and
the verifier reads it as written.
So `ensures (result == this.#cells.length)` on a public method,
beside an invariant over `#cells`, tells another package what the
method returns in terms of the invariant's other fields.

The author of a package can then read, in its source, everything a
proof in another package may depend on. A release that changes no
contract breaks no proof in another package, apart from the two cases
at the end of this section. Swift draws this line for a library
that has to stay compatible with programs built against an older
version of it: another module uses a function's body only when the
function is marked `@inlinable`
([Library Evolution in Swift](https://swift.org/blog/library-evolution/)).

**A constructor's contract is its parameters and its clauses**, like
any function's. These three constructors take the same parameter and
store it in the same field:

```zena
new(this.count);
new(count: i32) : count = count;
new(count: i32) {
  this.count = count;
}
```

All three have the same contract: one `i32` parameter named `count`,
and no clause. Nothing in that contract says what the field `count`
holds after the call. So a new release of the package may switch from
one of the three to another, or to a constructor that stores
`count + 1`, and its contract has not changed.

A constructor with a body can differ from the other two forms in one
way that code outside could observe: the body could pass `this` to
other code before it assigns the field. The third constructor above
does not do that, so the three behave alike.

"The constructor stores its parameter `count` in the field `count`" is
therefore a derived fact, like `double(3) == 6` above. The rule
applies to it:

- **A class of the package being verified.** After `new Counter(3)`
  the verifier knows that the object's `count` is 3, for each of the
  three constructors above. `new Counter(3)` runs `Counter`'s
  constructor and no other, so the verifier may read that
  constructor's body
  ([Reading a callee's body](#reading-a-callees-body)). It turns the
  whole constructor into formulas, as it does the function it is
  verifying, with 3 in place of the parameter `count`. It does that
  only for a clause that the constructor's own clauses do not prove.

- **A class of another package.** After `new Counter(3)` the verifier
  knows one thing without a clause: the object did not exist before
  the call, so it is a different object from every object that the
  function being verified already had a reference to. It knows what a
  field holds only if the constructor says so in an `ensures` clause,
  such as `ensures (this.count == count)`. The
  [tool below](#clauses-written-by-a-tool) would write that clause for
  a public class. That part of the tool is a proposal.

In two places the verifier still uses a derived fact of another
package:

- **What a call may write.** The verifier works out which fields a
  function may assign from the function's body, in whichever package
  the function is ([What a call may write](#what-a-call-may-write)).
  Nearly every proof needs this, and a function that assigns a field
  has no clause yet in which to say which fields it assigns.
- **The array that `new FixedArray<T>(n, v)` makes.** `FixedArray` is
  in the standard library, which is another package for every program.
  The verifier still knows that the array's length is `n` and that
  every element is `v`, by looking at how `FixedArray`'s constructor
  is written. No `ensures` clause can say "every element is `v`" yet
  ([#1607](https://github.com/elematic/zena/issues/1607)).

Apart from `FixedArray`'s constructor, the verifier treats the
standard library as it treats any other package.

### Clauses written by a tool

A command writes a package's derived facts into its source as clauses,
for the classes and functions of its public API. The name is not
decided. `zena check --verify --declare` is used here.

- **For a class**, an invariant for what its constructors say. A fact
  from a constructor is about the constructor's arguments. Where a
  field holds an argument as it is, the field stands for the argument:

  ```zena
  spec invariant (
    0 <= this.rows && this.rows < 1000 && 0 <= this.columns && this.columns < 1000
  );
  spec invariant (this.#cells.length == this.rows * this.columns);
  ```

  A fact about an argument that no field holds cannot be written and
  is left out. With several constructors the tool writes what all of
  them say.

- **For a constructor**, an `ensures` for each field the constructor
  stores a parameter in: `spec ensures (this.count == count)`.
  Inside the package the verifier knows this from how the constructor
  is written. A caller in another package knows it only from the
  clause ([the rule](#the-rule)). This bullet is a proposal. The
  other two are decided.

- **For a function whose body the verifier reads**, an `ensures` that
  states the body: `spec ensures (result == this.#cells.length)`.

The clauses are `spec`. The verifier proved each before writing it,
so none needs a check when the program runs, and an edit that breaks
one is an error at the clause. The author has to remove the clause to
make the edit, which is the point of writing it down.

The command changes source files, and the author reviews the change
like any other. It writes a clause only where the language allows one.
An invariant cannot read a public field of a class that can be
extended (class-invariants.md, "Fields a subclass can replace"), and
the command says so in place of writing it.

Two tools did this before. The static checker of .NET Code Contracts
turns the postconditions it infers into a short, readable form to show
the programmer
([Logozzo, 2013](https://www.microsoft.com/en-us/research/publication/technology-for-inferring-contracts-from-code/)).
Houdini was built to write the annotations it finds into the source
([Flanagan and Leino, 2001](https://link.springer.com/doi/10.1007/3-540-45251-6_29)).

An alternative keeps the source free of clauses: the command writes a
package's derived facts into a file beside the manifest and fails when
the file is out of date, so that a changed fact shows up in review as
a change to that file. It was not chosen. A clause in the source is
where a reader of the class looks, and `zenadoc` can print it.

### Clauses for a dependency

A package `app` depends on a package `grid`, and a `spec` clause in
`app` needs a fact that `grid` does not declare. By the rule the
clause is not proved. `zena check --verify` then does three things:

1. **It asks again with `grid`'s derived facts allowed.** If the
   clause is still not proved, the report is the one it would have
   been. If it is proved, the report says that the clause holds by
   what `grid`'s code says, and names the functions and classes of
   `grid` that the proof read.
2. **It works out the clauses** that `zena check --verify --declare` would
   write for those functions and classes, were it run in `grid`.
3. **It offers the developer two things to do with them**, which are
   not exclusive.

**Keep them in `app`.** The command writes the clauses to a file in
`app`, each with the declaration of `grid` it belongs to, and with
`grid`'s version and content hash from `zena-lock.json`:

```
clauses for grid 1.4.2 (bafy…)

  Grid:
    spec invariant (this.#cells.length == this.rows * this.columns);
  Grid.size:
    spec ensures (result == this.#cells.length);
```

The file's format is not designed. A clause in it is read in the
scope of the declaration it names, as if it were written there, so it
can name `grid`'s private members.

On every run `zena check --verify` treats each clause in the file as a
`spec` clause of `grid`'s declaration: it proves the clause against
`grid`'s code, and then uses it in `app`'s proofs. Nothing is taken on
trust. `grid` is compiled from source into `app`'s program at the
version the lockfile pins, so the code the clause was proved against
is the code that runs. The proof is redone when the lockfile's entry
for `grid` changes. If it then fails, the report is at the file: the
clause no longer holds of `grid` 1.5.0.

The file applies to `app`'s verification only. A package that depends
on `app` and on `grid` gets nothing from it.

**Propose them to `grid`.** The command prints the same clauses as a
change to `grid`'s source, with a sentence on what needed them, for
its author to send as an issue or a pull request to the address
`grid`'s manifest gives. Sending it is the developer's act. Once a
release of `grid` declares a clause, `zena check --verify` reports the copy in
`app`'s file as no longer needed.

A developer can also write a clause into the file by hand. It is
proved against `grid`'s code like the others.

What this changes in [A verified package](#a-verified-package): a
package's proofs depend on the exact version of a dependency only for
the clauses in this file and for inferred write bounds. Every other
proof holds for any version with the same declarations.

Other tools:

- Prusti, a verifier for Rust, has `#[extern_spec]` for giving a
  specification to a function of another crate. Prusti does not check
  it against the function
  ([Prusti user guide](https://viperproject.github.io/prusti-dev/user-guide/verify/trusted.html)).
  A clause in `app`'s file is proved.
- `patch-package` keeps a patch to an npm dependency in the project
  that needs it, and has an option that opens a draft issue at the
  dependency's repository from the patch
  ([patch-package](https://github.com/ds300/patch-package)).

Not decided:

- whether step 1 runs whenever a `spec` clause fails, or only when
  asked for, since it reads more of the dependency;
- the file's name, place and format;
- what the command does for a clause that is unmarked: such a clause
  is no fault when it is not proved, so the developer may never see
  that a dependency's code would prove it.

## Reports

A report names the condition, the values that break it, and the path
that leads there. When the counterexample depends on something the
verifier forgot or never knew, the report says what:

```
counter.zena:14:3: 'spec ensures (this.count > old(this.count))' is not proved.
  It fails for this.count = 5 after line 16.
  Nothing is known about 'this.count' after the call of
  'this.listener.changed' on line 16: the call dispatches, and 'changed'
  is not declared pure.
  Path: line 15, line 16, return on line 17.
```

A build and `zena check --verify` print the same reports. With `--json` they
print the same facts as data: the clause, the function, each value,
each step of the path, and each forgotten fact with the call that
caused it. A person or an agent adding an assertion or a lemma works
from that output, one failed obligation at a time.

## What is trusted

A proof is as good as the things it rests on without checking. Once a
build relies on proofs, an error in one of these produces wrong code:

- the lowering to ZIR;
- for a proof made in a library compile: the rule for which classes
  and members are open, the meaning given to each open operation, and
  that a stand-in type argument lowers as any type of its kind does
  (library-proofs.md, "Soundness");
- everything the compiler does after lowering;
- the translation of ZIR to formulas;
- interval analysis, whose ranges are not checked by anything else;
- the solver's rewriter and bit-blaster
  ([Checked answers](#checked-answers) covers the rest of it);
- write-bound analysis (`OpenWriteBounds`), which runs on Open ZIR to
  determine which fields, arrays, and module variables a call may write;
- the trusted bucket-coupling clauses on `HashMap.#findEntry` and
  `HashMap.#unlinkEntry` (`isTrustedSpec` in `packages/verifier/src/verify.zena`),
  which relate the `#buckets` linked-list chain to `HashMap`'s `entries`
  model field while linked-list reachability and hash congruence remain
  unproved. All public `Map`, `HashMap`, `Set`, and `HashSet` contracts are
  proved against this boundary;
- that no array has 2^31 elements or more. An array's length is an
  `i32` to a program, and the verifier takes it for one that is not
  negative. WebAssembly allows a longer array, and no runtime Zena runs
  on makes one: an `i8` array of that length is two gigabytes;
- that a float operation gives the same bits each time it is given
  the same bits. WebAssembly lets the bits of a NaN that an operation
  makes differ from one execution to the next, and a function can
  return those bits as an integer. The verifier takes two calls of
  such a function to return the same integer
  ([The same call gives the same result](#the-same-call-gives-the-same-result)).

The damage a wrong proof can do is bounded by WebAssembly's own type
checks. Narrowing a reference still compiles to a cast or a null check
that the engine validates, so a wrong proof about a reference traps. A
wrong proof about a number gives a value a refinement type it does not
satisfy.

Four things test all this. The compiler's own builds lower each
function with its operations open, resolve them, and compare the
result with the ordinary lowering (library-proofs.md, "Open
operations"). The verifier's tests check that a clause proved in a
library compile is not shown to fail in a program's own compile. The
solver's test suite compares its answers with Z3's. Running executable
`spec` conditions in `zena test` so a wrong proof fails a test is planned
([Two kinds of condition](#two-kinds-of-condition)).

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
verifier needs no rule the language does not have.

The fast procedures for integer constraints, Simplex and difference
logic, work on mathematical integers, and would be unsound for
integers that wrap unless that obligation came with them. A later
version could use them for a function in which interval analysis has
shown that nothing wraps.

### Proofs as terms

Lean, Agda and Idris make a proof a value of a type. The type checker
decides whether two types are the same by evaluating both to a normal
form, and everything beyond that is a proof the author writes, by hand
or with tactics. That reaches properties no solver proves alone. It
finds no proof itself and gives no counterexample, and it asks for a
pure, total core language and for types that depend on values. Zena is
imperative, with a mutable heap and integers that wrap, and the
conditions its contracts state are mostly bounds, ranges and relations
between fields, which a solver decides with nothing written.

Two parts of that approach are in this design: the evaluator proves a
closed condition by running it, and a lemma that calls itself is an
inductive proof written by the author.

### Equality saturation

An e-graph holds many equal forms of an expression at once, and
rewriting it until nothing changes proves two expressions equal when
they end in the same class. It suits an optimizer, and its core,
congruence closure, is in the solver ([Parts](#parts)). As a prover it
shows equalities only: it does not split on cases, decide an
inequality or produce a counterexample.

### An external verifier

The compiler could translate Zena to Dafny, Boogie or Why3 and use
their verifiers. That replaces the translation to formulas with a
translation to another language, which has the problem of
[One lowering](#one-lowering) again, and adds a toolchain. Their
integers are mathematical by default.

### An external solver

Z3 over a pipe, speaking SMT-LIB, needs no solver to be written, and
Z3 proves more than a small solver will. A build that has to verify
cannot depend on it: the solver would have to be installed with the
toolchain, a browser cannot spawn it, and its answers change between
versions. It stays as the oracle the built-in solver is tested
against, and as the second opinion of `zena check --verify --solver z3`.

### A solver compiled to WebAssembly

Z3 and cvc5 have official WebAssembly builds. Both are made with
Emscripten and expect its JavaScript runtime, and Z3's needs threads.
Neither documents a standalone build that a WebAssembly host other
than a browser could load, and Bitwuzla documents no WebAssembly build
at all. Such a build would be tens of megabytes beside the compiler,
loaded separately so that a solver that exhausts memory can be
dropped.

### No verification in builds

`zena check --verify` could be the only place proofs happen, with builds
leaving `spec` conditions alone. Then nothing the compiler generates
could depend on one: no narrowing from a `spec requires`, and no
cast without its check. A `spec` condition would be a claim that
some other command may or may not have checked.

### An override with clauses of its own

A verifier can let an override state its own `requires` and `ensures`,
and prove two implications for it: the inherited `requires` implies
the override's, and the override's `ensures` implies the inherited
one. Dafny checks a method against the trait method it implements this
way. That lets an override accept more than the method it overrides.

Here an override takes on the inherited clauses, may add `ensures`,
and may not add `requires` ([Overrides](#overrides)). The two
implications then hold by how the clauses are put together, and there
is nothing to prove beyond the override's body. What is lost is an
override that accepts more, which a caller holding the base type could
not use anyway.

### Ghost fields and mathematical collections

Dafny specifies a growable array by a field that exists only for
proofs, a mathematical sequence of its elements, and writes every
clause of `push` and `get` about that sequence. The clauses are short,
and the proof that the buffer and the sequence agree stays inside the
class.

Two parts of that come apart. A field or a value that exists only for
proofs is within this design: a `spec` condition is never run, so
nothing in one has to be something a program can compute
([Proof-only code](#proof-only-code)). What is not taken is how Dafny
proves conditions about such values: sequences, sets and unbounded
integers as theories of the solver, with quantifiers instantiated by
matching patterns, which is what makes a proof fail after an unrelated
edit ([Quantifiers](#quantifiers)).
[Two kinds of condition](#two-kinds-of-condition) sends an obligation
that needs those to a proof assistant.

A collection's clauses cannot be of that second kind, because every
caller of `push` has an obligation that reads them. They have to be
written in what the built-in solver decides. See "What a collection's
clauses can say" under [Open questions](#open-questions).

### A heap split by ownership

Verifiers for Rust, such as Creusot, get most of their framing from
the type system: a mutable borrow is the only way to reach what it
borrows, so a write through it changes nothing else, and no map of the
heap is needed.

Zena's ownership does not replace the maps, since most objects are not
owned. It can add facts about the ones that are, and the plan is to
take those facts once fields and calls are done
([Open questions](#open-questions), "What an `Own` says"). The limits
are two. A `Borrow<R>` is not exclusive: two borrows of one resource
can be live at once, which is what ownership.md means by "Zena has no
exclusivity". And an `Own<R>` is the only reference to its object only
while the object has never been disowned: `adopt` gives an `Own` back
and leaves every `Unmanaged<R>` copy where it was.

### Callee bodies

[Reading a callee's body](#reading-a-callees-body) reads a body only
for a clause that the callees' clauses do not prove. Three other
rules were considered:

- **Never read a callee's body.** A caller's proof then depends on
  clauses alone, and an edit to a function's body can break only that
  function's own proofs. The cost is an `ensures` on every function
  whose callers need its result, also where the clause repeats the
  body, as on `double` or on a getter that returns a field.
- **Read every body that may be read, in every question.** Each
  question is then larger whether or not its proof needs the bodies,
  and no proof says which bodies it needs. The reasons are under "Why
  the verifier does not read every body in the first question" in
  that section.
- **Read a body only when the function has no clause**, as SPARK
  does. A function's author could then hide its body by writing a
  clause. But adding an `ensures` to a function would take away what
  its callers knew from its body, and could break their proofs.

## Open questions

- **Proofs that depend on a dependency's bodies.** A write bound that
  is inferred reads the callee's body, so a release of a dependency
  that changes no declaration can still break a proof, and a verified
  package is verified for exact versions of its dependencies
  ([A verified package](#a-verified-package)). That is accepted for now.
  Relying across a package boundary only on what
  is declared would make the statement hold for any version with the
  same declarations. pure-functions.md ("Open questions") has the two
  ways to get there.
- **Clauses of a declaration without a body.** A call that is left
  open is known by the clauses of the declaration it names, and an
  interface method, an abstract method and a host function could have
  none until the checker had the rule for overrides
  ([Overrides](#overrides)). It has it now (contracts.md, "Methods
  without a body"), the model says which clauses a method takes on,
  and lowering checks them in each override's body with its own,
  recorded in `OpenSources.clauses`. Lowering hands over such a
  declaration's clauses as a clause-only Open ZIR body
  (`OpenFunctionKind.ClauseOnly`; library-proofs.md, "Clauses without a
  body") — covering interface methods (including generic interfaces and
  generic methods), abstract methods (including those inheriting clauses
  from an implemented interface), and `declare` methods with `spec`
  clauses — and the verifier reads it at calls through an interface, at
  calls of an abstract or `declare` method, and at calls of a method
  that a subclass overrides in a program or in a library.
- **Functions with a `spec requires` as values.** The obligation is
  at each call, and a call through a function value does not know what
  it calls. Either such a function cannot be used as a value, or
  function types carry clauses.
- **`static type`.** refinement-types.md lets a refinement be marked
  `static`, which restricts its predicate to what the prover
  understands, so that a `spec` clause can mention the type. With
  this design any pure predicate is unfolded, and one the solver cannot
  decide leaves its cast checked at run time. The marker may no longer
  be needed.
- **Tuning the SAT solver.** It keeps MiniSat's policies for restarts
  and for deleting learned clauses, and has no preprocessing. The
  instances to tune for are the verifier's own queries, which do not
  exist until the bit-blaster does.
- **Finer write bounds.** A dispatched call that is not read-only
  forgets everything. A method that writes only its receiver's fields
  is the common case, and a declared bound for it (a list of what the
  method modifies, say) would keep most facts.
- **Reading a callee's body.** Three things in
  [Reading a callee's body](#reading-a-callees-body) wait for
  measurements on more packages than the two measured there:
  - **The number of levels.** Two is the first guess. `make(3)` in
    that section needs two. It would need three if `Counter` had a
    superclass whose constructor stored `count`. In the two packages
    measured, the third questions prove four clauses, and take between
    60% and 90% as long as the second questions.
  - **Whether an unmarked clause gets the further questions.** An
    unmarked clause that is not proved is no fault, because the
    program checks it when it runs, and a package has many of them.
    Asking again about each may cost more than it gives. The
    alternative is to ask again only about a clause that is a fault
    when it is not proved, such as a `spec` one. What is built asks
    again about a clause whatever its marker, so an unmarked clause
    that needs the `count` of `new Counter(3)` is proved. With the
    alternative it would not be.
  - **Generic functions.** A package verified by itself has one body
    for a generic function, with a stand-in for each type argument
    (library-proofs.md, "Stand-in type arguments"). Whether reading
    that body at a call needs a rule of its own is not checked.

  Two more are questions of design:
  - **A function of another package called in a clause.** Suppose a
    package has `function open(n: i32) spec requires (isPort(n))`,
    and `isPort` has no `ensures`. A caller in another package has to
    prove `isPort(n)`. By default `isPort`'s body is opaque across the
    package boundary; marking `isPort` with `@transparent` exposes its
    body to callers as its specification, while keeping non-`@transparent`
    callees opaque.
  - **Whether a function can be marked so that its body is never
    read**, as `opaque` does in Dafny. The verifier already reads a
    body only for a proof that needs it, and only inside the body's
    own package. So no use for the mark is known yet.

- **How loop facts are found.** This document planned
  [interval analysis](#interval-analysis) for a counter's bounds.
  What is built is
  [guesses that the solver has to prove](#loop-facts-the-verifier-finds).
  The two differ in three ways:
  - **Trust.** The verifier would believe a range from interval
    analysis without a proof. A bug in the analysis could then prove
    a false clause ([What is trusted](#what-is-trusted)). A wrong
    guess is dropped, so a bug in guessing only loses a proof.
  - **What a fact can say.** A range compares a value with constants.
    A guess can compare two values. `countTo` needs `i <= limit`, and
    a range cannot say `i <= limit`.
  - **Cost.** Interval analysis is one pass over a function, with no
    solver. Proving guesses takes solver time, so the verifier proves
    guesses only when a clause needs them.

  Interval analysis would still be the cheaper way to prove a clause
  that compares a value with a constant. The open choice: keep the
  guesses, replace the guesses with interval analysis, or have both.
  Three smaller things are open too:
  - **What to guess.** Today the verifier guesses bounds for
    counters. The next candidates are a bound by a getter's result,
    such as the length of a `GrowableArray`, a bound by another loop
    variable, and "these two counters are equal".
  - **Whether a report names the guesses a proof used.** Today a
    report does not. "What a proof used" below is the wider question.
  - **Whether a tool should write a proved guess into the source as
    an `invariant` clause.**
    [Clauses written by a tool](#clauses-written-by-a-tool) proposes
    such a tool for facts that another package relies on. No other
    package relies on a loop's guess. The only reason to write one
    into the source would be so that a reader of the function sees
    the bound.

- **What a proof used.** To prove a clause, the verifier supposes
  other things: the function's own `requires`, the `ensures` of each
  function the body calls, a loop's invariant, the clauses of the
  function that are already proved, and what a class's constructors
  give every object of the class. For a clause it proved,
  `zena check --verify --verbose` prints "is proved". It does not say which of
  those things the proof used.

  Take `Grid` in [class-invariants.md](./class-invariants.md),
  "Overview". Its method `size` returns `this.#cells.length` and has
  the clause `ensures (result == this.rows * this.columns)`. The
  proof of that clause uses one thing: `Grid`'s constructor makes
  `#cells` with `rows * columns` elements. The proposal is that the
  verifier gets a list for each proof: the things it supposed that
  the proof used. The lists would be good for three things:
  - **Before an edit, finding the proofs the edit can break.** Someone
    about to change how `Grid`'s constructor makes `#cells` looks for
    the proofs that used `Grid`'s constructor, and finds the proof of
    `size`'s clause. Today they learn of it after the edit, from a
    report at `size`, a method they did not edit. After the edit the
    list is no help: the clause is no longer proved, so it has no
    proof and no list. The list from the last run of the command that
    proved the clause would help, if the command kept the lists and
    the report of a clause that is no longer proved showed the one
    kept for it. The cache of proofs
    ([Cost, the cache and parallel proofs](#cost-the-cache-and-parallel-proofs))
    could keep the lists. The cache is designed and not built.
  - **Finding a `requires` that no proof uses.** Suppose a function
    has `requires (n > 0)`, and no proof of a clause in the function
    used it. Every caller still has to meet it. The author may have a
    reason for it that no clause states, or it may be left over from
    an earlier version of the body. A warning would ask the author to
    look.
  - **Finding a proof that shows nothing.** No argument meets both
    `requires (x > 0)` and `requires (x < 0)`. The verifier supposes
    both, and every `ensures` of that function is then proved, a
    false one too: a clause is proved when no values make it false,
    and here no values are left at all. The verifier could warn about
    a proof of this kind. How it would recognize one is below.

  **How the verifier would get the list.** The solver is the program
  that searches for values. For each clause, the verifier puts a
  question to it: a set of formulas, called the question's
  assumptions, and whether any values of the arguments and of the
  program's state make all of them true. When no values do, the
  solver also names some of the assumptions: a part of the set for
  which, taken without the rest, no values exist either
  (`SmtSolver.failedAssumptions`). The solver keeps track of this
  while it searches, so the names cost no second search. A proof's
  list would be the assumptions the solver named.

  Today a question has two kinds of assumption. The first is one
  formula for "some execution of the function reaches the clause with
  the clause's condition false". That formula describes every path
  through the body, and each thing the verifier supposes is written
  into it at its place on the path: the `requires` at the entry, a
  callee's `ensures` after the call, a loop's invariant at the loop,
  what a constructor gives at the read of a field. The clause is
  proved when no values make every assumption true. The second kind
  is for the function's other clauses that are marked `spec` or
  `debug` ([What each marker means](#what-each-marker-means)) and are
  already proved. Each has a boolean variable. The formula says "if
  the variable is true, then the clause holds", and the variable is
  an assumption, so it is true. So today the solver can name one of
  those clauses and nothing else that the verifier supposed:
  everything else is inside the one formula.

  To have a callee's `ensures` named, the verifier would treat it the
  same way: make a boolean variable for the `ensures`, write "if the
  variable is true, then the `ensures` holds" in the formula where
  the `ensures` was, and make the variable an assumption. The question
  asks what it asked before, and the solver can now name the variable.
  Each `requires` and each loop invariant would get a variable too.
  So would each class, for everything the verifier takes from that
  class's constructors.

  **The solver can name an assumption that the proof did not need.**
  It names what its search happened to pass through. An assumption it
  did not name was certainly not needed. An assumption it named may
  not have been needed either. So a person looking for the proofs
  that an edit can break is also shown some that it cannot break. And
  a `requires` that no proof needed gets no warning when the solver
  happened to name it. To learn whether a named assumption was needed,
  the verifier puts the question again with that assumption left out.
  That is one more search for each assumption named, and a search can
  cost as much as the first one did. So the verifier would keep the
  names as the solver gave them. Removing the ones not needed would be
  a separate step, done only when a person asks for it.

  **Recognizing a proof that shows nothing.** "The clause's condition
  is false" would be an assumption of its own, apart from "some
  execution reaches the clause". When the solver does not name it, no
  values make the other assumptions true, whatever the clause says.
  The proof then shows nothing about the clause. When the solver does
  name it, the proof may still be of that kind. The sure check is one
  more question: whether any values make the other assumptions true.

  Two kinds of function give such a proof. One has `requires` clauses
  that no arguments meet, as above. The other never gets to the
  clause: a function that always throws, for example, when it has an
  `ensures`. In both, no execution reaches the clause. The author of
  a function that always throws meant that. Whether a warning can
  leave such functions out is not worked out.

  Dafny, a language with a verifier, reports what each proof used,
  for every kind of thing a proof can use. It has a warning for a
  `requires` that no proof used, and one for a proof from things that
  contradict each other
  ([Proof dependencies](https://dafny.org/blog/2023/10/27/proof-dependencies/)).

  One alternative was turned down. It gave a variable only to each
  class, so the command's output named classes and nothing else. And
  in every run of the command it removed the classes a proof did not
  need, by putting the question about each proved clause again, once
  for each class the solver had named. A proof uses a constructor as
  it uses anything else the verifier supposes, so there is no reason
  to name constructors and nothing else. And every run of the command
  paid for the extra searches, whether or not anyone read the result.

  Not decided: whether to give each thing the verifier supposes a
  variable and collect the lists at all. If so, three more things are
  open: whether `--verbose` prints each proof's list, whether the
  verifier warns about a `requires` that no proof used and about a
  proof that shows nothing, and whether the command keeps the lists
  for the report of a clause that is no longer proved.

- **Quantifier syntax (built).** Quantifiers are expression forms:
  `forall (let x in domain) (body)` and `exists (let x in domain) (body)`
  over integer ranges, arrays, `ImmutableList`, `ImmutableMap`,
  `ImmutableSet`, and `spec`-only type domains.
- **Function values.** A call of one forgets everything and promises
  nothing. Clauses and purity on function types would fix both, and
  are a larger change to the type system (pure-functions.md, "Open
  questions").
- **Floats and strings.** Solvers have a theory of IEEE floats and one
  of strings. Both are large, and neither is planned for the built-in
  solver.
- **Absence of traps.** Proving that an index is in bounds, or a cast
  succeeds, would let the compiler remove those checks too. These
  would be obligations of their own kind, reported apart from the
  clauses an author wrote and asked for by a flag, since most code
  does not want a report for every index. An addition that wraps is
  not one of them: it is defined behavior
  ([Integers as mathematical integers](#integers-as-mathematical-integers)).
- **What a collection's clauses can say (built).** The standard library
  uses `spec` model fields (`contents`, `entries`, `elements`) backed by
  `ImmutableList`, `ImmutableMap`, and `ImmutableSet`
  ([Model fields](#model-fields)), declared on the `Array`, `MutableArray`,
  `Map`, and `Set` interfaces and proved by `GrowableArray`, `HashMap`,
  `OrderedMap`, and `MapBackedSet`. Bounded quantifiers are also available
  when a clause needs to quantify directly over indices or elements.

- **Who proves a condition of the second kind.**
  [Two kinds of condition](#two-kinds-of-condition) hands unbounded
  quantifiers, mathematical integers, sets and sequences beyond a map
  and a length to a proof assistant. The other course is to teach the
  built-in solver those, as Dafny's solver knows them. Left open,
  with a lean toward trying the second once everything
  before it in [Implementation steps](#implementation-steps) is built,
  since building has been quick so far. The cost to weigh then is the
  one under [Quantifiers](#quantifiers): proofs that fail after an
  unrelated edit.

- **What an `Own` says.** An `Own<R>` of an object that was never
  disowned is the only reference to it, apart from borrows, and a
  borrow lives in a parameter or a local and nowhere else
  (ownership.md, "Borrowing"). Two facts follow that the maps do not
  give. Two `Own` values are two objects. And a call that is handed
  neither the `Own` nor a borrow of it cannot write the object's
  fields, whatever its write bound says of other objects, so what was
  known of them holds after the call. An `await` is the exception,
  since another task may hold a borrow.

  Both rest on "never disowned", which is a fact about the object's
  past that a parameter's type does not show. Three ways to have it:
  - a resource class says whether it can be disowned, and the facts
    hold for the classes that cannot. This is a declaration, so a
    package verified alone can rely on it for a class it exports;
  - the compiler finds the classes that `disown` is ever called with.
    That is exact for a whole program and for a class a package does
    not export, and says nothing of an exported class, which a client
    may disown. It is the same split as open and closed classes
    (library-proofs.md);
  - an `Unmanaged<R>` can be used only while its object's flag says
    `disowned`. A copy left behind by `adopt` is then dead, and an
    `Own` is the only usable reference whatever the object's past. The
    flag is an ordinary field, so the verifier can prove such a check
    and a build can drop the proved ones.

  Decided: resource classes stay disownable, so the first
  way is not taken. The third is deferred. It can be built as a
  wrapper class when something needs it, with no change to
  `Unmanaged`.

  The direction is the one Rust takes with `unsafe`. `disown` and
  `adopt` are expected in a few small libraries, such as a cache that
  takes resources in and lends them, or a utility that keeps a worker
  running, and each is checked inside and reasoned about at its edge.
  That sharpens the second way: what matters for a class is not
  whether it is ever disowned, and is whether an `Unmanaged<R>` of it
  ever leaves the library that disowned it. Where none does, every
  reference outside that library is an `Own` or a borrow, and the two
  facts hold there.

- **Proving a library that disowns.** There are three things to show.
  - **No `Unmanaged<R>` gets out.** The type is in no exported
    signature and no public field, and no value of it is passed to a
    function outside the library. This is a check on types and
    visibility, for the checker or a lint, and needs no solver.
  - **`adopt` and release happen once.** `adopt` throws when the flag
    is not `disowned`. With that written as a `requires` on the flag,
    and the flag's changes as `ensures`, "this `adopt` cannot throw"
    is an obligation at each call like any other. A class that keeps
    one disowned resource in a field can be proved this way. A
    collection of them needs more: that every element is disowned and
    that no two are one object are conditions on every index, held
    between the collection's methods, so they wait for class
    invariants and bounded quantifiers.
  - **An `Own` it hands out is the only one.** This is the library's
    promise, and a client states nothing: it takes the `Own` to mean
    what the type says. A cache that lends a resource for longer than
    a call hands out an `Own` of a wrapper, and disposing the wrapper
    gives the resource back, so the checker's rule that an `Own` is
    released once is what returns it. Inside, the cache keeps whether
    the resource is out in a field, hands it out only when it is not,
    and the wrapper's disposal is the one thing that clears the field.
    Those are conditions on the cache's own methods, proved in the
    cache. A second request while the resource is out is the cache's
    to answer, by waiting, by returning nothing, or by throwing.

  Where the container can itself be a resource whose methods consume
  a child, as `Resource<C>` is, the checker already enforces all of
  this and there is nothing to prove. What is left for the verifier is
  what has no lexical owner: a global cache, a task that runs for the
  life of the program.

- **Termination measures.** Single and lexicographic integer tuples
  `decreases (e1, e2, ...)` are built. Ordering a sequence by its length
  or a sealed class structurally by its parts remains open until lemmas
  need them.
- **Declared write bounds on an open method.** Today's plan for a
  dispatched call is all or nothing: `readonly`, or forget everything.
  See "Finer write bounds" above. A `modifies` clause on every open
  method of a package's API is the other end, and more to write than
  the language asks for anywhere else.
- **A `spec` clause inside a private function.**
  [Failures in a private function](#failures-in-a-private-function)
  is about unmarked and `debug` clauses. A `spec` clause could be
  handled the same way. Suppose `bitVectorConstant` there had a
  `spec requires` for the width. Today `#zero` needs a
  `spec requires` of its own that says the same, and the verifier
  proves that clause at each call of `#zero`. The verifier could
  instead read the body of `#zero` at each call of it, and prove
  what `bitVectorConstant` requires there. The clause would count as
  proved when it is proved at every call. That proves it for every
  run, because every run gets into `#zero` through one of those
  calls. The verifier would have to see every call of
  `#zero`. It does not see a call written in a generic method, which
  has no body in a compile of libraries
  ([`zena check --verify`](#zena-check---verify)). It is not decided.
- **Methods and constructors that only their own package can call.**
  The rule for a private function
  ([Failures in a private function](#failures-in-a-private-function))
  covers a top-level function that the package does not export, and
  a member whose name starts with `#`. Two more kinds of function can
  be called only inside the package. One is a method without `#` of a
  class that the package does not export. For those the verifier
  would have to find every call through an interface or through an
  overridden method that can run the method, and to know that no
  object of the class gets to code outside. The other is a
  constructor: one whose name starts with `#`, and any constructor of
  such a class. A `new` runs the functions that the compiler lowers
  the constructor to, and so does the constructor of each subclass,
  so the verifier would have to follow those calls. Whether the rule
  should cover either kind is open.
- **Class invariants.** Immutable invariants and mutable `#`-private
  class invariants (assumed at entry and after non-private calls and
  `await`, proved at constructor and method returns) are built
  ([class-invariants.md](./class-invariants.md)). Invariants over public
  or subclass-visible mutable fields remain open.
- **The language service.** It could show unproved obligations in an
  editor as the author types. That needs lowering and proofs on demand
  for one function.

## Implementation steps

1. The SAT solver, as a package, with its proof checker, measured on
   standard benchmarks (#1359, #1360, #1364).
2. The rest of the solver for bit-vectors: terms, the rewriter, the
   bit-blaster, models, the SMT-LIB printer and reader, and the test
   suite's comparison with Z3.
3. Every clause recorded as a check in the verifier's compile, `spec`
   ones included (#1392), and the `assert` statement in its three
   kinds.
4. `zena check --verify` over the ZIR the compiler lowers today: integers,
   booleans, enums, immutable records and tuples; branches, loops with
   invariants, direct calls by their clauses; reports as text and as
   data. A read of mutable state is an unknown value. `spec`
   conditions still affect nothing a build generates.
5. Value/range analysis over Open ZIR (`OpenValueAnalysis`) as a prover
   before the solver, and counter-bound loop guesses proved by the solver
   ([Loop facts the verifier finds](#loop-facts-the-verifier-finds)).
   Both are built.
6. Casts to refinements as obligations, and predicates as assumptions.
   Built: a cast is a clause check of the function it is in, and the
   predicate of a refinement type is a fact in a function's body, for
   each parameter of the type (including type parameters bounded by a
   refinement) and for each value of it that the body reads: a call's
   result, a field, an element, a variable. An unconstrained type
   parameter `T` has no predicate inside the generic body; callers
   still receive the predicate at refined instantiations
   (refinement-types.md, "The verifier's obligations").
7. Mutable state: arrays and unknown functions in the solver; field
   maps, module variables, the set of fields and module variables a
   function may write, and `await` in the verifier; then new objects
   that differ from the ones there were and
   keep their fields until they leave the body; then the contents and
   lengths of `ImmutableArray` and `FixedArray`, with the index of a
   range or array loop known to be in bounds.
8. Builds that verify: `zena build --verify`, narrowing from a
   `spec requires`, and proved clauses and casts stripped (`ProvedChecks`,
   `stripClauses`) are built; per-function incremental proof caching
   remains.
9. A library compile as the input (library-proofs.md): a package
   verified alone, open operations read as they land, dispatched calls
   by their clauses, overrides verified against inherited clauses,
   `readonly` as the bound on a dispatched call, one proof per body of a
   generic function, and proofs shared between programs.
10. Lemmas, lexicographic `decreases`, `spec` functions and statements,
    and unfolding of recursive pure functions to a fixed depth (built).
11. Model fields, `ImmutableList`/`ImmutableMap`/`ImmutableSet` theories,
    polymorphic collection contracts on `Array`, `MutableArray`, `Map`,
    and `Set`, inline-tuple-union `ensures`, and bounded and type-domain
    quantifiers (built).
12. Reading a callee's body for a clause that is not proved without
    it: every call that can run only one function, at two levels,
    which is built.

Steps 1 and 2 need nothing from the compiler. Steps 3 and 9 depend on
work in the compiler's lowering.

Refinement types themselves are a separate piece of work. The first
three steps of refinement-types.md (the declaration, the checked cast,
and narrowing from `is`) need nothing from the solver or the verifier,
and can be built at any point before step 6. A refinement is over
immutable data, so its obligations need no model of mutable state and
are provable as soon as step 4 exists.
