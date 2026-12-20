# Class invariants

Status: **Partly built.** Three parts are designed: the facts the
verifier takes from a class's constructors (immutable fields),
declared invariants over immutable fields, and declared invariants
over mutable `#`-private fields. The first is built in
`packages/verifier` (`src/constructors.zena`), for classes that are
not generic, with the limits under [In ZIR](#in-zir). Declared
invariants — both immutable and mutable `#`-private — are proposed and
not built. Invariants over aliased sub-objects and array elements
remain under [Later steps](#later-steps).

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

  /** The number of cells. */
  size(): i32 ensures (result == this.rows * this.columns) {
    return this.#cells.length;
  }

  at(row: i32, column: i32): i32
    requires (0 <= row && row < this.rows && 0 <= column && column < this.columns)
  {
    return this.#cells[row * this.columns + column];
  }
}
```

`size`'s clause is true because the array has `rows * columns`
elements. The read in `at` is in bounds for that reason too. The
author knows it from the constructor. The static verifier
([verifier.md](./verifier.md)) cannot prove `size`'s clause today:
when it reads the body of `size`, it has `this` and no record of how
`this` was made.

Contracts ([contracts.md](./contracts.md)) give two places to write the
condition today:

- **An `ensures` clause on the constructor**,
  `ensures (this.#cells.length == rows * columns)`. The verifier then
  knows the condition in a function that calls `new Grid(3, 4)`, of
  the object that call returns. It does not know it in the body of
  `size`, or in a function that is handed a `Grid`.
- **A `requires` clause on each method**,
  `requires (this.#cells.length == this.rows * this.columns)`. Every
  method repeats the condition, every call evaluates it when the
  program runs, and the verifier asks about it at every call, in
  functions that cannot name the private field.

This design has three parts.

**1. The verifier takes what it can from the constructors, with nothing
written.** Every `Grid` was made by `Grid`'s constructor from some
`rows` and `columns` that met its `requires`, and its three fields
cannot change. So of any `Grid`, anywhere, the verifier knows that
there are two numbers in range, that `rows` and `columns` hold them,
and that `#cells` is an array whose length is their product. That
proves `size`'s clause as written above.
[Facts from constructors](#facts-from-constructors) is the design.

**2. A class can declare an immutable invariant**, a condition over
fields that cannot change:

```zena
final class Index {
  #words: ImmutableArray<String>;
  #offsets: FixedArray<i32>;

  invariant (this.#offsets.length == this.#words.length + 1);

  new(words: ImmutableArray<String>)
    : #words = words, #offsets = offsetsOf(words);

  ...
}
```

Here the constructor says only that `#offsets` is what `offsetsOf`
returned, and `offsetsOf` has no clause about a length. The invariant
states the condition. Because none of the fields it reads can change,
it is evaluated once when the object is made, no method has to be
proved to preserve it, and it holds wherever the object is passed.
[Where a condition is written](#where-a-condition-is-written) says
when to declare one.

**3. A class can declare a mutable invariant over `#`-private fields**,
a condition over `var` fields that only the class itself can write:

```zena
final class GrowableArray<T> {
  var #buffer: FixedArray<T>;
  var #length: i32 = 0;

  invariant (0 <= this.#length && this.#length <= this.#buffer.length);

  ...
}
```

Because Zena's `#` private fields are inaccessible to both outside code
and subclasses, only the declaring class's own constructors and
methods can change them. A mutable `#`-private invariant is checked or
proved when construction ends, when a mutating public method returns
or throws, and before any re-entrant call or `await`. Read-only
methods pay nothing.
[Mutable private invariants](#mutable-private-invariants) is the
design. Invariants over aliased sub-objects or array elements remain
under [Later steps](#later-steps).

## Terms

- **Clause**: a condition written with `requires`, `ensures` or
  `invariant` (contracts.md). Today `invariant` is a clause on a loop.
  This design adds a second use: an `invariant` declared in a class.
- **Class invariant**: a clause declared as a member of a class, whose
  condition holds of every object of the class and of its subclasses.
  An **immutable invariant** reads only state that cannot change, so
  it is checked once at construction. A **mutable invariant** reads at
  least one `var` `#`-private field, so it is checked at construction
  and preserved across mutating methods.
- **To establish an invariant**: to make its condition true of a new
  object. Constructors do this.
- **Marker**: the word in front of a clause that says how it is
  enforced (contracts.md, "Kinds of clause"). An unmarked clause is
  evaluated when the program runs, in every build. A `debug` clause is
  evaluated in test and debug builds only. A `static` clause is never
  evaluated and has to be proved.
- **The verifier**: the static verifier of verifier.md, which
  `zena check --verify` runs. It reads ZIR, the compiler's intermediate form
  of each function, and for each clause either proves it or finds
  values for which it is false.
- **Obligation**: a condition the verifier has to prove.
  **Assumption**: a condition it takes as true while proving another.
- **A class that cannot be extended**: a `final` class or a case
  class (`class Point(x: f64, y: f64)`).

## Facts from constructors

### The rule

Take any `Grid` that a function holds: `this` in `size`, a parameter,
a value read from a field. Three things are true of it without a look
at the rest of the program:

- some call `new Grid(r, c)` made it, since nothing else makes a
  `Grid`;
- `r` and `c` met the constructor's `requires`, since the constructor
  checks it before it does anything else;
- `rows`, `columns` and `#cells` hold what the initializer list gave
  them from `r` and `c`, since a field without `var` is never
  assigned again.

The verifier supposes exactly that. It does not know which two numbers
the object was made from, so it gives them names, `r` and `c`, and
takes as true:

```
0 <= r < 1000,  0 <= c < 1000
this.rows == r
this.columns == c
this.#cells.length == r * c
```

A proof then has to hold whatever `r` and `c` are, within those
ranges. `size`'s clause follows from the last three lines, and that
`rows` is not negative follows from the first two. The verifier does
not pick conditions to state. The four lines are what the constructor
says, and for `Grid` every condition that is true of the three fields
of all its objects follows from them. Working out that one follows is
the solver's task, and it can fail there as in any proof: verifier.md
("Limits") notes that a condition that multiplies two unknown numbers
may exhaust the solver's budget.

No range is worked out ahead of a question. For a field
`z = x * y + 1` the verifier takes the equation and nothing more. When
a clause needs `z > 0`, the solver is asked whether the equation, and
what is known of `x` and `y`, leave any way for `z` to be zero or
less. An analysis that runs forward over the code has to decide which
kinds of fact to keep at each step, ranges or relations, and loses the
others. A solver that starts from the question does not.

In general, for an object of a class `C` of the package being
verified, the verifier supposes that one of `C`'s constructors made
it, at some earlier moment, from some arguments. It reads that
constructor as of that moment and takes:

- **Its `requires` clauses** of those arguments, unmarked and
  `static`. An unmarked one was checked when the object was made, and
  a `static` one was proved at the call. A `debug` one is left out: a
  release build does not check it.
- **For each field without `var`, the value the constructor stored in
  it.** That is the value of the field's entry in the initializer
  list, or of its `this.` parameter, or of the initializer in its
  declaration (`limit: i32 = 10;`), whichever the constructor uses
  last. The verifier reads the expression as it reads any other:
  - a parameter: the argument;
  - arithmetic and comparisons: the result;
  - `new FixedArray<T>(n, v)`, and an array literal: an array of that
    length;
  - `new` of another class: an object, of which that class's
    constructors say what they say;
  - a call of a function: a value of which the function's `ensures`
    clauses hold, by the rule that decides which of a callee's clauses
    the verifier assumes (verifier.md, "Assumptions"), and otherwise
    an unknown value.

With several constructors the verifier supposes that one of them made
the object and does not know which, so a proof has to hold for each.

For an object the function being read made itself, with
`new Grid(3, 4)`, the arguments are known: they are the call's.
The verifier reads the constructor's function at that call, with
those arguments, when a clause is not proved without it (verifier.md,
"Reading a callee's body", "Constructors").

### What is not taken

- **`var` fields.** What a `var` field held when the object was made
  says nothing about what it holds now.
- **The state of the program when the object was made.** The moment
  the object was made is in the past, and the verifier knows nothing
  of the program's state then. So every read of state that can change
  gives an unknown value: a module variable, a `var` field, an element
  of a `FixedArray`. This holds in an initializer, in a `requires`
  clause, and in an `ensures` clause of a function an initializer
  calls:

  ```zena
  var limit = 10;

  final class Slot {
    n: i32;
    new(this.n) requires (n < limit);
  }
  ```

  Of a `Slot` the verifier takes that `n` was under some unknown
  number. It does not take `n < limit`: the program may have assigned
  `limit` since.

  For the same reason an array or an object that an initializer made
  is not taken to be new, and an array's elements are not taken to be
  the value it was filled with: both were true then and may not be
  now. Its length is taken, since a length cannot change.

- **The constructor's body.** It cannot assign a field without `var`.
- **The constructor's `ensures` clauses.** They are evaluated after
  the body and may read `var` fields. Taking an unmarked one that
  reads only fields that cannot change would be sound. It is left out
  so that the rule has one source, the part of a constructor that
  runs before any body.
- **Extension classes.** `as` makes a value of an extension class
  without running a constructor
  ([Related features](#related-features)), so a constructor of one
  says nothing about its values.

### Reads that go through a getter

The facts are about the values an object stores. Two features of Zena
put a getter between a field's name and the stored value:

- **A subclass can override a field with a getter**
  ([Fields a subclass can replace](#fields-a-subclass-can-replace)).
- **A field decorator replaces a field with an accessor** over storage
  of its own (language-reference.md, "Decorators"). With
  `@doubled n: i32 = 21;` the object stores 21 and a read of `n` gives 42.

A read that reaches a getter, or may reach one, is a call, of which
the verifier knows what it knows of any call. So the facts apply to
reads of private fields, to reads in a class that cannot be extended,
and in a program to reads of a field no subclass overrides, in each
case of a field with no decorator. For a decorated field the fact is
about the decorator's storage, and is of use where the verifier reads
the decorator's getter.

### Subclasses

An object of a subclass of `C` was also made by one of `C`'s
constructors, which the subclass's constructor called with
`super(…)`. So what `C`'s constructors say of `C`'s fields holds of
it. The fields `C` inherits were computed by a constructor of `C`'s
superclass from the arguments of `C`'s own `super(…)`, which are
expressions over `C`'s arguments like any initializer.

### Soundness

Zena computes every field of a new object before any constructor's
body runs, by the initializers of its class and of each superclass
(language-reference.md, "Initializer Lists"). An entry of an
initializer list cannot read `this`. An initializer in a field's
declaration can read the fields declared before it, which have their
values by then. A field without `var` cannot be assigned after that.
So the fields that cannot change are a function of the arguments of
one constructor call and of the state of the program at that call.
The rule takes the first and treats the second as unknown.

The rule also depends on a constructor being the only thing that makes
an object of a class, which holds today. A feature that made one
another way, such as a copy of a case class with one field replaced,
would have to run a constructor.

### In ZIR

The compiler lowers each constructor to a function that takes the
constructor's arguments, checks its `requires` clauses, computes every
field's value, and makes the object with one instruction that is
given those values. The initializers in field declarations and the
fields a mixin adds are computed there too. The verifier's compile
hands the verifier that function for every constructor that a program
can reach. That takes in the three kinds of constructor the compiler
makes: a case class's own, the one of a class that declares none, and
the one a subclass that declares none gets from its superclass.

For a class that has a subclass, the compiler lowers the same
declaration a second time, as a function from the constructor's
arguments to the values of the class's fields, which the subclass's
constructor calls (contracts.md, "Preconditions", describes these
phases). It checks the same `requires` clauses. So what the first
function shows of the class's fields holds for an object of a
subclass, and the verifier reads only the first.

The verifier reads the function with unknown arguments, in a state of
the program of which it knows nothing, up to the instruction that
makes the object, and takes the object it is asking about to be the
one made there. Reading the function, and not the source, is what
makes "the value the constructor stored" exact: the instruction is
given one value per field.

It does this where a function reads one of an object's fields, and
not when it first meets the object, once for each object a function
reads. Inside the reading it does not ask what a constructor says of
the other objects the function reads, so a class whose initializer
reads another object of the same class, such as a list's node, costs
one reading.

An argument that the constructor stores as it is in a field without
`var` is written as that field of the object, and not as an unknown
the field equals. `rows * columns` in `Grid`'s initializer is then
the expression `this.rows * this.columns` that a clause writes, and
the solver is not asked whether two multiplications of equal numbers
are equal, which it is slow to answer.

The verifier reads a class's constructors only when all of these
hold, and otherwise knows the class's objects by clauses, as before:

- every constructor of the class has its function in the compile,
  the ones the compiler makes included. With one missing, an object
  may have been made in a way the verifier does not see;
- no other function makes an object of the class or of a subclass
  directly, which the verifier checks over every function it is
  handed, and no function it is not handed returns one. The compiler's
  helper for a string literal is such a function: it makes a `String`
  with no constructor;
- the class has a field. The compiler makes the one object of a
  sealed class's case without parameters itself, with no constructor
  run, when no class above the case has a field;
- the class is not generic. Two classes made from one generic class
  can share one layout, and their constructors need not compute the
  same values;
- the class is in a file being verified ("What it costs" below).

The function of a class that has a subclass shows one thing that is
not true of a subclass's object, and the verifier leaves it out. The
instruction that makes the object stores which class it is of, and a
subclass's object is of the subclass.

A `static requires` is each caller's to prove, where an unmarked one
is checked by the constructor itself. The verifier takes it all the
same, because it asks about every caller. A subclass's constructor is
a caller: it calls the superclass's constructor. When the subclass
declares no constructor, the compiler makes one that passes its
arguments on, and the verifier asks about that call too. A call that
does not meet the clause is reported at the subclass:

```zena
class Positive {
  n: i32;
  new(this.n) static requires (n > 0);
}

class Forwarded extends Positive {}
```

`new Forwarded(-1)` would make a `Positive` whose `n` is not above
zero. `zena check --verify` reports, at `class Forwarded`, that the call of
`Positive`'s constructor does not meet `static requires (n > 0)`.

One relation is not read: what a subclass's constructor passes to
`super(...)`. An object of the subclass has what the superclass's
constructor requires and stores for any arguments, and not that the
arguments were the ones the subclass computes.

The verifier had a narrow form of this first, which it keeps. After
`new Counter(3, 10)` it knows the fields that the constructor's
declaration hands a parameter to (`packages/verifier/CONTEXT.md`, "How
fields are read"). That rule treats a constructor's parameters and
initializers as the part of it a caller can see, where the verifier
otherwise knows a callee by its clauses, and it also holds for a
class of another package. The rule of this section reads the same
part in ZIR, for an initializer that computes as well as one that
hands a parameter over, and for an object the function received as
well as one it made.

Not built: a generic class. The verifier would have to know that the
function it reads is the one for the object's own type arguments, in
a program and in a package verified by itself with the stand-in type
arguments of library-proofs.md. `zena check --verify` does not say
which constructors a proof used ("What it costs" below).

### What it costs

- **A proof in a method depends on a constructor.** An edit to an
  initializer can make a clause of a method unprovable, and the report
  is at the method, which nobody edited. Nothing in the report points
  to the constructor. Two things would help, and neither is built.
  The first: `zena check --verify` could say what each proof used,
  constructors included, so that the proofs an edit can break are
  known before the edit (verifier.md, "Open questions", "What a proof
  used"). The second is the tool of verifier.md, "Clauses written by a
  tool", which would
  write what the verifier takes from a class's constructors into the
  source as `invariant` clauses of the class. A constructor has to
  establish every invariant of its class. So after the edit, the
  failure would be reported at the constructor, and the report would
  name the invariant that the constructor no longer establishes.
- **The facts stay inside a package.** A proof in one package that
  rested on an initializer in another would break with a release that
  changed no declaration. So the verifier uses the facts from
  constructors only for the classes of the package it is verifying
  (verifier.md, "Facts across a package boundary"). Another package gets the invariants the class
  declares, and a command writes those from the facts.
- **A value from a function with no clauses is unknown**, as in
  `Index` in the overview. A declared invariant, or an `ensures` on
  that function, supplies the condition.
- **Work for the verifier.** Each object of the class that a function
  reads costs a reading of the class's initializer lists. The verifier
  reads a callee's clauses once per call in the same way.

What an edit to an initializer can break is limited by the clause's
marker (verifier.md, "Builds"). A proof that is lost never makes a
program wrong:

- an unmarked clause that is no longer proved is checked when the
  program runs, as it was before it was proved;
- a `debug` clause is checked in the builds that test the program;
- a `static` clause that is no longer proved is an error.

So the cost is a `static` clause that stops building, in the package
being edited, where `zena check --verify` reports it with the edit.

### Precedent

- **Data types in verifiers.** For a value of an algebraic data type,
  a verifier or a solver takes it that some constructor was applied to
  some arguments, and that the fields are those arguments. A Zena case
  class is such a type. This rule extends that view to the fields of
  any class that cannot change, and to fields computed from the
  arguments.
- **Inference of invariants for read-only fields.** The static checker
  of .NET Code Contracts infers object invariants over `readonly`
  fields from constructors, by abstract interpretation. Its authors
  report that robust inference of these was the most requested feature
  among the checker's users
  ([Bouaziz, Logozzo and Fähndrich, 2012](https://www.microsoft.com/en-us/research/wp-content/uploads/2012/12/BouazizLogozzoFahndrich-APLAS12.pdf)).
- **Guessing and checking.** Houdini, for ESC/Java, makes up a large
  set of candidate invariants from templates and lets the verifier
  refute the false ones
  ([Flanagan and Leino, 2001](https://link.springer.com/doi/10.1007/3-540-45251-6_29)).

The second and third search for conditions. This rule does not search:
it takes the initializers as they are written, which is why it finds a
relation between three fields as easily as the range of one.

## Where a condition is written

A fact about a `Grid`'s `rows` can come from four places, and each
says something different:

| Written as                                    | Says                                    | Made true by        | Known to the verifier in                    |
| --------------------------------------------- | --------------------------------------- | ------------------- | ------------------------------------------- |
| `requires (rows >= 0)` on the constructor     | the argument of this call is…           | the caller of `new` | the constructor's own initializers and body |
| the initializer `rows = rows`                 | the field holds what this call computed | the language        | every function that reads the stored field  |
| `ensures (this.rows >= 0)` on the constructor | the object this call returns is…        | the constructor     | the function that called `new`              |
| `invariant (this.rows >= 0);`                 | every `Grid` is…                        | every constructor   | every function that holds a `Grid`          |

The first two are what a class has anyway. Each alone says little
outside the constructor: the first is about an argument, which no
other function can name, and the second gives the field a value
without saying anything about it.
[Facts from constructors](#facts-from-constructors) puts the two
together, so that every function that reads the stored `rows` knows it
is not negative. `Grid` needs nothing more.

Declare an invariant when:

- **The constructor does not say it.** A field's value comes from a
  call with no clause about it, as `#offsets` does in `Index`. An
  unmarked invariant is evaluated when the object is made, and the
  verifier then knows it.
- **The class promises it.** An invariant over public members is part
  of what the class tells its users, in its documentation and to the
  verifier, and stays while the constructors change.
- **A mistake should be reported at the constructor.** A constructor
  that stops establishing a declared invariant is reported itself.
  Without the declaration, the report is at the method whose clause
  can no longer be proved.

Write an `ensures` on the constructor for a condition that is true
when the constructor returns and is not preserved across later calls
(for example, `ensures (this.count == 0)` on a counter that starts at
zero and grows). Write a mutable `invariant` for a condition over
`var` `#`-private fields that holds after every public method
([Mutable private invariants](#mutable-private-invariants)).

An `ensures` on a constructor that reads only fields that cannot
change, such as `ensures (this.rows >= 0)` or
`ensures (this.rows == rows)`, is allowed. It tells the verifier
nothing new: the function that called `new` knows both from the
`requires` and the initializer.

## Syntax

This section and the four after it, through
[The verifier](#the-verifier), are about invariants a class declares.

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

The verifier would know `lo <= hi` of every `Interval` from this
constructor without the declaration. `Interval` declares it as a
promise to the code that uses it, which holds while its constructors
are rewritten. The sections that follow use `Interval` because its
invariant is short.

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

An invariant is either **immutable** (reads only state that cannot
change, checked once before constructor bodies run) or **mutable**
(reads one or more `var` `#`-private fields, checked at constructor
exit and preserved across mutating methods). The checker enforces the
read rules where the invariant is declared.

```zena
final class Page {
  width: i32;
  margins: {left: i32, right: i32};
  #lines: FixedArray<i32>;
  var #cursor = 0;
  var publicLimit = 10;

  // Immutable invariants (checked once at construction):
  invariant (this.margins.left + this.margins.right < this.width);
  invariant (this.#lines.length > 0);

  // Mutable #-private invariant (preserved across mutating methods):
  invariant (0 <= this.#cursor && this.#cursor < this.#lines.length);

  // error: 'publicLimit' is a public 'var' field; outside code can assign it.
  invariant (this.publicLimit > 0);

  // error: an element of a FixedArray can be assigned through aliases.
  invariant (this.#lines[0] >= 0);

  ...
}
```

### What a condition may read

An **immutable invariant** may read:

- **A field of `this`** that is declared without `var`, is not
  `abstract`, has no decorator, and cannot be replaced by an accessor
  in a subclass
  ([Fields a subclass can replace](#fields-a-subclass-can-replace)).
  A field decorator puts a getter in the field's place
  (language-reference.md, "Decorators"), so a read of a decorated
  field is a call of a getter.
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

A **mutable invariant** may additionally read:

- **A `var` field of `this` whose storage is `#`-private**, including
  both plain `var #length` and `var(#length) length` (public getter,
  private setter), provided it has no decorator.
- **Immutable properties of the value a `var` `#`-private field
  holds**, by the same per-type rules above — in particular,
  `this.#buffer.length` on a `var #buffer: FixedArray<T>`. The field
  itself may be reassigned to a new array when growing, while any
  given array's `length` never changes.

No invariant — immutable or mutable — may:

- read a public writable `var` field, an element of a `FixedArray`,
  any part of a `GrowableArray`, a `var` field of another object, or
  a module variable that can be assigned;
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

In a method of `Index` that reads `this.#offsets`, `this` is an
`Index` that some constructor made earlier. The verifier assumes
`Index`'s invariant of it, and so knows the length of `#offsets` from
the length of `#words`. It supposes the
[facts from constructors](#facts-from-constructors) of an object at
the places the next paragraph lists. The rules by marker further down
are for declared invariants. The ones for the facts are under
[The rule](#the-rule).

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

The [facts from constructors](#facts-from-constructors) that the
package's own proofs used hold in that program for the first reason:
an object of the program's subclass was made through a constructor of
the package's class, and the facts are about the fields that
constructor set. They are about stored values, so a field the subclass
overrides with a getter does not affect them. The program's own
verification does not use them: of another package's class it uses
what is declared (verifier.md, "Facts across a package boundary").

## Mutable private invariants

Collection and state-machine classes rely on invariants between
mutable fields. Two examples from the standard library and data
structures show the common shape:

```zena
final class GrowableArray<T> {
  var #buffer: FixedArray<T>;
  var #length: i32 = 0;

  invariant (0 <= this.#length && this.#length <= this.#buffer.length);

  operator [](index: i32): T
    requires (index >= 0 && index < this.#length)
  {
    return this.#buffer[index]; // in bounds from the invariant
  }

  push(value: T): void {
    if (this.#length == this.#buffer.length) {
      this.#grow();
    }
    this.#buffer[this.#length] = value;
    this.#length += 1;
  }
}

final class Ring<T> {
  #slots: FixedArray<T>;
  var #start = 0;
  var #count = 0;

  invariant (this.#slots.length > 0);
  invariant (0 <= this.#start && this.#start < this.#slots.length);
  invariant (0 <= this.#count && this.#count <= this.#slots.length);
  ...
}
```

### Why `#` privacy makes mutable invariants sound

General object-oriented invariants are hard for two reasons: outside
code can assign public fields or aliased sub-objects without calling a
method, and subclasses can modify inherited state.

Restricting mutable invariants to `#`-private fields of `this` (and
`var(#x) x` fields with a private setter) eliminates both problems:

- **No outside mutation.** No function outside the declaring class can
  assign a `#` field. Public writable `var` fields, mutable array
  elements (`this.#buffer[0]`) and `var` fields of other objects are
  rejected by the checker.
- **No subclass mutation.** In Zena, `#` private fields belong
  strictly to the declaring class — subclasses cannot name or access
  them. A mutable `#`-private invariant therefore holds on every
  instance of the class and all its subclasses, even when the class is
  not `final`. Subclass overrides cannot break the superclass's
  `#`-private invariant directly, and open-world library proofs
  ([library-proofs.md](./library-proofs.md)) stay sound for every
  program that extends the class.

### When a mutable invariant holds

A mutable invariant may be broken temporarily in the middle of a
method that updates two fields together, and must hold whenever any
other code can observe `this`. Five rules define those points:

1. **End of every constructor.** Unlike an immutable invariant (which
   runs before constructor bodies), a mutable invariant is checked or
   proved at the end of every constructor, after the constructor body
   runs, because the body may initialize `var` fields. If the
   constructor body calls a non-private method on `this`, calls
   external code that can reach `this`, or suspends at `await`, the
   mutable invariant must already hold before that call or `await`.
2. **Entry and exit of non-private methods and accessors.** Every
   non-private method, getter and setter of the declaring class
   **assumes** the class's mutable invariants on entry. On every
   normal return, any non-private method or setter that **writes a `#`
   field read by the invariant** must re-establish it. Read-only
   methods and getters that never assign those fields need no exit
   check and no exit proof obligation.
3. **Private (`#`) helper methods.** A `#` helper (such as `#grow()`)
   may be called while a mutable invariant is temporarily broken
   mid-update. Private methods therefore do not automatically assume
   or check the class's mutable invariants; they state what they need
   and ensure with their own `requires` and `ensures` clauses (or
   through same-package body reading). A `#` method that never breaks
   the invariant can still mention `#` fields in its own clauses.
4. **Re-entrant calls, virtual calls and `await`.** Before any point
   where another method on `this` could run — a call to an external
   function, a callback or closure, an overridable method on `this`
   (in an open class, where a subclass override could call back into
   the superclass), or an `await` suspension point (where another
   concurrent task can access `this`) — every mutable invariant must
   hold if a watched `#` field was modified since entry. After the
   call or `await`, the verifier and value analysis drop specific
   known values of `var` `#` fields (unless the call is known not to
   write them) and **re-assume** the mutable invariants.
5. **Throwing exits (exception safety).** If a mutating method throws
   an exception after breaking an invariant, a caller that catches the
   error still holds the object in a broken state. Every mutable
   invariant must therefore also hold on every throwing exit (any
   operation that can throw must run either before breaking the
   invariant or after restoring it). In `GrowableArray.push`, growing
   `#buffer` before incrementing `#length` satisfies this naturally:
   if `#grow()` throws, `#length <= #buffer.length` still holds.

When a class declares both immutable and mutable invariants, the
immutable ones are still checked before constructor bodies run, and
never re-checked afterward. The mutable ones are checked at the points
above, in declaration order.

### Run-time checks and markers

Mutable invariants use the same three markers as immutable invariants
(`unmarked`, `debug`, `static`), and throw `ContractError` with the
same message form (`invariant (…) does not hold`) when an evaluated
check fails:

- **Unmarked:** Evaluated at constructor exit, at normal and throwing
  exits of mutating non-private methods, and before re-entrant calls
  or `await` when a watched `#` field was written. Read-only methods
  never evaluate it. Value analysis and `--verify` delete checks they
  prove.
- **`debug`:** Evaluated at the same points in test and debug builds
  only, and assumed in release builds once proved. For hot collection
  mutators where an unproved per-call check would be too expensive,
  `debug invariant` gives testing checks during development and zero
  cost in release once proved.
- **`static`:** Never evaluated at run time; required to be proved at
  every constructor exit, mutating non-private exit, throwing exit and
  re-entrant call or `await`.

### Value analysis, the verifier and callers

- **Value analysis** assumes a class's mutable `#`-private invariants
  at non-private method entry (and after re-entrant calls/`await`),
  and checks preservation at mutating exits. In `GrowableArray`,
  assuming `0 <= this.#length && this.#length <= this.#buffer.length`
  immediately lets value analysis prove `this.#buffer[index]` in
  bounds whenever `0 <= index && index < this.#length`.
- **The verifier** reads the same per-class ZIR invariant function
  ([The condition in ZIR](#the-condition-in-zir)) at each proof point
  above. Because `#` private fields belong only to the declaring
  class, library proofs over open ZIR hold in every client program.
- **External callers** cannot name `#` private fields, so a mutable
  `#`-private invariant is internal to the declaring class. Public
  facts for callers come from the class's `ensures` clauses and
  refined return types (such as `length: NonNegative`), which the
  class proves internally using its invariants.

## Related features

**A constructor's `ensures` clause** says what is true of the object
when the constructor returns, and the verifier knows it in the
function that called `new`. It states initial values that may change
after construction (such as `ensures (this.length == 0)` on a new
empty array). A class invariant states what holds of every object of
the class after construction and across every public method. A class
can have both.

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
that holds an array in a private field, as `Grid` does, with the
length known from its constructor or from an invariant, or a
refinement of the array type,
`type Triple = FixedArray<f64> where (self.length == 3)`.

**Model fields** (verifier.md, "Model fields") are fields that exist
only in proofs and describe an object to the code that uses it. A
model field tied to private `var` fields on `this` can use a mutable
private invariant; one tied to aliased sub-objects or array elements
waits on [Later steps](#later-steps).

## Later steps

### Invariants over owned sub-objects and array elements

Mutable `#`-private invariants cover `var` fields on `this` and the
immutable `.length` of arrays stored in them, such as
`this.#length <= this.#buffer.length`. They do not cover:

- **Mutable elements inside an array** (`this.#cells[i] >= 0` for
  every index `i`): elements can be assigned through any other
  reference to `#cells`, and stating a property of all elements also
  requires bounded quantifiers (verifier.md, "Quantifiers").
- **Mutable fields of another object** (`this.#head.prev == null` or
  model fields tied to sub-objects): the condition holds only while no
  other code holds a mutable alias to that sub-object.

Supporting either needs a way for a class to declare that it uniquely
owns a sub-object or array so no alias can escape (building on Zena's
ownership model and verifier.md, "Model fields").

### Public writable `var` fields

Public writable `var` fields can be assigned from outside the class,
where no method of the class runs. In practice, `var(#x) x` already
gives a public getter with a private setter, which mutable `#`-private
invariants support directly. Supporting invariants over public
writable `var` fields is left out unless a real use appears.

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

### Declared invariants and no facts from constructors

Every condition the verifier knows of an object would then be one a
class declared. `Grid` would declare
`invariant (this.#cells.length == this.rows * this.columns);`, and an
invariant for the range of `rows` and one for `columns` if a method
needed them. Each repeats what the constructor says. A reader who
knows the constructor learns nothing from them, and an author has to
find out which ones a proof is missing.

It has two advantages, and both are under
[What it costs](#what-it-costs): a proof would depend only on what a
class declared, and a mistake in a constructor would be reported at
the constructor. A class that wants either declares an invariant, and
the other classes declare nothing.

### Invariants found by a search

The verifier could look for conditions that hold of every object, by
one of the two methods under [Precedent](#precedent): an analysis that
computes ranges and relations from the constructors, or a set of
candidate conditions that the verifier tests.

The conditions that are true of every `Grid` have no end: `rows >= 0`,
`rows < 1000`, `rows * columns < 1000000`,
`#cells.length == rows * columns`, and every consequence of those. A
search has to pick the ones some method will need, and it finds only
the shapes it was built to look for. For state that cannot change no
search is needed. What the constructors say about those fields is
already a condition from which the others follow, as far as the
constructors' text decides them, and working out that one follows is
the solver's task. Where the text does not decide a condition, as with
the result of a call that has no clauses, a search would not find it
either.

A search is what invariants over `var` fields would need, where no
single expression says what a field holds
([Later steps](#later-steps)).

### A constructor's `ensures` clauses as facts of every object

A condition that every constructor ensures, and that reads only fields
that cannot change, holds of every object. Taking those would let a
class state a condition once per constructor and have it known
everywhere. A declared invariant does that with one statement for all
constructors, and differs in when it is evaluated: an `ensures` runs
after the constructor's body. A body that stores `this` in a field of
another object, and whose `ensures` then fails, leaves an object that
other code can reach and that does not meet the condition. An
invariant is evaluated before any body runs.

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
with the invariant known. Mutable private invariants are evaluated
after the body, since the body may be what makes them true
([Mutable private invariants](#mutable-private-invariants)).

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
- **A `requires` that repeats an invariant.** `Interval` writes
  `lo <= hi` on its constructor and again in its invariant. Without
  the `requires`, the verifier reports the constructor, since the
  invariant can be false for some arguments. A shorthand could say
  that a constructor requires whatever its class's invariants need of
  the arguments it hands straight to fields. With
  [facts from constructors](#facts-from-constructors) a class declares
  such an invariant only for the promise, so the repetition may be
  rare.
- **Reports that name the facts used.** When a clause of a method is
  not proved, the report should say what the verifier knew of `this`
  from which constructor, so that an edit to an initializer can be
  found ([What it costs](#what-it-costs)). The form of that report is
  not designed.
- **A lint for a constructor's `ensures`.** A constructor's `ensures`
  that reads only fields of `this` that cannot change, and no
  parameter, either follows from the `requires` clauses and the
  initializers, or says something an invariant would say to every
  function. `zena lint` could suggest removing it in the first case
  and an invariant in the second.
- **Methods read by their bodies.** A caller of `grid.size()` knows
  the result only by the `ensures` of `size`, because the verifier
  knows a call by the callee's clauses. verifier.md ("Reading a
  callee's body") has the design, which is built, by which the verifier
  reads the body of `size` when the clauses are not enough: `Grid` is
  `final`, so the call can run only that body. A caller in `Grid`'s
  package then needs no `ensures` on `size`. A caller in another
  package still does: what the body says is a derived fact (verifier.md,
  "Facts across a package boundary").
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
