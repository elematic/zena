# Unit analysis

Status: **Proposed.** Nothing here is built as described. The parts
that exist are three analyses with overlapping results, one each in the
checker, the verifier and the optimizer
([What exists today](#what-exists-today)), and `OpenWorld`
(`packages/compiler/src/lib/codegen/open-world.zena`), which says
whether code outside a compile could extend a class. Two things are
decided and are marked where they appear: a package and its dependency
are separate units, and the checker's analysis is deleted only after
its replacement covers what it does. The
[open questions](#open-questions) are decisions this design waits on.

## Overview

Several things the compiler has to know cannot be read off one
function. Take a function that looks a key up in a map:

```zena
function known(ages: Map<String, i32>): boolean
  static requires (ages.has('a'))
{ ... }
```

A `static` condition has to be read-only: it may read anything and
change nothing ([pure-functions.md](./pure-functions.md)). Whether
`ages.has('a')` is read-only depends on which class `ages` is. A
`HashMap` only reads. A map that counts its lookups writes a field.
The `Map` interface does not say which
([pure-functions.md](./pure-functions.md), "Which interfaces
promise"), so the answer lies in the code that calls `known`.

Two more questions have their answers outside the function that asks
them. The verifier asks what a call may write, to keep what it knows
about a field across the call. The optimizer asks which function a
call through an interface runs, to make the call direct.

Today each of those questions is answered by a different analysis, at a
different stage, over a different amount of code. This document
proposes one arrangement:

- The code is analysed one **analysis unit** at a time. Each package
  is a unit, and so is each app. A program is an app combined with the
  packages it uses.
- Inside a unit, an analysis answers these questions from the code.
- At a package's public edge, where it meets code it cannot see, a
  declaration answers them: a `readonly` member, a contract clause, a
  requirement.
- Each analysis has one implementation, which runs on the compiler's
  intermediate form, and the verifier and the optimizer both use it.
  The rule that a `static` condition is read-only is decided from it
  too.

## Terms

- **Lowering** and **ZIR**. Lowering turns each checked function into
  ZIR, the compiler's intermediate form: a graph of blocks of typed
  instructions ([ir.md](./ir.md)). There are two lowerings today. A
  **build** lowers the functions it will emit, with only the clauses
  it runs. The **verifier's compile** (`compileForVerification`)
  lowers every clause, `static` ones included, emits nothing, and
  records for each instruction the source node it was made from, when
  there is one (`IrSources.nodes`).
- **Analysis unit**, or **unit** below. The code analysed together.
  It is not the compiler's `CompilationUnit`, which is one checked
  library. There are two kinds:
  - a **package**: the code its public libraries reach in the package.
    The public libraries are the ones the manifest's `exports` lists,
    or every library when it lists none
    ([package-manifest.md](./package-manifest.md));
  - an **app**: a library that is run, which is one with a `main`
    that a build is given, or a test file, with the code of its own
    package that only it reaches.
- **Public edge.** What a package's public libraries export: the
  functions, classes, interfaces and variables another package can
  name.
- **Program.** An app and the packages it uses, combined into one
  module.
- **Dependency.** A package that a unit's code imports. It is a
  separate unit (decided).
- **Client.** Code outside a package that uses its public edge:
  another package, or an app. An app has no client.
- **Host.** What runs the compiled module and supplies its imports:
  the `zena` runtime, or a browser.
- **Dispatched call.** A call whose function is chosen when the
  program runs: a method that a subclass can override, a method called
  through an interface, or a function value.
- **Open** and **closed**. A class is open when a client could declare
  a subclass of it, and an interface is open when a client could
  declare a class that implements it. A place in the code (a
  parameter, a field, a call's result) is open when a value a client
  made can reach it. Each is closed otherwise.
  [library-proofs.md](./library-proofs.md) uses "open class" this way.
  Its "open package" is a different thing: a package whose manifest
  lists no `exports`.
- **Read-only.** Changing nothing a caller can see, as
  [pure-functions.md](./pure-functions.md) defines it.
- **Obligation.** A place where the language demands read-only code:
  a `static` condition, the argument of `old`, the body of a
  `readonly` function or method, and the body of a method that
  overrides or implements a `readonly` one.
- **Promise.** A declaration that binds every implementation:
  `readonly` on a method, a contract clause on a method. Each
  implementation and override is held to it.
- **Requirement.** A declaration that limits what may be put in a
  parameter, a field or a result to values that keep a stated promise.
  A parameter typed `HashMap` is one: only a `HashMap`, whose `get` is
  declared `readonly`, can be passed.
- **Unit analysis.** An analysis whose answer for one function can
  depend on any other code in the unit.
- **Class flow.** The unit analysis that says which classes' objects
  can reach a value ([The unit analyses](#the-unit-analyses)).
- **Write bound.** The set of fields a function may write, and of
  which objects ([verifier.md](./verifier.md), "What a call may
  write").
- **Summary.** What a unit's analyses concluded about each function of
  its public edge: its effects, and whether its result is new.

## Where a fact comes from

The rule this design follows:

> Inside a unit, a fact about code comes from analysing the code.
> At a package's public edge, it comes from a declaration.

Inside a unit every body is at hand, and none of them can change
without the unit being analysed again. So an analysis can know a fact
that nothing declares. For example, in a package:

```zena
function size(entries: Map<String, i32>): i32
  static requires (entries.has('a'))
{ ... }

export function count(): i32 {
  let entries = new HashMap<String, i32>();
  ...
  return size(entries);
}
```

`size` is not exported, and its one caller passes a `HashMap`. An
analysis of the package can see that, so `entries.has('a')` in `size`
is read-only. No declaration is needed.

Export `size` from a public library and a client can pass any `Map`.
The package's analysis cannot see the client. Now the function has to
say what it needs, and the client's unit checks each call against that
([Requirements](#requirements)).

## Where a client comes in

A package's analysis has to know where a client's code or values can
come in. There are three ways.

**A subclass.** A client's class can be a subclass of a class unless
the class cannot be extended at all (it is `final`, a case class, an
extension class, or sealed over variants that are themselves closed),
or the public edge names neither it nor an extendable class of the
package that extends it. With `class Base` kept private and
`export class Derived extends Base`, a client's subclass of `Derived`
is a `Base`. `OpenWorld.isOpenClass` answers this.

**An implementation.** A client's class can implement an interface
when the public edge names the interface or one that extends it, or
when a class of the package that a client can extend implements it.
`OpenWorld.isOpenInterface` answers this.

**A value.** A client's value enters the package at:

- a parameter of anything a client can call: a function of the public
  edge, a public member of a class the client can hold, a function
  value the package hands to a client;
- `this` in a method of an open class;
- the result of a dispatched call a client can supply the function
  for, and a caught error;
- a field a client can assign: a public `var` field of a class the
  client can hold, any field a client's subclass can reach, an
  exported variable.

From those places a value flows on like any other, and class flow
follows it. A place no such value can reach is closed: a private
function's parameter whose callers all pass values made in the
package, a local, a field only the package assigns.

A client can hold a class it cannot name:

```zena
class Quiet implements Meter { ... }   // not exported

export interface Meter {
  reading(): i32;
}

export function make(): Meter {
  return new Quiet();
}

export function read(meter: Meter): i32 {
  return meter.reading();
}
```

`Quiet` is closed: a client cannot name it, so it has no subclass the
package does not hold. `make` hands one out as a `Meter`, so a client
can call `Quiet`'s `reading`, and can hand the object back to `read`.
But `Meter` is exported, so the client can also pass a class of its own
to `read`. The parameter `meter` is open, and what `meter.reading()`
changes is not known to the package's analysis unless `Meter` promises
something about `reading`.

A type argument of a public generic is also a client's to choose. The
design for this is to stand a made-up class in for the type argument
when a package is compiled by itself
([library-proofs.md](./library-proofs.md), "Stand-in type
arguments"). A method called on a value of that type is then a call a
client can supply the function for. Stand-ins are being built by the
lowering work. Until they land, a generic function or class has no ZIR
in a package's unit.

An app has no client. What stays unknown in it is what the host
supplies: the parameters of the app's exported functions and the
results of its imports. The class-flow analysis that exists treats
those as unknown already
([type-propagation.md](./type-propagation.md), "The analysis").

## Units and programs

### A dependency is a separate unit

Decided. Suppose package A uses package B, and A's analysis
took B's bodies as part of A's unit, with only A's public edge open.
What it concluded about B would be wrong in a program where a third
package also calls B: that package can pass B a class A's analysis
never saw, and B can hand it on to A.

So B is analysed once, as its own unit, with its whole public edge
open, and A reads B's summaries. With class flow as designed this
loses nothing. Class flow keeps one set per parameter, whoever calls,
and a parameter of B's public edge is open, so analysing B's bodies
again inside A's unit would find the parameter unknown as well.

A summary is inferred from B's bodies, so what A concludes holds for
that version of B. Whether A may read an inferred summary, or only
what B declares, is an [open question](#open-questions).

### What each unit judges

- **A package's unit** judges the clauses and obligations of the code
  its public edge reaches, with every client unknown. What it accepts
  holds in every program that uses the package. That is what lets a
  package be verified once
  ([library-proofs.md](./library-proofs.md)). The statement is
  relative to the compiler's version, the target and the exact
  versions of the package's dependencies
  ([verifier.md](./verifier.md), "A verified package"). One exception
  is known and not closed: a client's subclass that overrides a field
  with a `mutating` getter
  ([pure-functions.md](./pure-functions.md), "Open questions").
- **An app's unit** judges the app's own code, where nothing is open
  but the host. At each call across a public edge it proves the
  callee's `requires` and requirements, as every caller does
  ([verifier.md](./verifier.md), "A verified package").
- **A program** judges nothing again. A package's code keeps the
  verdict of its own unit, whatever the program passes it.

So `known` from the overview, exported from a public library, is an
error in its package however its tests call it: a client can pass any
`Map`. A build of a test reports it, since the build analyses the
package's unit as well as the test's.

`zena check --verify <paths>` stays as a third way to pick roots: every
function of the named libraries, reached or not, for an author's own
checks ([library-proofs.md](./library-proofs.md), "Roots").

### What combining gives

When a program is built, the edges between its units close: every
class that can reach each parameter is now in hand. Class flow over
the whole program then resolves dispatched calls that no package could
resolve by itself, and the optimizer makes them direct. That is what
the optimizer's class flow does today, on a program's ZIR after
inlining.

## Stages

| Stage         | Reads                                    | Produces                                                                       | Runs                          |
| :------------ | :--------------------------------------- | :----------------------------------------------------------------------------- | :---------------------------- |
| Check         | one library and its imports              | types, and the errors that declarations settle                                 | per library; in the editor    |
| Reachability  | the unit's checked libraries             | the functions and classes the unit can run, each generic at its type arguments | per unit                      |
| Lowering      | reached functions                        | ZIR                                                                            | per unit                      |
| Unit analyses | ZIR, the summaries of dependencies       | the facts in the next section, and the unit's own summaries                    | per unit                      |
| Verification  | ZIR with every clause, the unit analyses | each clause proved, shown to fail, or not proved; each obligation judged       | per unit                      |
| Combining     | the units' ZIR                           | one program, with the edges between units closed                               | per program                   |
| Optimization  | the program's ZIR, class flow over it    | direct calls, removed allocations                                              | per program, optimized builds |

Reachability and lowering exist. Every build is to prove its `static`
conditions ([verifier.md](./verifier.md), "What a build proves"). That
is decided and not built: today only `zena check --verify` runs the verifier.

### One lowering

The table has one lowering, of each unit, and a program made by
combining units. Today there are two lowerings of a whole program, and
neither is made from the other. A build that proves its `static`
conditions would run both.

The target is that a build's ZIR is a transform of the ZIR that was
verified: the `static` clauses are removed, the generics are made at
the program's type arguments, and each operation that was left open at
a package's edge is rewritten once the program settles it. A fact
found before the transform then holds after it, and a package's ZIR
and proofs can be cached and used again by every program.

Whether lowering can be arranged this way is a question for the
lowering work, which owns [ir.md](./ir.md) and
[library-proofs.md](./library-proofs.md). What has to be known:

- whether the build's choices that the verifier's compile does not
  make (templates for generic bodies, tuple parameters passed as
  separate arguments) can be passes over ZIR;
- which decisions lowering takes from the whole program, beyond the
  open operations it already records
  ([library-proofs.md](./library-proofs.md), "Open operations").

Until that is answered, the unit analyses are one implementation that
runs on each lowering: on the verifier's compile for verification and
the read-only rule, and on a build's ZIR for the optimizer. A fact
found on one lowering does not carry to the other, since their
instructions differ.

## The unit analyses

Four analyses, each answering one question about the unit's ZIR.

- **Class flow: what reaches a value.** For each reference value, the
  set of classes its object can be, and for a function value the set
  of functions it can be. The answer is "unknown" when a client or the
  host can supply the value. From it: which functions a dispatched
  call can run.
- **Effects: what a function may change and read.** For each
  function, its write bound, whether it changes something that is not
  a field (a module variable, the host), and whether it reads state
  that can change. A dispatched call takes the union over the
  functions class flow gives it. When class flow says "unknown", the
  call may change anything, unless the member it names promises
  otherwise. A call of a dependency's function takes that function's
  summary.
- **Ownership of new objects.** Which values a function made and has
  not handed to anything that keeps them. A write to one is no write a
  caller can see.
- **New results.** Whether a call's result is an object nothing else
  holds. An example of the need: `for (let key in ages.keys())` calls
  `keys()` and then `next()` on its result, and `next()` writes the
  iterator's position. That write is invisible to a caller only if the
  iterator is new.

Class flow is what [type-propagation.md](./type-propagation.md)
describes. Effects and ownership are what the verifier computes for
itself today, and what the checker's purity analysis computes on the
syntax tree.

Each analysis keeps, for a fact it reports, the instruction it rests
on. In the verifier's compile an instruction made from source has its
source node, so a message can name a place in the source and the chain
of calls that leads to it.

Who reads them:

| Reader             | Uses                                                                                                           |
| :----------------- | :------------------------------------------------------------------------------------------------------------- |
| Verifier           | a call's effects, to keep a fact about a field across it; the objects a function owns; a dispatched call's set |
| Optimizer          | a dispatched call's set; the allocations a function owns                                                       |
| The read-only rule | whether an obligation's code changes something ([Read-only bodies](#read-only-bodies))                         |

## Read-only bodies

Each obligation has to be read-only. Today the checker decides this
for the whole compilation at once, on the syntax tree, after every
library is checked (`checkPurityObligations` in
`packages/compiler/src/lib/compiler.zena`). It follows the bodies of
the functions an obligation calls. For a method that a subclass can
override, it takes every override the compilation holds. For a call
through an interface it takes the interface's declaration and nothing
else.

Proposed: split the rule in two.

- **The checker reports what the body's own text and the declarations
  it names settle.** An assignment to a module variable or to a field
  of an object the body did not make is an error. A call of a member
  declared `readonly` is accepted. So is a read.
- **Verification decides the rest**: a call of a function that is not
  declared `readonly`, a call through an interface that makes no
  promise, a call of a function value, a loop over a collection
  through its iterator. The checker records each such obligation and
  reports nothing for it. Verification asks the effects analysis
  whether the obligation's code changes something. If it does or may,
  `zena check --verify` and a build report an error at the obligation, with
  the chain of calls, as the checker's message has it now.

Consequences:

- **An error of the second kind appears when the unit is analysed**:
  in a build, or in `zena check --verify`. That includes the plainest case,
  `static requires (isPort(port))` where `isPort` is a top-level
  function that says nothing. Most of the conditions in the test
  files are of that kind
  (`tests/language/semantics/contracts/static-reads.zena`).
- **The language service does not show such an error by itself.** The
  language service is the program behind the editor (`zena lsp`): on
  each edit it runs the parser and the checker and marks their errors
  in the source. It runs no reachability, lowering or verification.
  A clause the verifier shows to fail has the same gap, so the
  language service will need to run a unit's lowering, analyses and
  proofs in the background for either to show in the editor.
- **The checker follows no bodies.** The checker's analysis
  (`analysis/purity.zena`) is then needed only for what else reads it.
  It keeps four facts for each function: whether it has an effect,
  writes, reads state, and reads state that can change. The last two
  decide whether a function is pure. Three planned features need
  that, none of them built: refinement predicates, the evaluator that
  runs a condition at compile time, and a hover in the editor that
  says whether a function is pure, read-only or neither
  ([pure-functions.md](./pure-functions.md), "The hover",
  "Implementation steps"). The file is deleted once the effects
  analysis keeps all four facts and nothing reads the old one
  (decided). [verifier.md](./verifier.md), "What a call may
  write", plans the reverse, with the checker's inference growing to
  keep the verifier's set of fields. This proposal would replace that
  plan.
- **A generic body is judged where it has ZIR**: in its package's
  unit once stand-in type arguments land, and until then only in the
  programs that use it. Today the checker judges it once, on the
  syntax tree.
- **Code nothing reaches is not judged.** Lowering makes ZIR only for
  reached functions. An obligation in an unreached function is
  checked today and would not be.
- **In a unit, a class passed in one place can make a condition
  elsewhere an error.** A counting map passed to `size` in the example
  above makes the condition in `size` an error. Class flow knows which
  call passes it, so the message can name that call. A condition on a
  `Map` that no counting map reaches is not affected.
  [pure-functions.md](./pure-functions.md), "Which interfaces
  promise", turned down a rule under which it would be.

The rule does not move until the unit's analysis covers what the
checker's does ([Order of work](#order-of-work)). Until then it stays
as it is: a call through an interface that makes no promise is an
error.

## Requirements

At a public edge, a function says what it needs of a value, and the
client's unit checks the call. Two ways exist:

- **The class.** `ages: HashMap<String, i32>`. `HashMap` declares its
  lookups `readonly`, which holds every subclass to it.
- **A stricter interface.** An interface that extends `Map` and
  restates `get` as `readonly`. A class has to implement it to be
  passed.

A third is proposed and not designed. It adds one form of condition,
`readonly x.member`, which says that the named member of whatever
object `x` is changes nothing. No build can run it, so it is allowed
only where a condition is proved:

```zena
function known(ages: Map<String, i32>): boolean
  static requires (readonly ages.has)
  static requires (ages.has('a'))
{ ... }
```

The caller's unit proves the first clause as it proves any `static
requires`: from the argument's class when the type gives it, as for a
`HashMap`, and from class flow otherwise. Inside `known`, the clause is
a fact about `ages`, so the second clause is read-only.

A clause covers a parameter. A field, a result and a type parameter's
bound need the fact to travel with a type, and
[refinement-types.md](./refinement-types.md) has the form for that. A
refinement is a named type with a condition over `self`, and a `static`
one has a condition that is proved:

```zena
static type Lookups<K, V> = Map<K, V> where (readonly self.get && readonly self.has);
```

So the proposal is one new condition, written in a clause now and in
a refinement once refinement types exist. It adds no new kind of type.
A cast to a refinement is checked when the program runs if the
compiler cannot prove it, and nothing at run time says whether a
method is read-only. A cast to `Lookups` would then have to be proved,
or classes would have to carry that fact at run time
([Open questions](#open-questions)).

## What exists today

| Fact                        | Checker (`analysis/purity.zena`, syntax tree)                                                    | Verifier (`packages/verifier`, ZIR)                              | Optimizer (`codegen/ir`, ZIR, `-O2`, programs) |
| :-------------------------- | :----------------------------------------------------------------------------------------------- | :--------------------------------------------------------------- | :--------------------------------------------- |
| What a function may change  | four facts per body, with the chain of calls                                                     | `writes.zena`: fields, of which objects, and module variables    | none                                           |
| The objects a function owns | a `let` bound to `new`, an array literal or an allocating call; `this` in a constructor          | `writes.zena`, `translate.zena`: `struct_new`, constructor calls | `escape.zena`, `sroa.zena`                     |
| What reaches a value        | none. A class's method: every override in the compilation. An interface's: its declaration alone | none. A call through an interface may write anything             | `propagate.zena`                               |
| Where a client can come in  | none                                                                                             | the operations lowering recorded as a client's to change         | not asked                                      |

Three things follow from the table:

- "What may this function change" is computed twice, by different
  rules, on different forms of the code. They already differ: a call
  of the host and a read of state that can change are in the checker's
  answer and not in the verifier's write bound, and the bound says
  which fields of which objects are written where the checker says
  only that something is
  ([verifier.md](./verifier.md), "What a call may write").
- The one analysis that knows what reaches a value runs only in
  optimized builds of programs.
- Only lowering asks where a client can come in.

Units are not what the table's analyses work over. The checker's
analysis and the optimizer's take the whole compilation. The
verifier's compile takes a package by itself, with the code it reaches
in dependencies inside it.

### Effects on ZIR beside the checker's

Step 4 of [Order of work](#order-of-work) made the verifier's bounds
answer the checker's four questions, so the two can be set side by
side. `packages/verifier/dev/effects.zena` does that for the functions
written in the files it is given, each compiled as a library is. For
six packages of this repository (`sat`, `smt`, `markdown`, `terminal`,
`changes`, `semver`), 811 functions:

| Question                  | Both say the same | Only the bound says yes | Only the checker says yes |
| :------------------------ | :---------------- | :---------------------- | :------------------------ |
| Does it change something? | 683               | 128                     | 0                         |
| Is it anything but pure?  | 702               | 109                     | 0                         |

The bound never calls a function read-only that the checker says
changes something. Where it is stricter, the first cause it gives is
one of four:

| Functions | What the bound sees                                                                    | Why the checker does not                                                                                                                     |
| :-------- | :------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- |
| 92        | Making an `Error` captures a stack trace, by a call of a function value or of the host | It excuses `Error`'s constructor by name                                                                                                     |
| 23        | A call of a method that a client's class can override                                  | It takes the overrides the compilation holds                                                                                                 |
| 12        | A write to an array held by an object the function made, as `push` on a new list is    | It follows what a new object holds ([The unit analyses](#the-unit-analyses), "Ownership")                                                    |
| 1         | Hashing a string, which keeps the hash in a field of the string                        | `hashCode` changes nothing by the language's rule ([pure-functions.md](./pure-functions.md), "Members that are read-only without saying so") |

The bound reads the bodies the compiler makes as well as the ones it
lowers from source: a case class's `==` and `hashCode`, field
accessors, the string helpers and the rest ([ir.md](./ir.md), §4.2).
The last row's write is in one of them, the helper that hashes a
string.

So before the read-only rule can rest on ZIR
([Read-only bodies](#read-only-bodies)), three things are needed, and
one is a decision:

- a way to say that a host function, or a function value, changes
  nothing a program can see
  ([Open questions](#open-questions), "Host functions");
- the ownership analysis;
- a way to say that a field holds only a value computed from the rest
  of its object, as a string's hash does, so that filling it changes
  nothing a program can see.

The second row is the difference the design is about: a package's
client can override the method, and only a declaration can promise
what an override does.

## Order of work

Each step is useful by itself. Sizes are rough guesses.

1. **One object that says where a client can come in.** `OpenWorld`
   says whether a client's class can extend a class or implement an
   interface. Done. An app has no `OpenWorld`, which the analyses of
   step 2 read as "nothing is open".
2. **Class flow in the verifier's compile.** Built, and not relied
   on yet. `propagate.zena` runs there for a sink that asks for it
   (`ClassFlowSink`), with a model of a package's client outside the
   compile ([type-propagation.md](./type-propagation.md), "In the
   verifier's compile"). On eleven packages of this repository the
   model has the callees of 77 of 419 dispatched calls, and takes from
   2 ms to 2.5 s; the two slowest hold the compiler. Most of the calls
   it does not have read an options record or call a plugin that a
   client passes in.

   Three reviews, each by a reader asked to find a client that makes a
   call run a function the answer leaves out, found such a client each
   time. So `ClassFlow.calleesOf`, which a proof would read, gives no
   answer in a compile of libraries, nor in any compile where the
   analysis lost track of a value. Two things stand between the model
   and an answer a proof can rest on:

   - the compile has to hold all of a package's code that a client can
     run ([What a package's compile does not hold](#what-a-packages-compile-does-not-hold));
   - a value the analysis lost track of has to be told apart from a
     value from outside. When it is the callee of a call, the function
     that runs is the package's own, and the analysis gives that
     function's parameters nothing of the call.

3. **The verifier reads class flow.** A call through an interface
   whose set of functions is known takes the union of their write
   bounds, where today it may write anything. One PR. The proof cache
   keys a proof on the write bounds of what a function calls
   ([verifier.md](./verifier.md), "Cost, the cache and parallel
   proofs"). The key has to gain the set class flow gave each
   dispatched call, since a class added elsewhere in the unit can
   change that set.
4. **Effects on ZIR.** Extend the verifier's write bounds with changes
   that are not fields, with reads, and with the chain of calls for
   messages. Built, and read by nothing but the verifier's own
   formulas yet:

   - a bound names the module variables a function may assign, and the
     verifier has a value for each;
   - a bound also holds the elements of arrays and linear memory a
     function may write, what it may read of the state there was at
     the call, and whether it suspends;
   - each thing in a bound has its cause: the chain of calls that ends
     at the instruction that writes or reads
     (`packages/verifier/src/writes.zena`);
   - `packages/verifier/src/effects.zena` reads a bound as the four
     facts the checker's analysis keeps, and
     `packages/verifier/dev/effects.zena` prints both analyses'
     answers for the functions of the files it is given.

   [Effects on ZIR beside the checker's](#effects-on-zir-beside-the-checkers)
   has what the two answer for six packages of this repository.

5. **The read-only rule moves.** The checker keeps the half that
   declarations settle and records the rest, and verification decides
   it from step 4. Several PRs.
6. **Summaries.** A package's unit writes the summaries of its public
   edge, and a unit that depends on it reads them and analyses none of
   its bodies.
7. **The optimizer shares the implementation.** Class flow is shared
   from step 2. Ownership and the optimizer's escape pass
   (`escape.zena`) are merged where they ask one question. Whether
   they do is not examined yet.

Steps 1 to 4 change no rule of the language and wait on no decision.
Step 3 waits on step 2's answers being ones a proof can rest on, which
they are not yet. Step 4 does not need class flow and can go ahead.
Step 5 waits on the open questions "Whether the read-only rule moves"
and "Code nothing reaches", and on stand-in type arguments. Step 6
waits on "What a unit may read of a dependency". One lowering is the
lowering work's to plan and is in no step here.

## What a package's compile does not hold

Step 2 showed that "inside a unit every body is at hand" is not yet
true of a package compiled by itself. Reachability keeps the functions
something reaches, from the roots it is given. A client can run code
those roots do not reach:

- **A dependency's code the package does not use.** A constructor of a
  standard library class that the package never calls, a method that
  changes an object's private state. So class flow reads every
  library that is not the package's own as open: its functions are
  called from outside, its variables are read and assigned from
  outside, and a private field of its classes may hold anything in an
  object a client made or holds. That is the price of having no
  summaries yet (step 6).
- **The package's own code that reachability or lowering leaves
  out**: a generic whose type parameter has no stand-in, a generic
  method, a body lowering abandons at a stand-in, a mixin a client
  applies to its own class, a member a client reaches only through a
  supertype it can name, the constructor phases a client's subclass
  runs, and a member of a class the client holds that the package
  itself never calls: `put` of a `Cell<i32>` the package only ever
  reads. These bodies are not verified either. Class flow looks for
  them, by declaration (`ClientEdge`) and, for an object a client
  comes to hold, by the members of its class
  (`Propagation.#isPartial`), and reads a library that has one as it
  reads a dependency. That search is not complete. A third review
  found three more kinds it misses: a private generic that a client's
  instance of a public generic calls at the client's type argument, a
  member a client's instance of a generic subclass inherits from a
  private base, and a default argument's expression, which is lowered
  where the client calls. The fix is to root all of them
  ([library-proofs.md](./library-proofs.md), "Roots"), which is the
  lowering work's, and which the link step of one lowering would
  replace: a program's instances would then be made from the
  package's own bodies, in the compile.

Two rules came out of it that the analyses after this one inherit:

- **A value from outside is unknown all the way down.** A read of a
  field or an element from an object a client may have made is
  unknown too, where code outside could have written it.
- **A client can use a type it cannot name.** It can hold an object of
  a private class, and make a `Box` of it by inference. So a generic
  is called from outside at a type argument once the client holds an
  object of that class, and not before.

## Alternatives considered

### Whole programs only

In a program nothing comes from a client, so one analysis of the
program answers every question, and a package needs no declarations
for its clients. The cost is that nothing is known about a package
until a program uses it. A package could not be verified once, each
proof would be redone in every program, and a release of one package
could break the proofs of another that only shares a program with it.

### A program judges its packages again

A program knows more than a package by itself, so it could accept a
condition the package's own unit rejects: `known`, exported, in a
program that only ever passes a `HashMap`. An earlier draft had a
build judge everything it reaches this way. A condition would then
pass in a package's tests and fail when the package is verified, and a
package's code would have a different verdict in each program.

### Declarations only

Every dispatched call is judged by what its declaration promises, and
nothing is inferred. This is modular, and the checker can report all
of it. The cost is a declaration on every member of every interface
that code under proof touches, including interfaces and classes that
never leave their package. [pure-functions.md](./pure-functions.md),
"Declaration", asks for a declaration only where a caller cannot know
which body runs.

### Every implementation in the compilation

For a call through `Map`, take the `get` of every class the compile
loaded that implements `Map`. No class flow is needed. One counting
map anywhere then makes every lookup through `Map` an error, far from
the class that caused it. Turned down
([pure-functions.md](./pure-functions.md), "Which interfaces
promise").

### Reachability before the read-only rule

Reachability says which classes a program uses as a `Map` somewhere.
It does not say which of them reach one call. So a counting map the
program uses still makes every lookup through `Map` an error, and only
a counting map the program never uses is left out. A package by itself
has no `main` to run reachability from.

### A requirement as a new kind of type

`ages: Map<String, i32> where (readonly get)` would put the
requirement in the type with no declaration. It is a structural layer
over nominal types, and
[refinement-types.md](./refinement-types.md) left unnamed refinements
in annotations out for reasons that apply here too: no name for a
message, and no identity to reason about.

## Open questions

- **Whether the read-only rule moves**
  ([Read-only bodies](#read-only-bodies)). The lean is the first
  answer, staged so that nothing is deleted before its
  replacement works. Three answers:
  - _It moves._ One analysis answers "what may this function change".
    The costs are the consequences listed in that section. Every build
    then runs the unit analyses, on top of the proofs builds are
    already to run. The cost of that is not measured (step 2 measures
    class flow).
  - _Only dispatched calls move._ The checker goes on following the
    bodies of direct calls, as now, and hands over only what needs
    class flow. The language service keeps most errors with no
    background work. Two analyses of "what may this function change"
    remain and have to agree.
  - _It stays._ A call through an interface that makes no promise is
    an error even where the package can see every class that reaches
    it. Steps 1 to 4 are still worth doing for the verifier.
- **Which libraries of a package are public, and which are apps.**
  The public libraries come from the manifest's `exports`, and with no
  `exports` every library is public. So a package of apps alone, with
  nothing for a client to import, is analysed as if all of it were
  public, and each of its functions has to hold for callers it will
  never have. Three ways to say otherwise: an empty `exports`; no
  `exports` meaning nothing is public, which changes what the manifest
  means today; or a list of the package's apps in the manifest. A
  package can hold several apps and several public libraries, and a
  library both an app and the public edge reach is judged at the
  public edge.
- **What a unit may read of a dependency.** Today a function in
  another package is judged by its body, which
  [pure-functions.md](./pure-functions.md), "Across packages", records
  as decided.
  - _Inferred summaries_ keep that decision: nothing in a dependency
    has to be declared, and a unit's verdicts hold for the exact
    versions of its dependencies. A release that adds a log line to a
    function can break a package that called it in a condition.
  - _Declarations only_: a unit's verdicts rest on what its
    dependencies declare. Every function of a public edge that an
    obligation calls then has to be declared `readonly`, or the call
    may change anything. The standard library has few such
    declarations today. This would reverse the decision to judge a
    dependency's function by its body.
- **A cast to a refinement that says `readonly`**
  ([Requirements](#requirements)). Either the cast must be proved, or
  a class carries at run time which of its methods are read-only, so
  that the cast and `is` can test it. The first makes these the only
  refinements whose casts can be refused. The second costs space in
  every class's run-time type information.
- **Code nothing reaches.** `zena check --verify <paths>` roots every function
  of the named libraries. A package's unit and an app's do not, so an
  obligation in a function nothing reaches is not judged there.
  Whether to report it as unchecked, or to root it, is not decided.
- **Whether a package's summaries and proofs are published with it.**
  A program's build could then read them and not compute them again.
  The cost is a format to keep stable across compiler versions, and a
  registry that either runs the analysis or takes the publisher's word
  ([verifier.md](./verifier.md), "A verified package").
- **Host functions.** A call of the host may do anything, so a
  function that makes an `Error` is not read-only on ZIR: the
  constructor captures a stack trace through the host, or through a
  function value the embedder sets
  ([Effects on ZIR beside the checker's](#effects-on-zir-beside-the-checkers)).
  The checker excuses that constructor by name. A declaration could
  say it of any host function, as `readonly declare function` would,
  and nothing could check the promise. Not decided.
