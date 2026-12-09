# Class invariants

Status: **Proposed.** Nothing here is built. The first step, invariants
over state that cannot change, is designed in full. Invariants over
state that can change are listed under [Later steps](#later-steps) with
the questions they raise, and are not designed.

## Overview

A class often has a condition that is true of every one of its
objects. A grid keeps its cells in one array:

```zena
final class Grid {
  rows: i32;
  columns: i32;
  #cells: FixedArray<i32>;

  new(rows: i32, columns: i32)
    requires (rows >= 0 && rows < 1000 && columns >= 0 && columns < 1000)
    : rows = rows, columns = columns, #cells = new FixedArray<i32>(rows * columns, 0);

  at(row: i32, column: i32): i32
    requires (0 <= row && row < this.rows && 0 <= column && column < this.columns)
  {
    return this.#cells[row * this.columns + column];
  }
}
```

The read in `at` is in bounds because the array has `rows * columns`
elements. The author knows that from the constructor. Nothing in the
program says it, so the static verifier
([verifier.md](./verifier.md)) cannot use it: when it reads the body
of `at`, it has `this` and no record of how `this` was made.

Contracts ([contracts.md](./contracts.md)) give two places to write the
condition today:

- **An `ensures` clause on the constructor**,
  `ensures (this.#cells.length == rows * columns)`. The verifier then
  knows the condition in a function that calls `new Grid(3, 4)`, of
  the object that call returns. It does not know it in the body of
  `at`, or in a function that is handed a `Grid`.
- **A `requires` clause on each method**,
  `requires (this.#cells.length == this.rows * this.columns)`. Every
  method repeats the condition, every call evaluates it when the
  program runs, and the verifier asks about it at every call, in
  functions that cannot name the private field.

A class invariant is the condition written once, on the class:

```zena
final class Grid {
  rows: i32;
  columns: i32;
  #cells: FixedArray<i32>;

  invariant (this.rows >= 0 && this.columns >= 0);
  invariant (this.#cells.length == this.rows * this.columns);

  ...
}
```

It means: the condition holds of every `Grid`, from the moment its
fields are set for as long as the object lives. Each constructor has
to make it true. The verifier takes it as true of every `Grid` it
meets anywhere else, the `this` of `at` included.

This document designs invariants whose condition reads only state that
cannot change: fields declared without `var`, the lengths of the
arrays such fields hold, and immutable values. `Grid`'s two invariants
are of this kind. Such a condition, once true of an object, cannot
become false. Three things follow:

- the condition is evaluated once per object, when the object is
  made;
- no method can make it false, so no method has to be proved to keep
  it;
- code outside the class cannot make it false either, so it holds
  wherever the object is passed.

An invariant such as "the count is at most the capacity", over a field
that methods assign, has none of the three. [Later steps](#later-steps)
lists what it needs.

## Terms

- **Clause**: a condition written with `requires`, `ensures` or
  `invariant` (contracts.md). Today `invariant` is a clause on a loop.
  This design adds a second use: an `invariant` declared in a class.
- **Class invariant**: a clause declared as a member of a class, whose
  condition holds of every object of the class and of its subclasses.
- **To establish an invariant**: to make its condition true of a new
  object. Constructors do this.
- **Marker**: the word in front of a clause that says how it is
  enforced (contracts.md, "Kinds of clause"). An unmarked clause is
  evaluated when the program runs, in every build. A `debug` clause is
  evaluated in test and debug builds only. A `static` clause is never
  evaluated and has to be proved.
- **The verifier**: the static verifier of verifier.md, which
  `zena verify` runs. It reads ZIR, the compiler's intermediate form
  of each function, and for each clause either proves it or finds
  values for which it is false.
- **Obligation**: a condition the verifier has to prove.
  **Assumption**: a condition it takes as true while proving another.
- **A class that cannot be extended**: a `final` class or a case
  class (`class Point(x: f64, y: f64)`).

## Where a condition is written

`rows >= 0` can be written in three places on `Grid`, and each says
something different:

| Written as                                    | Says                             | Made true by        | Known to the verifier in           |
| --------------------------------------------- | -------------------------------- | ------------------- | ---------------------------------- |
| `requires (rows >= 0)` on the constructor     | the argument of this call is…    | the caller of `new` | the constructor                    |
| `ensures (this.rows >= 0)` on the constructor | the object this call returns is… | the constructor     | the function that called `new`     |
| `invariant (this.rows >= 0);`                 | every `Grid` is…                 | every constructor   | every function that holds a `Grid` |

So:

- A limit on what a caller may pass is a `requires`.
- A condition on the object's own fields that cannot change, which the
  class's methods or its users depend on, is an `invariant`.
- A condition that relates the object to the arguments of one call
  (`this.rows == rows`), or that reads a `var` field, is an `ensures`
  on the constructor. Neither can be an invariant: the arguments do
  not exist outside the call, and a `var` field changes.

`ensures (this.rows >= 0)` on a constructor is allowed, and since
`rows` cannot change it stays true of that object. The verifier still
knows it only in the function that called `new`. The reason is how the
verifier works: it proves one function at a time, and what it knows of
the rest of the program while it reads a function is what declarations
say. In the body of `at` it has a `Grid` and the declarations of
`Grid`. An `ensures` belongs to one constructor and says nothing about
objects another constructor made. An invariant is the declaration that
speaks for all of them.

Proving `this.rows >= 0` at the constructor costs the verifier nothing:
the `requires` says `rows >= 0` and the initializer list says
`rows = rows`. Stating it is the part that is left to the author, and
[Invariants inferred from constructors](#invariants-inferred-from-constructors)
says why it is not derived.

`Grid` states `rows >= 0` twice, once as a `requires` and once in an
invariant. The two are different promises, by the caller and by the
class, and for a constructor that hands its arguments to fields
unchanged they have the same text.
[Open questions](#open-questions) has this.

## Syntax

An invariant is a member of a class: the word `invariant`, a condition
in parentheses, and a semicolon.

```zena
final class Interval {
  lo: i32;
  hi: i32;

  /** The interval is not reversed. */
  invariant (this.lo <= this.hi);

  new(this.lo, this.hi) requires (lo <= hi);
}
```

- A class may have any number of invariants, anywhere among its
  members. Each can have a doc comment.
- The condition is an expression of type `boolean`. It names the
  object as `this`, as a clause on a method does, and can read private
  members.
- A marker goes in front: `debug invariant (…);`,
  `static invariant (…);`.
- A case class declares its invariants in its body:
  `class Interval(lo: i32, hi: i32) { invariant (this.lo <= this.hi); }`.

`invariant` stays a contextual keyword. In a class body, `invariant`
followed by a parenthesized expression and then `;` is an invariant.
A method named `invariant` never has that form: after its parameters
comes a return type, a clause or a body, and a method with no body
starts with `abstract` or `declare`.

In `static invariant (…);` the word `static` is the clause's marker.
Elsewhere in a class body `static` makes a member belong to the class
and not to its objects. An invariant is always about an object, so
`static` in front of one has no second reading, and the parser tells
it from a static method by the `;` after the parentheses.

The formatter keeps an invariant on one line when it fits, and
otherwise breaks inside the parentheses.

## Conditions

A condition has to give one answer for the whole life of the object.
The checker enforces that where the invariant is declared.

```zena
final class Page {
  width: i32;
  margins: {left: i32, right: i32};
  #lines: FixedArray<i32>;
  var #cursor = 0;

  invariant (this.margins.left + this.margins.right < this.width);
  invariant (this.#lines.length > 0);

  // error: '#cursor' is a 'var' field, so the condition can change.
  invariant (this.#cursor < this.#lines.length);

  // error: an element of a FixedArray can be assigned.
  invariant (this.#lines[0] >= 0);

  ...
}
```

### What a condition may read

- **A field of `this`** that is declared without `var`, is not
  `abstract`, and cannot be replaced by an accessor in a subclass
  ([Fields a subclass can replace](#fields-a-subclass-can-replace)).
- **Of the value such a field holds**, by the field's type:
  - a primitive, a `String` or an enum: the value, and any method of
    it;
  - a record or a tuple: its fields and elements, each read by these
    rules for its own type;
  - a `FixedArray`: its `length`. An `ImmutableArray`: its `length`
    and its elements;
  - an object of a class: its fields, by the rule for a field of
    `this`;
  - any reference: whether it is `null`, and whether it is the same
    object as another (`===`).
- **A call of a pure function whose arguments are all primitives,
  strings, enums, or records and tuples of those.**
  [pure-functions.md](./pure-functions.md) calls a function pure when
  it changes nothing and reads nothing that can change, and the
  compiler works that out from the function's body.
  `invariant (isPowerOfTwo(this.capacity));` is such a call.

A condition may not:

- read a `var` field, an element of a `FixedArray`, any part of a
  `GrowableArray`, or a module variable that can be assigned;
- call a method or a getter of `this` or of any other object, or pass
  an object to a function. `==` between two objects is a call of
  `operator ==` and is not allowed, and neither is anything on a value
  whose type is a type parameter, beyond the tests of `null` and
  `===`;
- have an effect.

The limit on calls is narrower than "the call is pure". A function
that is handed an object reads the object's fields through whatever
accessors its class has, and the next section shows why that is not
safe. A method of `this` would also run on an object whose invariants
are still being evaluated. [Open questions](#open-questions) has the
wider rule that could replace this one.

A condition can throw or trap: an `ImmutableArray` read out of range,
a division by zero. [Run-time checks](#run-time-checks) and
[Obligations](#obligations) say what happens then.

### Fields a subclass can replace

In Zena a subclass can override a field with a getter. A read of a
public field is therefore a call that reaches whichever getter the
object's class has ([classes.md](./classes.md), "Overriding Fields
with Accessors"). The getter can return a different value at each
call:

```zena
class Shape {
  sides: i32;
  new(this.sides);
}

class Wobbly extends Shape {
  var #now = 3;
  new() : super(3);

  sides: i32 {
    get {
      return this.#now;
    }
  }

  shrink(): void {
    this.#now = 1;
  }
}
```

An invariant `this.sides >= 3` on `Shape` would hold of a `Wobbly`
when it is made and be false after `shrink()`. So a condition may read
a field only when no subclass can do this:

- the field is private (`#cells`): a subclass cannot name it; or
- the class that declares it cannot be extended; or
- the field is declared `final`. Today a subclass can still override
  a `final` field's accessors (#1409), so this case waits for that to
  be fixed.

The error on `Shape` names the three ways out:

```
shape.zena:4:14: A subclass can replace 'sides' with a getter, so an
  invariant cannot read it. Make the field private or 'final', or the
  class 'final'.
```

The rule applies to every field on a path. `this.origin.x` needs
`origin` to pass it in the class of `this`, and `x` to pass it in the
class of `origin`.

[refinement-types.md](./refinement-types.md) lets the predicate of a
refinement of a class read "fields declared immutable", and has the
hazard above without this rule. The two features should share one
rule and one implementation in the checker
([Open questions](#open-questions)).

## Run-time checks

An unmarked invariant is evaluated once for each object, during
construction, at the point where the object's fields have all been set
and no constructor body has run. This section calls that point _the
check point_.

Zena computes the value of every field of a new object, the fields of
its class and of each superclass, before the body of any of their
constructors runs: the initializer lists run first, the subclass's and
then, through `super(…)`, each superclass's, and the object is made
with all the values at once (language-reference.md, "Initializer
Lists"). A field without `var` is never assigned after that. So at the
check point everything a condition can read has the value it will
always have. Evaluating the invariants there has two consequences:

- A constructor's body, and any method the body calls, runs after the
  object's unmarked invariants have been evaluated and found true.
  That includes a method a subclass overrides, called from a
  superclass's constructor body.
- No code holds an object whose unmarked invariants have not been
  evaluated.

When a condition is false, the `new` expression throws a
`ContractError` whose message is the clause as written followed by
"does not hold": `invariant (this.lo <= this.hi) does not hold`. A
function's clause that is false throws that error with a message of
that form (contracts.md, "Running a clause"). When a condition throws
or traps, the `new` expression ends with that error.

A class's invariants are evaluated in the order they are declared, so
a later one may rely on an earlier one, as in
`invariant (this.#lines.length > 0);` followed by one that reads
element 0 of an `ImmutableArray`.

A `debug invariant` is evaluated at the check point in test and debug
builds, and other builds have no code for it. No build has code for a
`static invariant`.

The cost of an unmarked invariant is one evaluation of its condition
for each object made. Calls of the class's methods run no check for
it.

**Constructor `requires` clauses.** A constructor's `requires` clauses
run before its initializer list (contracts.md, "Preconditions"), so
they run before the check point. The usual pairing is a `requires` on
the constructor that implies the invariant, as in `Interval` above.
`new Interval(5, 2)` then fails with
`requires (lo <= hi) does not hold`, and the verifier reports the
call. Without the `requires`, the call fails with the invariant's
message, and the verifier reports the constructor.

## Inheritance

An object of a subclass is an object of its superclass, so the
superclass's invariants hold of it. A subclass may declare invariants
of its own, over its fields and the ones it inherits. No declaration
in a subclass removes or weakens an inherited invariant.

When an object is made, the invariants of its class and of every
superclass are evaluated at the check point, the topmost superclass's
first.

An invariant of a class `C` reads fields of `C` and of `C`'s
superclasses, since those are the fields `this` has in `C`. The
constructors of `C` compute `C`'s fields and pass arguments to
`super(…)`. A subclass of `C` can set none of them. So whether `C`'s
invariants hold of an object depends only on which constructor of `C`
ran and with what arguments, whatever the object's own class is.
[A package verified by itself](#a-package-verified-by-itself) uses
this.

A class's invariant may read a field that a mixin gave the class, by
the rules for any field of `this`.

A `sealed` class declares invariants like any class, and they hold of
every variant. A variant written inline, `case Circle(radius: f64)`,
has no body and so no invariants of its own. A variant with no fields
is one object, made once, and the invariants are evaluated when it is
made.

Interfaces and mixins do not declare invariants in this step. An
interface has no fields, so a condition has nothing it may read. A
mixin has fields, and an invariant of a mixin would be evaluated in
each class the mixin is applied to. That is left out until there is a
use for it.

## The verifier

### Obligations

Take `Interval` without the `requires` on its constructor. The
verifier reports, in the form it uses for a function's clause
(`packages/verifier/README.md`):

```
interval.zena:6:3: Interval: 'invariant (this.lo <= this.hi)' is not proved.
  It fails in the constructor for lo = 1, hi = 0.
```

The obligation in general: for each constructor of a class and each
invariant the class declares, the condition is true at the check
point, for all arguments. The verifier proves it with these
assumptions:

- the constructor's `requires` clauses, by the rule for any function's
  (verifier.md, "Assumptions": an unmarked or `static` one is assumed,
  a `debug` one is not);
- the invariants of the superclasses, by the rule under
  [Assumptions](#assumptions);
- the invariants declared earlier in the class.

A superclass constructor's `ensures` clauses are not among them. They
describe the object after that constructor's body, which runs after
the check point.

Every constructor has the obligation: each written one, named ones
included, the one a class gets when it declares none, and a case
class's.

A condition that throws or traps on some path is not proved on that
path: pure-functions.md treats a throw in a condition as the condition
not holding, and trapping arithmetic too.

What a result means depends on the marker, as for a function's clause
(verifier.md, "Builds"):

- An unmarked invariant that the verifier neither proves nor shows to
  be false is no fault, because every build evaluates it. One shown to
  be false for arguments that meet the `requires` clauses is a fault.
- A `debug` invariant is no fault when it is neither proved nor shown
  to be false, because the builds that test the program evaluate it.
- A `static` invariant that is not proved at every constructor of its
  class is an error.

### Assumptions

In the body of `at`, the verifier reads `this.#cells`. `this` is a
`Grid` that some constructor made earlier, so the verifier assumes
`Grid`'s invariants of it, and with them proves that the index is in
bounds.

In general, the verifier assumes a class's invariants of an object
when the function it is reading received the object: as `this`, as a
parameter, from a field or an array, or as the result of a call, a
call of `new` included. Where the value's type allows `null`, the
assumption applies where the value is known not to be `null`. The
class is the one the value's type names, so a function that holds a
`Shape` gets `Shape`'s invariants, and those of a subclass only after
a type test.

In the constructor that makes the object, the verifier assumes each
invariant after the point where that invariant is evaluated. Assuming
it earlier would use the condition to prove itself.

Why the assumption is sound, by marker:

- **Unmarked**: every build evaluates the condition at the check
  point, so an object that exists was found to meet it. No proof is
  relied on.
- **`static`**: assumed as a callee's `static ensures` is after a
  call (verifier.md, "Assumptions"). Every build has to prove its
  `static` conditions (verifier.md, "Builds"), and the verifier
  reports an unproved one at the constructor.
- **`debug`**: assumed only when the verifier proved it at every
  constructor of the class, as a callee's `debug ensures` is assumed
  only when it was proved. A release build does not evaluate it.

A condition reads only state that cannot change, so an assumption
never has to be dropped: after a call that may write any field, after
an `await`, and in a loop, the condition still holds of the object.

### The condition in ZIR

The verifier reads ZIR and has no access to the syntax tree, so the
compiler has to hand it each class's invariants in ZIR.

The compiler already hands over one kind of body that consists only of
clauses: for a method that has clauses and no body, such as an
interface's, it makes a function whose parameters are the method's and
whose instructions are the checks of those clauses
([ir.md](./ir.md) §4.2). The verifier reads that function at a call of
the method and binds its parameters to the call's arguments
(`packages/verifier/CONTEXT.md`, "How a call is read").

A class's invariants are handed over in that form: one function per
class, with `this` as its only parameter. The verifier reads it with
`this` bound to an object at the first read of a field of that object
which an invariant of the class mentions. An invariant mentions at
least one field of `this`, since a condition has nothing else to read
that differs between objects.

Bodies of that form exist today only for classes and interfaces that
are not generic (ir.md §4.2). A generic class's invariants need them
for each instantiation, and in a package verified by itself, for the
stand-in type arguments of library-proofs.md.

### A package verified by itself

A package can be verified without the programs that use it
([library-proofs.md](./library-proofs.md)). A program may then add a
subclass of one of the package's classes. Two facts make the package's
proofs about invariants hold in that program:

- The subclass makes its objects through a constructor of the
  package's class, by `super(…)`. [Inheritance](#inheritance) shows
  that the class's invariants depend only on that constructor and its
  arguments, and the package's verification proved them for all
  arguments.
- The subclass cannot replace a field that an invariant reads, by the
  rule under
  [Fields a subclass can replace](#fields-a-subclass-can-replace).

A program's own verification assumes the package's invariants by the
rule under [Assumptions](#assumptions): the unmarked ones because the
program's build evaluates them, the others as it assumes any `static`
or `debug` clause of a dependency.

## Related features

**A constructor's `ensures` clause** says what is true of the object
when the constructor returns, and the verifier knows it in the
function that called `new`. It can state what an invariant of this
step cannot: a condition over `var` fields, and one over the arguments
of the call (`ensures (this.rows == rows)`). An invariant states what
is true of every object of the class, and the verifier knows it in
every function. A class can have both.

**A refinement type** (refinement-types.md) is a subset of a type's
values, named where a value is used:
`type Ordered = Interval where (self.lo <= self.hi)`. An `Interval`
that is not `Ordered` can exist. With a class invariant no such
object can. An invariant suits a condition the class's own methods
depend on. A refinement suits a condition that some functions require
of their arguments and others do not.

refinement-types.md sets aside the syntax `class Interval where (…)`
for this document. This design does not use it: `where` and `self`
are the words of a type's predicate, and a class's own conditions are
clauses, written with `this`.

**Extension classes and records** have no invariants. An extension
class (`extension class Meters on f64`) is a typed view of another
type's values, and `as` makes one from any such value without running
a constructor, so a check in a constructor does not cover every value.
A record has no declaration to hold an invariant. A condition on
either is a refinement type.

`FixedArray` is itself an extension class, over WebAssembly's arrays.
So a collection of a fixed size can be declared in two ways: a class
that holds an array in a private field and has an invariant, as `Grid`
does, or a refinement of the array type,
`type Triple = FixedArray<f64> where (self.length == 3)`.

**Model fields** (verifier.md, "Model fields") are fields that exist
only in proofs and describe an object to the code that uses it. A
model field that methods assign is tied to the object's real fields by
an invariant over state that changes, which this step does not have.

## Later steps

### Invariants over state that can change

A ring buffer has the invariant that many classes with `var` fields
need:

```zena
final class Ring<T> {
  #slots: FixedArray<T>;
  var #start = 0;
  var #count = 0;

  // This design:
  invariant (this.#slots.length > 0);
  // A later one:
  invariant (0 <= this.#count && this.#count <= this.#slots.length);

  ...
}
```

The second condition is true between calls of the ring's methods and
false in the middle of some of them. A design for it has to decide:

- **The points where it holds.** Presumably the start and end of each
  public method. In between, a method may make the condition false and
  then true again. If the method calls other code while the condition
  is false, and that code calls a method of the ring, the second
  method starts with the condition false.
- **The code that can make it false.** A public `var` field can be
  assigned from outside the class, where no check in the class runs.
  The condition would have to read only fields that the class alone
  assigns.
- **State held in other objects.** A condition over the elements of
  `#slots` holds only while no other object has a reference to that
  array. verifier.md ("Model fields") leaves open how a class says
  that it alone holds an object.
- **The cost of a check.** An evaluation at the end of every method
  runs on every call. In this design the evaluation runs once per
  object. An unmarked invariant of that kind may cost too much, which
  would leave `debug` and `static`.
- **The assumption a caller gets.** The verifier could assume the
  condition of a ring only until the next call that may write
  `#count` or `#start`. In this design an assumption lasts as long as
  the object.
- **Overriding methods.** Each override would have to keep the
  superclass's invariants, as it takes on the superclass method's
  clauses today.

### Invariants over every element of an array

"Every element of `#cells` is at least zero" is a condition over all
indexes of the array. It needs a quantifier with a bound in conditions
(verifier.md, "Quantifiers"). A `FixedArray`'s elements can be
assigned, so it is also an invariant over state that can change.

## Alternatives considered

### Clauses in the class's header

```zena
class Interval
  invariant (this.lo <= this.hi)
{
  lo: i32;
  hi: i32;
  ...
}
```

A function's clauses stand between its signature and its body, and
this form puts a class's clauses in the matching place. The condition
then reads `this.lo` above the declaration of `lo`, and a private
field is declared nowhere else. As a member, an invariant can stand
next to the fields it reads and have a doc comment. Spec# and JML
declare invariants as members. Ada puts `Type_Invariant` on the
declaration of the type.

### A validity method

Dafny's convention is a method `isValid(): boolean`, with
`requires (this.isValid())` and `ensures (this.isValid())` on every
other method. It needs no new syntax. Every method carries the two
clauses. Unless they are `static`, every call evaluates `isValid`
twice. The verifier would have to read the body of `isValid` at each
use, and today it knows a call only by the callee's clauses.

### A constructor's `ensures` clause and nothing more

The overview covers it: the verifier knows the condition only in the
function that called `new`.

### Invariants inferred from constructors

The verifier could work out conditions that hold of every object with
no declaration. Two forms of that:

- **From what the constructors compute.** `Grid`'s constructor has
  `requires (rows >= 0)` and the initializer `rows = rows`, and `rows`
  cannot change, so `rows >= 0` holds of every `Grid`.
- **From the constructors' `ensures` clauses.** A condition that every
  constructor ensures, and that reads only fields that cannot change,
  holds of every object.

Both are sound in the common case, and the proofs are as easy as the
ones this design asks for. The design still asks for a declaration,
for four reasons:

- **Choosing the conditions is the hard part.** The conditions that
  are true of every `Grid` have no end: `rows >= 0`, `rows < 1000`,
  `rows * columns < 1000000`,
  `#cells.length == rows * columns`, and every consequence of those.
  A derivation has to pick the ones some method will need. Picking
  ranges of single fields is practical, and verifier.md describes an
  analysis of that kind for the integers of one function ("Interval
  analysis"). The
  condition `at` needs relates three fields, and a derivation that
  finds such relations has to search for them.
- **Where a mistake is reported.** Suppose a second constructor is
  added that allows a negative `rows`. With a declared invariant the
  verifier reports that constructor: it does not establish the
  invariant. With derived conditions, the condition quietly becomes
  weaker, and the report appears in `at`, as a read that may be out of
  bounds, in a method nobody edited.
- **What a class promises.** Code in other packages comes to depend
  on what holds of a class's objects. A declared invariant is a
  promise its author made and can keep while rewriting constructors.
  A derived condition changes with any edit to a constructor, and the
  author has no list of what clients rely on.
- **A constructor's `ensures` is evaluated late.** It runs after the
  constructor's body. A body that stores `this` in a field of another
  object, and whose `ensures` then fails, leaves an object that other
  code can reach and that does not meet the condition. An invariant is
  evaluated before any body runs.

Deriving ranges of single fields could still be added beside declared
invariants, as extra facts the verifier uses and no class promises.
That is an open question.

### Invariants without run-time checks

Every invariant could be `static`: proved, and never evaluated. A
`static` clause that is not proved is an error, and the verifier is a
first version that proves a small part of the conditions programs
contain. A class could then declare only the invariants that version
can prove. With the three markers, an unmarked invariant is evaluated
at run time and also proved where the verifier is able to.

### Evaluation after the constructor's body

A function's `ensures` clauses run when the function returns, and an
invariant could be evaluated where a constructor's `ensures` clauses
are. For a condition over state that cannot change, the result is the
one the check point gives. At the check point the evaluation comes
before the constructor bodies and the methods they call, so those run
with the invariant known. An invariant over `var` fields will have to
be evaluated after the body, since the body may be what makes it true.

### A field of `this` read as stored

The rule under
[Fields a subclass can replace](#fields-a-subclass-can-replace)
rejects an invariant on an open class's public field. A different
rule would accept it and define the read: in an invariant, `this.sides`
is the value stored in the object, whatever getter a subclass has.
The invariant would then be about the stored value. Every other read
of `sides` in the program goes through the getter, so the invariant
would say nothing about the value those reads give, and
`shape.sides >= 3` could be false of an object whose invariant
`this.sides >= 3` holds. One expression would have two meanings.

## Open questions

- **Calls that are handed an object.** The first step allows a call
  only with arguments that are immutable values. A wider rule would
  allow a pure function or method that is handed `this` or another
  object, when every field it reads passes the rule for fields a
  subclass can replace, and when it does not rely on the invariants of
  the object it is handed. The purity analysis does not track either
  today.
- **One rule with refinement types.** refinement-types.md states its
  own rule for what a class refinement's predicate may read, without
  the rule for fields a subclass can replace, and with its own limit
  on calls. Its example `type Ordered = Interval where (…)` refines an
  open class with public fields. That document should take this
  document's rule when either feature is built.
- **`abstract` fields.** A `sealed` or `abstract` class can declare a
  field with no storage, which each subclass provides
  (language-reference.md, "Abstract fields"). An invariant of the
  declaring class cannot read it under this design. Allowing it would
  need every subclass's field to pass the rules.
- **A `requires` that repeats an invariant.** `Grid` writes
  `rows >= 0` on its constructor and again in an invariant. Without
  the `requires`, the verifier reports the constructor, since the
  invariant can be false for some arguments. A shorthand could say
  that a constructor requires whatever its class's invariants need of
  the arguments it hands straight to fields. Whether the repetition
  is common enough to need one is not known until classes are
  written this way.
- **A lint for a misplaced `ensures`.** A constructor's `ensures` that
  reads only fields of `this` that cannot change, and no parameter,
  says something an invariant would say to every function. `zena lint`
  could suggest the invariant, with a fix when the class has one
  constructor.
- **Derived facts beside declared ones.** See
  [Invariants inferred from constructors](#invariants-inferred-from-constructors):
  ranges of single fields, derived from constructors and used by the
  verifier without being part of what the class promises.
- **Narrowing.** An unmarked `requires (x != null)` narrows `x` in the
  body (contracts.md, "What a precondition narrows"). An invariant
  `this.parent != null` could narrow `this.parent` in every method. A
  field that is never `null` can be declared with a type that excludes
  `null`, and no other use is known.
- **Documentation.** An invariant over public members is part of what
  a class promises to its users, and `zenadoc` should print it. One
  over private fields tells a reader of the API nothing.
- **Mixins.** See [Inheritance](#inheritance).
- **Checks of proved invariants.** A build could leave out the
  evaluation of an unmarked invariant that was proved at every
  constructor. No build runs the verifier yet (verifier.md, "Builds").
