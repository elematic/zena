# Library proofs

Status: **Partly built.** The library compile's roots are: a package is
checked on each of its targets (`Compiler.checkPackage`), and
reachability starts from its public API (`LibraryRoots`,
`CompileSession.compilePackageForVerification`). Open operations and
stand-in type arguments are not, so the ZIR the verifier reads
(`compileForVerification`, [ir.md](./ir.md) §4.2) still depends on the
program in the ways [Background](#background) describes. Of
reachability summaries, the part #1312 made is built.

A package's author should be able to run `zena verify` once and have
its proofs hold in every program that uses the package, so that the
package manager can mark a package as verified. This document describes
the compile that makes such proofs possible: which functions it
lowers, how its ZIR leaves open what depends on the program, and how
generic code is proved for every type argument. It also describes the
per-library part of reachability analysis that every compile can share.

Ordinary builds do not change. What they keep and how they lower it
stay as they are.

## Background

The verifier reads ZIR straight from lowering
([verifier.md](./verifier.md), "Input"). Lowering runs after
reachability analysis (RTA) has seen the whole program and uses what it
found. Take this library:

```zena
export class Account {
  var balance: i32 = 0;
}

export function deposit(a: Account, amount: i32): void
  ensures (a.balance == old(a.balance) + amount)
{
  a.balance = a.balance + amount;
}
```

In a program where no subclass of `Account` overrides `balance`,
lowering reads and writes `a.balance` as a field, and the proof of the
`ensures` is arithmetic on that field. Another program can declare a
subclass whose `balance` has a getter and setter of its own, a setter
that keeps a fee, say. There `a.balance` is lowered as calls through
the vtable, the `ensures` is false for that subclass, and the proof from
the first program says nothing about it.

Calls depend on the program less. The verifier knows a call by the
clauses of the declaration it names, and an override takes those
clauses on ([verifier.md](./verifier.md), "Overrides"), so a direct call
of a method and a call of it through the vtable have the same contract.
What a call may write is different: purity inference reads the body the
program's lowering calls, and an override's body can write more, unless
the declaration bounds it: a `readonly` member, a getter, `operator ==`
and `hashCode` are read-only in every implementation
([pure-functions.md](./pure-functions.md), "Declaration").

A generic function has no ZIR of its own at all. Lowering makes one
body per specialization the program creates, `Box<Foo>.get` and
`Box<Bar>.get`, and a library compiled on its own creates none for the
type arguments its clients will use.

So a proof can depend on the program in two ways: through what lowering
decides from the program's classes, and through the type arguments a
generic is specialized with.

## The library compile

`zena verify` compiles a library as it compiles a program, with three
differences:

- RTA starts from the library's public API instead of from `main`
  ([Roots](#roots)).
- Where lowering would decide something from classes a client could
  add, it emits an open operation instead ([Open operations](#open-operations)).
- The public API's type parameters are specialized with stand-ins,
  one for each way a type argument can be represented
  ([Stand-in type arguments](#stand-in-type-arguments)).

Its ZIR reaches the verifier through `compileForVerification`, with
`IrSources` and the clause checks as today. Nothing is emitted.

### Roots

An ordinary build roots RTA at `main` and at the exports of the entry
library (and of the host-boundary libraries, `isHostBoundaryLibrary`).
Another library's exports are never roots, so moving helpers into a
shared library keeps none of them alive.

The library compile takes its roots from what `zena verify` was asked
to prove:

- **A package**, for its verified mark: the package's public API. For
  a closed package, one whose manifest lists `exports`
  ([package-manifest.md](./package-manifest.md)), that is the exported
  functions, classes and globals of the listed libraries, including
  what they re-export from the package's other libraries: a main
  library that only re-exports is a common layout. A library the
  package keeps private is proved where public code reaches it, and an
  export that no public code reaches is not proved, since no client can
  run it. An open package, one without `exports`, lets clients import
  every file, so every export of every library is a root.
- **Named libraries** (`zena verify <paths>`): every function and class
  of those libraries, reached or not, as [verifier.md](./verifier.md)
  ("Builds") describes for an author's own checks.

For a root class, every member a client can call is a root: its public
methods, accessors and constructors. A member with no body, an
abstract or `declare` method, has nothing to prove. A class that
declares no constructor has one the compiler synthesizes, which is not
handed to the verifier, as no body without source is.

Some declarations with source bodies are not lowered yet, and a
compile's caller reports them as not verified (it gets each target's
`LibraryCheck`, whose program holds every declaration):

- a generic function or class, which waits for stand-in type
  arguments ([Stand-in type arguments](#stand-in-type-arguments));
- a mixin's methods, which need a host class to be applied to. A
  stand-in host, a class that applies the mixin and nothing else, would
  root them, as a stand-in argument roots a generic;
- an interface's constructor (`interface Maker { new(n: i32): Maker
{ … } }`), which reachability does not root yet.

### Open classes and members

A program can change the answer to a question about a class only by
adding a class that extends it. So a class is **closed** when no code
outside this compile can extend it:

- it cannot be extended at all: it is `final`, a case class, or
  `sealed` with every variant closed by these rules; or
- it is declared in this package and no code outside the package can
  name it: no library of the public API declares or re-exports it.

Every other class is **open**, whichever package declares it. A
function here that takes a `GrowableArray<i32>` reads members of a
standard library class that a program can extend and pass in. A class
of a dependency is open or closed by the same rule applied to the
dependency's public API.

Mixins and interfaces follow the same rule. An exported mixin is open:
a program applies it to its own class, which can override the mixin's
methods, so `this` in the mixin's body is any host. An exported
interface is open, since an interface cannot be `final` or `sealed`. An
interface that no code outside the package can name is closed: every
class that implements it is in this compile.

Some members of an open class are closed, because no subclass can
override them:

- a `#` member: private access is never virtual (`lowering.zena`,
  "Private access is never virtual"), and a subclass cannot name it;
- a `final` method or accessor, which the checker refuses to override.
  A `final` field's synthesized accessors are not final yet (#1409), so
  until that is fixed a `final` field is open.

A field declared `var(#count) count: i32` has a public getter a
subclass can override and a private setter it cannot: reads of `count`
are open, and writes of `#count` are closed.

Lowering's answers about a closed class or member hold in every program,
because the library compile has seen every class that extends the class,
and RTA has followed every path from the public API to each of them. So
the proofs keep that precision, and since most state is private, most
member reads inside a class's own methods stay closed. In the example,
`Account` and `balance` are open; with `final class Account`, or with
`balance` as a `final` accessor, `a.balance` keeps lowering's answer.

### Open operations

Lowering decides these things from the program's classes today. The
first six are template ZIR's recorded decisions
([template-zir.md](./template-zir.md), "Recorded decisions"), since they
also depend on the class a type argument stands for; the last two read
tables RTA builds from the program's classes and record shapes:

| question lowering answers today                        | where                                             |
| ------------------------------------------------------ | ------------------------------------------------- |
| does a subclass override this accessor                 | `LoweringContext.accessorOverriddenBySubclass`    |
| does a subclass provide this method                    | `LoweringContext.memberProvidedBySubclass`        |
| does the vtable have this slot                         | `LoweringContext.vtableSlotIndex`                 |
| which class in the chain provides this method          | `LoweringContext.resolveDevirtualizedMethod`      |
| is `==` on this class identity                         | `lowerClassEquality`                              |
| does a cast's operand already conform                  | `lowerAs`                                         |
| does this class implement the interface `x is I` names | the interface type-test tables (`typeTestSlots`)  |
| which record shapes reach a value of this record type  | the record dispatch tables (`findRecordDispatch`) |

In the library compile, where the answer concerns an open class, an
open member, an open interface or a type parameter, lowering emits an
operation that leaves it open:

| open operation                                                                         | what the verifier takes it to mean                                                                        |
| -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| read or write an open member of a value of an open class                               | the field, or a call of an accessor a subclass declares, known by the member's declaration                |
| call an open method of a value of an open class, or a method through an open interface | a call known by the clauses and the write bound (`readonly`) of the declaration the call names            |
| `==` or `hashCode` on a value of an open class or of type `T`                          | a call of the `operator ==` or `hashCode` of the value's class, or identity when that class declares none |
| `is` and `as` against an interface, or involving `T`                                   | a test of the value's class                                                                               |
| read a field of a record through a wider record type                                   | the field's value                                                                                         |
| `toString`, a template literal or `match` on a value of type `T`                       | as its declaration says, or nothing known                                                                 |

Each operation's meaning is written once, in [ir.md](./ir.md), when it
is built, with the list of resolutions it can have in some program; the
verifier's reading has to hold for each of them, and the resolver
produces one of them.

A read of an open member and an `==` or `hashCode` on an open class
can run code a client wrote. The language bounds what that code may
do: a getter is read-only unless it is `mutating`, and `operator ==`
and `hashCode` always are ([pure-functions.md](./pure-functions.md),
"Declaration"). So a read of an open getter, an `==` and a `hashCode`
change nothing the verifier knew.

A read of an open field is the exception. A subclass may override a
field with a `mutating` getter, and the verifier reads the field as
read-only all the same. A proof that rests on that does not hold for
such a subclass ([verifier.md](./verifier.md), "A verified package").

These lists are where an audit starts, not its result. Lowering reads
about sixty members of the `WasmModule` that RTA fills in, and each one
whose answer depends on classes or shapes a client can add has to
become an open operation, or be shown not to matter, before the library
compile relies on it. One candidate not yet checked: anything lowering
decides from a class never being constructed in the program, such as a
type test it folds to false.

An ordinary build asks the same `LoweringContext` query and emits the
answer as it does now. A **resolution check** keeps the two forms
equal: in check mode a compile lowers each body with the operations
open, resolves each operation with the compile's own answer, and
compares the result with the body as the ordinary build lowers it,
instruction for instruction. The self-compile and the execution tests
run in check mode, as template ZIR's `ZENA_TEMPLATE_CHECK=1` does. So
what the verifier proves and what a program runs differ only in these
operations, and each resolution is compared with the lowering that
runs on every build of the compiler.

The operations land one question at a time, each with its resolution,
its meaning in `ir.md`, its check, and the verifier's support for it.

### Clauses without a body

A call operation means the clauses of the declaration it names, and
some declarations have no body for those clauses to be lowered in: an
interface method, an abstract method and a `declare function`. With
the call operation, lowering adds:

- **For a declaration without a body**, once its clauses are allowed
  (#929), a body made only of them: the entry parameters, the
  `requires` checks, and a return block whose parameters are the
  results, with the `ensures` checks. It is recorded in
  `IrSources.clauses` like any function's, and handed to the verifier
  but never emitted.
- **For an override**, the clauses it inherits, lowered in its body
  with its own and recorded the same way, so that the body is verified
  against both ([verifier.md](./verifier.md), "Overrides").

The parser and checker side of #929 is the verifier's work; the
lowering side comes with the call operation.

### Stand-in type arguments

Template ZIR groups a generic method's specializations by how each type
argument is represented, its **pin** (`pinOf`, `ir/template.zena`): any
class (`C`), any interface (`I`), a reference type of one structure
(`R`, a record, tuple or union shape), or an exact type (`i32`, `f64`,
`String`, and the other primitives). The members of a family lower to
one template, up to their type arguments' entries in the type table and
template ZIR's recorded decisions, which here are open operations.

The library compile specializes each type parameter of the public API
with a **stand-in**: a class that exists only in this compile and that
no code can construct, for the pin `C`, and an interface for the pin
`I`. A stand-in satisfies its parameter's bound: it extends the bound's
class and implements its interfaces, with every member known only by
its declaration. Because the stand-in is open and every operation on a
value of type `T` is an open operation, nothing in the body depends on
what the stand-in is, and a proof of `Box<C>.get` holds for every class
argument.

Exact and structural pins are proved for the instantiations the
package's own code makes. A client that instantiates a generic at
another primitive type or record shape proves that body in its own
build, and the report names the instantiation, as
[verifier.md](./verifier.md) ("Generic code") already describes.

A nullable class argument is one of those. `pinOf` gives `Foo | null` a
pin of its own, the reference type it lowers to, so the stand-in for
"any class" does not cover it, and `Box<Foo | null>.get` is proved in
the program that uses it. A pin for "any nullable class", with a
stand-in of its own, would cover it.

A stand-in is a real class, so RTA, layout and lowering run on it as on
any other. It takes the place of the symbolic type table in
[template-zir.md](./template-zir.md) ("Templates without
representatives"): lowering always runs on a whole compile, here one
rooted at the package's public API.

### Soundness

A proof of a body in the library compile holds in a program `P` when
`P`'s lowering of the same function differs from it only by resolving
its open operations and by replacing stand-ins with `P`'s type
arguments of the same pin.

- **Resolving open operations**: the resolution check compares the two
  for every function it runs on.
- **Replacing a stand-in**: lowering treats a stand-in as any class of
  its pin, and template ZIR's check mode shows, for the methods of
  generic classes, that the members of a family lower alike up to the
  recorded decisions, which here are open operations. That is evidence
  across the members a program has, not a comparison with the
  stand-in's body in another compile. Generic functions and generic
  methods, which template ZIR does not cover, need the same check
  before their proofs rely on a stand-in.

## Reachability summaries

The per-library work of RTA that every compile can reuse is a summary
of each body: what the body does that RTA acts on, with its types left
unresolved. That is the calls it makes, the classes it constructs, the
interface and virtual dispatches, the type tests and casts, the
equality uses, and the string literals. A summary depends only on the
library's syntax tree and its check result. A compile replays a body's
summary under each specialization it reaches the body with, instead of
walking the syntax tree again.

What RTA computes from summaries depends on its roots, and that result
is the compile's own. An RTA result from the library's public API
cannot stand in for a program's, since it keeps everything the API can
reach and the program usually reaches much less. The summaries are
what every compile shares: an ordinary build rooted at `main`, the
library compile rooted at the public API, and, once there is one, a
cache that keeps them between compiles.

[template-zir.md](./template-zir.md) ("Discovery summaries") has the
design: extraction on a body's first walk, replay that resolves each
entry's types once per specialization, a check mode
(`ZENA_DISCOVERY_CHECK=1`) that compares replay with a fresh walk, and
byte-identical modules as the gate. #1312 built the first half: a
body's first walk collects the nodes the walk acts on, and later walks
visit only those. The substitution-free entries, the memoized
resolution and the check mode are left.

What summaries save is bounded by the walking. Resolving types under
each specialization, registering specializations, and building vtables
and layout depend on the program and stay in each compile. A cache adds
the first walk of every library a compile does not change, the
standard library included. It needs the cache design that #595 is also
waiting on: what an entry holds, what keys it, and what invalidates it.

## A verified package

What a verified mark states (which clauses are proved, relative to what,
and what it leaves to each client) is the verifier's to define, in
[verifier.md](./verifier.md). What the library compile gives that
statement:

- the functions it covers, those the public API reaches;
- the type arguments it covers: every class and interface argument of
  the public generics, and the instantiations the package's own code
  makes;
- what it depends on besides the package's source: the compiler's
  version, the target, and the versions of the dependencies whose
  declarations the proofs read. A proof that relies across a package
  boundary only on declarations (clauses and `readonly`), never on a
  dependency's body, survives a release of the dependency that changes
  no declaration.

A registry can check a mark by running the same command, with the same
compiler and dependencies, on the published archive. How it records the
result is for [package-manager.md](./package-manager.md).

## Order of work

Two tracks that do not depend on each other:

1. **Proofs.**
   1. RTA from a set of roots: a package's public API, or every
      function of named libraries.
   2. Open operations, one question at a time, each with its
      resolution, check and meaning, in the order the verifier needs
      them. Member reads and writes come first, since `deposit` needs
      them; then calls, for their write bound, with the clauses of
      declarations without a body and inherited clauses (after #929).
   3. Stand-in type arguments, and the template check extended to
      generic functions.
2. **Reachability.**
   1. Summaries as [template-zir.md](./template-zir.md) designs them,
      gated on byte-identical modules, measured on an idle machine.
   2. A per-library cache of summaries, after the cache design.

After the first two steps of the proof track, a package's non-generic
code can be proved once for every program.

## Alternatives considered

**Lowering a library without a program** (#595 with symbolic types).
Lowering would run before RTA, with each type argument and module
entity named symbolically. It serves a per-library cache of lowered
code and parallel lowering as well, but it needs symbolic type tables,
functions named by declaration, and RTA reading ZIR, which together
are much larger than a library compile. A proof does not need any of
them: a stand-in gives the same independence from type arguments, and
open operations the same independence from the program. Rejected for
proofs; it stays the design for a lowered-code cache if one is wanted.

**Proofs per program only.** Each program proves the functions it
uses, every time it is built. Simple, and what the verifier does
today, but no package can be marked as verified, and every client
proves the same library again.

**The verifier reading closed-world decisions from source nodes.**
`IrSources.nodes` says that a field read came from `a.balance` on an
open class, so the verifier could treat it as a possible accessor call
without any change to lowering. Every decision would then be recognized
by the shape of its instructions, and a shape the verifier missed
would make a proof that holds for one program only, silently. Rejected
for the same reason the verifier reads recorded clause checks instead
of recognizing them.

**Resolving open operations in every build.** Every compile would
lower with the operations open and resolve them in a pass afterwards,
so the test suite would run the open form directly. It costs a pass
over every body in every build; the resolution check gives the same
guarantee on the compiler's own builds.

## Open questions

- **Nullable class arguments.** A pin for "any nullable class", with a
  stand-in, would let `Box<Foo | null>` be proved once
  ([Stand-in type arguments](#stand-in-type-arguments)).
- **Ownership kinds.** A specialization is keyed by ownership as well
  as representation (`Own<R>`, `Borrow<R>`, `Unmanaged<R>`,
  `Scoped<T>`; generic-specialization-strategy.md). A resource-typed
  parameter needs a stand-in per kind.
- **Targets.** A virtual library resolves to a different file on each
  target, so a package is verified for a target. Which targets
  `zena verify` checks by default is open.
- **F-bounded parameters.** A stand-in for `T extends Comparable<T>`
  has to implement `Comparable` of itself.
- **Host functions.** An `@external` function's body is the host's, so
  the verifier knows it only by its declaration. A verified mark has to
  say what it assumed of the host.
