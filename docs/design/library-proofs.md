# Library proofs

Status: **Partly built.** A package is checked on each of its targets
(`Compiler.checkPackage`), and reachability starts from its public API
(`LibraryRoots`, `CompileSession.compilePackageForVerification`). Of
the open operations, member reads and writes (`IrSources.members`),
calls of class methods, `hashCode` among them (`IrSources.calls`),
`==` on class values (`IrSources.equalities`) and type tests against
an interface (`IrSources.typeTests`) are recorded. A record's field
read and a call through an interface lower alike in every program,
and are recorded so the verifier knows the field and the member
(`IrSources.recordReads`, `IrSources.interfaceCalls`). An override
checks the clauses it takes on, and a non-generic method without a body
arrives as a body made only of its clauses
([Clauses without a body](#clauses-without-a-body)). Stand-in type
arguments are built for a parameter with no bound or bound by an open
class: the public API's generic functions and classes are lowered at
them, with `==`, type tests against an interface, the bound's members,
and `hash` and string conversion through a bound that declares them
recorded on the stand-in. A body that does any other operation on a
value of its type parameter is not handed to the verifier. Template
ZIR's check covers generic functions as well as the methods of generic
classes ([Soundness](#soundness)). Interface stand-ins and generic
methods are not built. Of reachability summaries, the part #1312 made
is built.

A package's author should be able to run `zena check --verify` once and have
its proofs hold in every program that uses the package, so that the
package manager can mark a package as verified. This document describes
the compile that makes such proofs possible: which functions it
lowers, how its ZIR marks what depends on the program, and how generic
code is proved for every type argument. It also describes the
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

`zena check --verify` compiles a library as it compiles a program, with three
differences:

- RTA starts from the library's public API instead of from `main`
  ([Roots](#roots)).
- Where lowering decides something from classes a client could add, it
  records the decision as an open operation
  ([Open operations](#open-operations)).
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

The library compile takes its roots from what `zena check --verify` was asked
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
- **Named libraries** (`zena check --verify <paths>`): every function and class
  of those libraries, reached or not, as [verifier.md](./verifier.md)
  ("Builds") describes for an author's own checks.

For a root class, every member a client can call is a root: its public
methods, accessors and constructors. A member with no body, an
abstract or `declare` method, has nothing to prove. A case class, and
a class that declares no constructor, has one the compiler makes, and
its body is handed to the verifier like a written one's
([ir.md](./ir.md) §4.2): it can call a superclass constructor whose
`requires` may fail there.

Some declarations with source bodies are not lowered yet, and a
compile's caller reports them as not verified (it gets each target's
`LibraryCheck`, whose program holds every declaration):

- a generic function or class with a parameter that has no stand-in
  yet, a generic method, and a generic body that does an operation on
  its type parameter that is not recorded yet
  ([Stand-in type arguments](#stand-in-type-arguments));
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
- it is declared in this package, no code outside the package can
  name it (no library of the public API declares or re-exports it),
  and every class of the package that extends it is closed too. With
  `class Base` kept private and `export class Derived extends Base`, a
  client's subclass of `Derived` is a `Base`, so `Base` is open.

Every other class is **open**, whichever package declares it. A
function here that takes a `Box<i32>` reads members of a standard
library class that a program can extend and pass in. A class of a
dependency is open unless it cannot be extended at all: one that the
dependency's public API does not name appears only in the dependency's
own code, which is proved with that package.

For named libraries (`zena check --verify <paths>`), the compile's own
libraries are the named ones. A class one of them declares and does not
export is closed; a class of any other library is open unless it cannot
be extended.

`OpenWorld` (`codegen/open-world.zena`) answers these questions for
lowering.

Mixins and interfaces follow the same rule. An exported mixin is open:
a program applies it to its own class, which can override the mixin's
methods, so `this` in the mixin's body is any host. An exported
interface is open, since an interface cannot be `final` or `sealed`. An
interface that no code outside the package can name is closed when
every class that implements it is in this compile: no open interface
extends it, and no open class implements it
(`OpenWorld.isOpenInterface`).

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

In the library compile, lowering answers each question from the
compile's classes, as it does in any build. Where the answer concerns
an open class, an open member, an open interface or a type parameter,
it also records the operation in `IrSources`: the values the operation
reads and makes, and the instructions lowering made for it. A program
with another subclass can make other instructions there, and lowers
the rest of the body the same way, except for the numbers it gives its
string literals: a literal is a constant, its number in the module's
pool, passed to `get_string_literal`, and each program numbers its own
literals. So the verifier reads a recorded operation by its meaning,
below, a string literal by its text, and every other instruction as
it is.

| open operation                                                                         | recorded as                              | what the verifier takes it to mean                                                                        |
| -------------------------------------------------------------------------------------- | ---------------------------------------- | --------------------------------------------------------------------------------------------------------- |
| read or write an open member of a value of an open class                               | `IrMemberSite`                           | the field, or a call of an accessor a subclass declares, known by the member's declaration                |
| call an open method of a value of an open class, or a method through an open interface | `IrCallSite`; `IrInterfaceCallSite`      | a call known by the clauses and the write bound (`readonly`) of the declaration the call names            |
| `==` or `hashCode` on a value of an open class or of type `T`                          | `IrEqualitySite`, `IrCallSite`           | a call of the `operator ==` or `hashCode` of the value's class, or identity when that class declares none |
| `is` and `as` against an interface, or `is` against a class involving `T`              | `IrTypeTestSite`                         | a test of the value's class                                                                               |
| read a field of a record through a wider record type                                   | `IrRecordReadSite`, though lowered alike | the field's value                                                                                         |
| a template literal on a value of type `T`                                              | `IrCallSite` of the bound's `:toString`  | as its declaration says                                                                                   |
| `match`, or `as` against a class, on a value of type `T`                               | not yet                                  | nothing known                                                                                             |

Each operation's meaning is written once, in [ir.md](./ir.md), when it
is built, with the ways a program can lower it; the verifier's reading
has to hold for each of them.

Take `deposit` from [Background](#background). Its
`a.balance = a.balance + amount` is recorded as two member sites: a
read, whose result is the balance, and a write, whose value is the sum.
In this compile the read is a `struct_get`; in a program with the
fee-keeping subclass it is a call through the vtable, and only the
instructions inside the site differ. A compound assignment,
`a.balance += amount`, is a read site, the addition, then a write site.

A proof that reads the records holds in every program when two things
are true:

- every decision lowering makes from the program's classes is made
  inside a recorded operation's instructions. That is what the audit
  below establishes;
- a recorded operation's instructions read only values made before
  them, the receiver and a written value, and only the operation's
  result is read after them. So the verifier can set the instructions
  aside and take the result from the operation's meaning.

`verification-lowering_test.zena` checks both for member sites. It
compiles a package with and without a subclass that overrides a
member, and compares the two bodies of each function outside the
recorded instructions, instruction for instruction.

Recording changes no instruction, so ordinary builds are unchanged.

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
whose answer depends on classes or shapes a client can add has to be
recorded, or be shown not to matter, before the library compile relies
on it. For member reads and writes the audit found:

- A read of a class member goes through `#readClassMember`: a plain
  read, an optional chain, a call of a field that holds a function,
  `??=`, and a pattern's property, as in `case Account {balance}` and
  `let {balance} = account`. A write goes through `#lowerMemberWriteOn`
  and its field, setter and dispatching forms, from `=`, a compound
  assignment and `??=`. Each records the access. A `super` access, an
  extension class's member and a static member are resolved without
  the program's subclasses.
- A read that moves an owner field out (ownership.md, "Affine fields")
  also leaves null in the field, inside the read's instructions. A
  subclass's getter would leave the field as it is. A proof that reads
  such a site as a plain read is not yet sound.

For calls:

- A method call, `a.f(x)`, goes through `#lowerMethodCallOn`, a
  class's operator (`a + b`, `compareTo`, `-a`) through
  `LoweringContext.operatorMemberOn`, a template's `:toString` of a
  class value through `convertClassToString`, and the `dispose` that
  releases a resource through `emitDispose`. Each records the call,
  unless the receiver's class is known exactly, as for the value of a
  `new`. A `super` call and a static call never dispatch.
- An `await` calls the future's `subscribe` through the vtable when a
  subclass in the compile overrides it. The call is made for the
  scheduler and does not make the value the `await` yields, so it is
  not recorded.
- The `hash` of a class value calls its `hashCode` through
  `hashClassValue`, and is recorded as a call.
- `==` between class values, and the `eq` intrinsic, go through
  `lowerClassEquality`, which records an `IrEqualitySite`: identity
  when no class in the compile declares `operator ==`, else the null
  tests and a call of the operator, through the vtable or after a test
  for the subclass that declares it. The call is part of that record.
- `==` and `hash` of a record or tuple whose fields hold class values
  compare and hash those fields in functions the compiler writes
  (`$valueEq` and its hash), whose bodies the verifier does not
  receive. The record's body calls them, and the verifier knows such a
  call only as a call it has no body or clauses for.
- A call through an interface dispatches in every program, so its
  instructions do not depend on the program: an interface method call,
  an accessor read or write through an interface, and the iteration
  protocol's `:iterator` and `next`, which a `for` loop calls on the
  value packed as `Iterable`. Each is recorded all the same, in every
  compile for the verifier (`IrSources.interfaceCalls`), with the
  member's declaration, so that the verifier can read its clauses.

For type tests against an interface:

- `x is I` asks whether the value's class implements `I`. Lowering
  reads it from the class's type info, at the slot this compile gave
  `I`, when some class in the compile implements `I`, and otherwise
  tests only whether the value is an `I` fat pointer already
  (`LoweringContext.typeTestHasSlot`). Four places choose: `is`
  (`#isTestOf`), `as` (`lowerAs`), a `case I` pattern
  (`lowerNamedTypeTest`), and a narrowed read or binding at `I`
  (`typeTestPackForSlot`). Each records an `IrTypeTestSite` around the
  choice and both forms.
- A type test against a class is a `ref.test` of the class's struct,
  which no class a client adds can change.

For records:

- A field read through a record type, `entry.amount` on an
  `{amount: i32}`, goes through that type's dispatch in every program:
  the value as the type's fat pointer, and a call of the getter its
  vtable holds for the field (`recordDispatchRead`). The dispatch is
  found by the type's own shape (`findRecordDispatch`), not by the
  shapes that reach it, and the value of a wider record is packed into
  it where it is passed. So the read lowers alike whichever shapes a
  program passes; the test that compares a body across programs passes
  it a record of a third shape. Each read is recorded all the same
  (`IrSources.recordReads`), in every compile for the verifier, so
  that the verifier knows which field the dispatch reads.

Not checked yet: anything else lowering decides from a class never
being constructed in the program.

The operations land one question at a time, each with its record, its
meaning in `ir.md`, a test that compares a body across programs, and
the verifier's support for it.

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
  but never emitted. Built for the methods of non-generic interfaces
  and classes, as `WasmFunction.isClauseOnly` functions
  ([ir.md](./ir.md) §4.2). A generic declaration waits, and so does an
  abstract method that takes on an interface's clauses, whose `this`
  would be its receiver packed as the interface, which an abstract
  class never is.
- **For an override**, the clauses it inherits, lowered in its body
  with its own and recorded the same way, so that the body is verified
  against both ([verifier.md](./verifier.md), "Overrides"). Built, in
  every build (contracts.md, "Methods without a body").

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

**Declaring one.** Reachability declares the stand-ins before it
registers the program's classes (`ReachabilityAnalysis.#declareStandIns`),
one for each type parameter of a generic class or function of the
compile's own libraries. A stand-in is an abstract class named
`T$standIn`, whose declaration the compile writes: an empty
`ClassDeclaration` with ids from a range of its own, registered with
the generic's library like that library's classes, though the library
does not declare it, so `OpenWorld` counts it open. It extends its
parameter's class bound, with the generic's parameters replaced by
their stand-ins, so `T extends Node<T>` gets one that extends
`Node<T$standIn>`. A parameter bound by a closed class gets none, since
every class a client can pass is one the compile has; one bound by an
interface waits for interface stand-ins. A generic with a parameter
that has none is not rooted. The public API's generic functions and
classes are rooted at their stand-ins (`#rootGenericFunction`,
`#rootClass`), and `WasmModule.standIns` lists them for lowering.
Generic methods are not rooted yet.

**The operations on `T`.** A stand-in is an open class with no members
of its own, so lowering records most operations on a value of type `T`
as the open operations above: `==` as an `IrEqualitySite` of the
stand-in, a type test or cast against an interface as an
`IrTypeTestSite`, a method or accessor of the bound as an `IrCallSite`
or `IrMemberSite`, and `hash` and string conversion as calls of the
bound's `hashCode` and `:toString`.

A test of a class's value against a class, `value is Shape` for a
`value` of type `T`, or `shape is T`, is an `IrTypeTestSite` too
(`LoweringContext.standInClassTest`), and so is the test of a class
pattern in a let-condition on a value of type `T`,
`if (let Shape {sides} = value)`, or against a class that names a
stand-in. It is one `ref.test` at the stand-in and at every class a
program passes, and the record keeps a proof from resting on that: a
program knows the class it passes, so its lowering may come to answer
the test without one. The verifier reads the answer as not known, so
`first` below is proved for every class and `second` for none:

```zena
function first<T>(value: T, n: i32): i32 ensures (result == n) {
  if (value is Shape) {
    return n;
  }
  return n;
}

function second<T>(value: T): i32 ensures (result == 0) {
  return if (value is Shape) 1 else 0;
}
```

A cast of a class's value to a class, `value as Shape`, is recorded
the same way when it is a `ref.cast` at the stand-in. A program lowers
it to the same `ref.cast`, or to nothing when the class it passes is a
`Shape`, and the verifier reads it as the value or a trap, which holds
of both. When it is no instruction at the stand-in, because the bound
is `Shape` or a subclass of it (`T extends Shape`), every class a
program passes is a `Shape` too, the cast is no instruction there
either, and it is not recorded.

The rest are decided by the class a program passes, and are not
recorded yet:

- a type test, cast or pattern where the value or the type tested is
  not a class with a struct of its own (a union, a record, a tuple, a
  `String`, an extension class);
- `match` on `T`;
- a literal pattern on a value of type `T`, `if (let 'zero' = value)`,
  which compares strings in a program that passes `String`;
- `hash` where the bound declares no `hashCode`, which lowers only for
  a class that has one, and string conversion where it declares no
  `:toString`, which for a class without one is the class's name;
- the constructs template mode abandons for the same reason
  (`FunctionLowerer.#typeArgumentDependence`).

A body lowered at a stand-in that reaches one of these is not handed to
the verifier (`StandInAbandon`), so it waits for the operation's
record, as every generic body did before stand-ins. Its clauses are
reported as not verified, as those of any function with no body in
the compile are (`clausesWithoutBody`), and the verifier is told what
the body does that kept it out (`LoweredBodySink.leftOut`, kept in
`Verifier.leftOutBodies`).

### Soundness

A proof of a body in the library compile holds in a program `P` when
`P`'s lowering of the same function differs from it only inside its
recorded open operations and by replacing stand-ins with `P`'s type
arguments of the same pin.

- **Open operations**: the verifier reads each by a meaning that holds
  for every way a program can lower it. That bodies differ only inside
  the operations rests on the audit, and a test compares a body across
  two programs for each kind of operation. No check runs on every
  build ([Alternatives considered](#alternatives-considered) has one
  that would).
- **Replacing a stand-in**: lowering treats a stand-in as any class of
  its pin, and template ZIR's check mode shows, for the methods of
  generic classes and for generic functions, that the members of a
  family lower alike up to the recorded decisions, which here are open
  operations. That is evidence across the members a program has, not
  a comparison with the stand-in's body in another compile. Check mode
  runs in the self-hosted build and in the portable execution tests,
  and `template_test.zena` has generic functions at four classes doing
  the operations a stand-in records: `==`, `hash` and the bound's
  members. A body template mode gives up on (a type test or a template
  literal on `T`, among others; template-zir.md, "The gate") has no
  such evidence. At a stand-in those are recorded or left out, so a
  proof does not rest on them. For a test against a class,
  `verification-lowering_test.zena` compares the stand-in's body with
  a program's at a subclass of the class tested and at a class that is
  not one. Generic methods are not covered yet.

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

### Published proof records

A verifying run (`zena check --verify`) writes proved verdicts to a
proof record committed beside the lockfile and shipped with a release
([checks-and-proofs.md](./checks-and-proofs.md#packages)).

- **Lookup key versus metadata.** Unlike the local compile cache
  (which keys on ZIR and compiler version), a published proof record
  keys each verdict on **source and semantic hashes** of the function
  and the contracts or bodies the proof depended on, and stores the
  compiler version and solver limit as **metadata**. For an opaque
  callee in another package, the hash includes only its signature and
  contract clauses; for a `@transparent` callee (whose body is a single
  `return <expr>;` expression, rendered in API docs and IDE hover as a
  synthesized `spec ensures (result == (<expr>))` clause) or any callee
  whose body was unfolded (`bodiesRead`), the hash includes the callee's
  full normalized body so editing that body invalidates downstream proof
  records. Upgrading the Zena compiler therefore does not invalidate
  dependency proof records or force consumers to re-run the solver
  across their dependencies.
- **Trust and replay.** A consumer's build trusts shipped proof
  records for a dependency's `spec` clauses without re-running the
  solver. By default, a build does not strip run-time checks based on
  a dependency's recorded proof alone; diagnostics can report when
  unverified dependency contracts leave checks that verifying them
  could remove. Running `zena check --verify --replay` (or
  `zena build --verify --replay`) ignores recorded proofs and re-runs
  the solver to confirm them.

## Order of work

Two tracks that do not depend on each other:

1. **Proofs.**
   1. RTA from a set of roots: a package's public API, or every
      function of named libraries.
   2. Open operations, one question at a time, each with its record,
      meaning and test, in the order the verifier needs them. Member
      reads and writes come first, since `deposit` needs them (built);
      then calls, for their write bound, with the clauses of
      declarations without a body and inherited clauses (after #929).
   3. Stand-in type arguments (class stand-ins built), the template
      check extended to generic functions (built), the remaining
      operations on `T` recorded, interface stand-ins, and generic
      methods.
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

**Open operations as instructions.** In the library compile, lowering
would emit a new instruction for each open operation, and a resolver
would turn it into the instructions an ordinary build makes. A check
mode would lower each body both ways and compare them on every build
of the compiler, as template ZIR's `ZENA_TEMPLATE_CHECK=1` does, so
nothing would rest on an audit. It needs an instruction and a resolver
for each question, and a second lowering of every body in check mode.
A record around the instructions lowering already makes gives the
verifier the same information and changes no build. If the audit
misses decisions, a check can still be added: lower each body of the
library compile once more with every recorded operation made in its
dispatching form, and compare the two outside the records, as the test
does.

**Resolving open operations in every build.** With open operations as
instructions, every compile would lower with them and resolve them in
a pass afterwards, so the test suite would run the open form directly.
It costs a pass over every body in every build.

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
  `zena check --verify` checks by default is open.
- **F-bounded parameters.** A stand-in for `T extends Comparable<T>`
  has to implement `Comparable` of itself. One bound by a class,
  `T extends Node<T>`, extends `Node` of itself, which is built.
- **Host functions.** An `@external` function's body is the host's, so
  the verifier knows it only by its declaration. A verified mark has to
  say what it assumed of the host.
