# zena-lang:verifier

The static verifier for Zena: it proves, without running a program, that
a clause a function states holds on every call. The design is
[docs/design/verifier.md](../../docs/design/verifier.md). This is its
first version, and it does a small part of that design.

```zena
export function next(n: i32): i32
  ensures (result > n)
{
  return n + 1;
}
```

```
next: 'ensures (result > n)' is not proved. It fails for n = 2147483647, where result = -2147483648.
```

```zena
export function midpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  ensures (lo <= result && result <= hi)
{
  return lo + ((hi - lo) >> 1);
}
```

```
midpoint: 'ensures (lo <= result && result <= hi)' is proved.
```

## Running it

```sh
zena verify path/to/file.zena
```

```
src/numbers.zena:15:3: next: 'ensures (result > n)' is not proved. It fails for n = 2147483647, where result = -2147483648.
2 clauses in 1 file: 1 proved, 1 fault
```

The command takes files and directories. It compiles the files
together, with no entry point, and verifies every function and class
member written in them, whether anything calls it or not.

With no paths it verifies the package it is run in:

```sh
cd packages/router && zena verify
```

That compile starts from the package's public API: the libraries its
manifest lists in `exports`, or every library when it lists none. The
report is about the package's own files. A function that nothing public
reaches is not compiled, and its clauses are no fault, since no client
can run it.

A package's class that is exported and not `final` is one a client can
extend, and so is a class that such a class extends, exported or not:
the client's subclass is one of those too. The command reads what the
client's subclass could change as unknown
(`docs/design/library-proofs.md`, "Open operations"):

- **A read of a member of such a class** gives a value nothing is known
  of, since a subclass may give the member a getter. So
  `ensures (this.balance == old(this.balance) + amount)` is not proved
  for a method that assigns `this.balance`, where it is for a `final`
  class or a `#balance` field.
- **A write of one, and a call of a method of such a class**, may run a
  body the client wrote, which may write any field. The method's
  clauses are every override's too, so its `requires` is asked about
  at the call and what it ensures is supposed after it, as for any
  call.

- **`==` between values of such a class** answers what its
  `operator ==` says, and a client's subclass may declare one. So
  `a == a` is not known to hold. The comparison changes nothing.
- **Whether a value's class implements an interface** (`shape is
Named`, `shape as Named`) is not known, since a client's class may
  implement it.

Naming files and directories compiles them the same way, with no
program around them.

A generic function or class is verified once, with a stand-in class
for each type parameter that a client's class takes the place of. A
value of the parameter's type is read like a value of a class a client
can extend: a method of the parameter's bound is known by its clauses,
and `==` on it is not known. Whether it is of some class (`value is
Shape`) is not known either, since a client chooses the class it
passes. A clause that holds whichever way such a test goes is proved
for every class. The report names the function as the source does
(`first`, not the compiler's name for one specialization).

Some functions have no body in such a compile: a method of a mixin
that nothing applies, an interface's constructor, a generic method,
and a generic whose body depends on the class passed for a type
parameter (a cast to a class, a `match` on it), or whose type
parameter is bounded by an interface or by a class nothing can extend.
The command reports their clauses as not verified. They are verified
where a program uses them. For a generic whose body depends on the
class, the report says what in the body does:

```
src/generic.zena:26:3: 'static ensures (result == n)' is not verified: its function's body casts `value` to the class `Shape`, which depends on the class passed for a type parameter. It is verified where a program uses it.
```

What it calls a fault depends on the clause:

- **An unmarked or `debug` clause** does not have to be proved. An
  unmarked one is checked whenever the program runs, and a `debug` one
  in test and debug builds; where a `debug` clause is not checked,
  nothing relies on it unless it is proved. Either is a fault when the
  verifier shows that it fails: there are arguments, allowed by the
  function's `requires` clauses, with which the program stops at the
  check, or would in a build that runs it. The report gives them. A
  failure that needs a particular value of something the verifier does
  not know, such as what an object the function was handed holds or
  what a call returns, shows nothing: the clause has to fail whatever
  those are.
- **A `static` clause** is never checked, so it is a fault unless it is
  proved, also when the verifier fails to prove it only for want of
  knowing something. A `static requires` is the exception inside its
  own function: the body supposes it, and proving it is each caller's
  part, which the verifier does not do yet.

The command prints the faults and exits with 1 when there is one. An
unmarked or `debug` clause it could neither prove nor show to fail is
counted in
the last line and printed only with `--verbose`, as the proved ones
are. `ClauseResult.canFail`, `isObligation` and `isFault` are the same
distinctions for a caller of `Verifier`.

From Zena, `Verifier` is a sink for the compiler's
`compileForVerification`:

```zena
let verifier = new Verifier();
await session.compileForVerification('main.zena', verifier);
for (let result in verifier.results) {
  console.log(result.describe());
}
```

## What it proves today

An `ensures` clause, unmarked, `debug` or `static`, of a function whose
body works on `i32` and `i64` values, on the fields of objects, on
module variables and on arrays: arithmetic, comparisons, bitwise
operations, shifts, conversions between the two widths, `if`, `&&` and
`||`, early returns, field reads and writes, reads of and assignments
to module variables, an array's length and its elements, and `===` and
`!==` of references. The function's unmarked and `static` `requires`
clauses are assumed.

A clause is proved for every argument at once, with arithmetic that
wraps as the program's does. When it is not proved, the report gives
arguments that break it.

A loop's `invariant` clause is proved by induction: it holds when the
loop is entered, and a turn that begins with it true ends with it true.

```zena
export function countExactly(limit: i32): i32
  requires (limit >= 0)
  ensures (result == limit)
{
  var i = 0;
  while (i < limit) invariant (i <= limit) {
    i += 1;
  }
  return i;
}
```

Both clauses are proved. With `i += 2` the invariant is not:

```
countByTwos: 'invariant (i <= limit)' is not proved. A turn of the loop that starts with i = 1 does not keep it, for limit = 2. The verifier does not know whether the loop gets there.
```

The turn it shows begins with the invariant true and nothing else known,
so the loop may never get there. When it cannot, the invariant is true
and says too little to be proved: it needs another condition.

A direct call is known by its callee's clauses, and by nothing else of
the callee:

```zena
function half(n: i32): i32
  requires (n >= 0)
  ensures (result >= 0 && result <= n)
{
  return n >> 1;
}

export function quarter(n: i32): i32
  requires (n >= 0)
  ensures (result >= 0 && result <= n)
{
  return half(half(n));
}
```

- **A callee's `requires` is a question at each call**: can the call be
  reached with the condition false? `quarter` has two such questions,
  and both are proved, the second from what `half` ensures. A call that
  can break an unmarked `requires` is a fault, since the callee's check
  would stop the program, and the report is at the call:

  ```
  calls.zena:23:10: halfOfAnything: the call of 'half': 'requires (n >= 0)' is not proved. It fails for n = -2147483648.
  ```

  A `static requires` has to be proved at every call.

- **What the callee ensures is supposed after the call**, for an
  unmarked `ensures`, which the callee checks before it returns, and
  for a `static` one, which is the callee's to prove.

- **A call through an interface is known by the clauses of the
  interface's method**, and a call of an abstract method by the
  method's own. Every class that implements or overrides the method
  takes its clauses on, and is verified against them in its own body.

  ```zena
  interface Gauge {
    level(scale: i32): i32
      requires (scale > 0)
      ensures (result >= 0);
  }

  export function reading(gauge: Gauge): i32 ensures (result >= 0) {
    return gauge.level(2);
  }
  ```

  `reading`'s clause is proved, and so is the question its call asks
  about `requires (scale > 0)`. A method of a generic interface or
  class is not read this way yet, nor is an abstract method that
  implements an interface's method with clauses.

A function with no clauses tells its callers nothing: the verifier does
not read a callee's body for them.

A field of a class is known by the writes the function makes to it:

```zena
final class Counter {
  var count: i32;
  let limit: i32;

  new(this.count, this.limit);

  increment(): void
    requires (this.count < this.limit)
    ensures (this.count == old(this.count) + 1)
  {
    this.count += 1;
  }
}

export function twoSteps(counter: Counter): i32
  requires (counter.count == 0 && counter.limit == 10)
  ensures (result == 2)
{
  counter.increment();
  counter.increment();
  return counter.count;
}
```

All of it is proved: `increment`'s `ensures`, its `requires` at both
calls, and `twoSteps`'s `ensures`, from what `increment` ensures twice.

- **Two references may be one object.** After `counter.count = 0`, a
  read of `other.count` gives 0 if `other` is `counter` and what it
  held before if not. A clause that needs them to be two objects has to
  say so: `requires (counter !== other)`. A report says when a failure
  needs two parameters to be one object, and its example keeps them
  apart when the failure does not:

  ```
  writesEither: 'ensures (other.count == old(other.count))' is not proved. It fails when the function is called with counter and other the same object, other.count = 134217728, where result = 0. Nothing the verifier knows rules that out. The verifier used the constructor of 'Counter' (line 7).
  ```

- **A call forgets the mutable fields its callee may write.** Those
  are the fields the callee's body assigns and the ones the functions
  it calls may write. A method that assigns `this.count` writes the
  count of the object it is called on, so after `a.increment()` the
  count of every other object is what it was, and `b.count` is too
  when `b` is known not to be `a`. A write through a reference the
  callee read out of a field may be to any object, and forgets the
  field for all of them. A call through a function value, and a call
  of a function outside the program, may write any field. So may a
  call through an interface, unless the member promises to change
  nothing: a method declared `readonly`, or a getter that is not
  `mutating`. After `meter.reading()`, for
  `readonly reading(): i32` of an interface, every field is what it
  was. What is known of a forgotten field after the call is what the
  callee ensures. An immutable field is never forgotten.
- **A module variable holds what was last assigned to it**, until a
  call that may assign it. After `count = n`, `count` is `n`, and
  a clause can speak of one before and after:
  `ensures (count == old(count) + 1)`. A call forgets the module
  variables its callee's body assigns and the ones the functions it
  calls may assign, and no others: after a call of a function that
  assigns only `total`, `count` is what it was. A call that may write
  any field may assign any module variable, and a loop forgets the
  ones it may assign. A report gives what a module variable held when
  the function was called, as it does for a field:

  ```
  grows: 'ensures (count > old(count))' is not proved. It fails when the function is called with count = 2147483647. Nothing the verifier knows rules that out.
  ```

- **An array's element holds what was last assigned to it**, and its
  length never changes. After `values[0] = n`, `values[0]` is `n` and
  `values[1]` is what it was. Two arrays of one type may be one array,
  as two objects may: after `values[0] = 5`, `others[0]` is known only
  where `others` is known not to be `values`. An array literal holds
  the values written, and has as many. After
  `new FixedArray<i32>(n, 7)` the array's length is `n` and every
  element is 7, until one is assigned.
  - An `ImmutableArray`'s elements never change, whatever is called.
  - A `FixedArray`'s elements are forgotten by a call that may write an
    element of an array of the same type, and by a loop that does.
    Which elements a callee writes is not kept, so `setFirst(others)`
    forgets `values[1]` too. An array of another element type is
    another array, and is left alone.
  - An element read or assignment that returned was in bounds:
    after `values[i]`, `i >= 0 && i < values.length`.
- **A record's fields are what it was made with**, and never change.
  After `let entry = {amount: n, count: 2}`, `entry.amount` is `n`.
  Two reads of a field of a record the function was handed are one
  value, whatever was called in between, and a `requires` clause says
  what such a record holds.
- **A loop forgets the fields it may write**, as it does its variables,
  and an invariant says what stays true of them. An invariant about a
  field is proved by induction like any other. A call inside the loop
  adds what its callee may write.
- **After `new`, the verifier knows the value of each field that the
  constructor stores a parameter in**, for a class of the files being
  verified. After
  `new Counter(3, 10)` the count is 3 and the limit 10 when the
  constructor is `new(this.count, this.limit);`. The same holds when
  the constructor stores a parameter in its initializer list:
  `new(count: i32) : #count = count`.

  For a class of another package the verifier does not look at how
  the constructor is written. That package may change how its
  constructor stores a parameter in a release that changes none of
  the constructor's parameters or clauses, and a proof here must not
  break then. After `new Counter(3)` the verifier knows that the new
  object is a different object from every object the function being
  verified already had a reference to. It knows what a field of the
  new object holds only where the constructor has an `ensures` clause
  that says so, as in the next point.

- **A constructor's `ensures` is about the object `new` returns.** The
  constructor proves it in its own body, and each caller supposes it of
  the object it gets, as it does a function's `ensures` of the result:

  ```zena
  final class Grid {
    cells: FixedArray<i32>;

    new(rows: i32, columns: i32)
      requires (rows >= 0 && rows < 1000 && columns >= 0 && columns < 1000)
      ensures (this.cells.length == rows * columns)
      : cells = new FixedArray<i32>(rows * columns, 0) {}
  }

  export function cellCount(): i32
    ensures (result == 12)
  {
    return new Grid(3, 4).cells.length;
  }
  ```

  The clause holds as the constructor returns. For a field that cannot
  be assigned it then holds for as long as the object lives. For a
  `var` field it is forgotten at the first call that may write the
  field.

- **An object has what its class's constructors give every object.**
  An object a function was handed, `this` among them, was made by one
  of its class's constructors, from arguments that met the
  constructor's `requires`, and a field without `var` still holds what
  the constructor stored in it. So the clauses below are proved with
  no `ensures` on the constructor:

  ```zena
  final class Table {
    rows: i32;
    columns: i32;
    #cells: FixedArray<i32>;

    new(this.rows, this.columns)
      requires (rows >= 0 && rows < 1000 && columns >= 0 && columns < 1000)
      : #cells = new FixedArray<i32>(rows * columns, 0);

    size(): i32
      ensures (result == this.rows * this.columns)
    {
      return this.#cells.length;
    }
  }

  export function rowsOf(table: Table): i32
    ensures (result >= 0 && result < 1000)
  {
    return table.rows;
  }
  ```

  For a class with several constructors a clause has to hold whichever
  made the object. A subclass's object also has what the superclass's
  constructor gives, since the subclass's constructor runs it.

  The proof of `size`'s clause depends on `Table`'s constructor. If
  someone later changes the initializer of `#cells`, the clause on
  `size` stops being proved, and the message appears at `size`, not
  at the constructor. So the report of a proved clause says which
  constructors the proof needs:

  ```
  Table.size: 'ensures (result == this.rows * this.columns)' is proved. The proof needs the constructor of 'Table' (line 6).
  ```

  A constructor is listed only when the clause cannot be proved
  without it. A function that reads `table.rows` and ensures
  `result == table.rows` lists none.

  A clause that is not proved lists the constructors the verifier had
  used when it found the failure: "The verifier used the
  constructor of 'Table' (line 6)." If you expected a constructor to
  rule the failure out and it is not listed, the verifier did not use
  it, for one of the reasons below.

  A failure that is certain lists no constructor. Its report ends
  after the values, as in "It fails for n = -1." or "It always
  fails.". The verifier has then shown that every call with those
  arguments fails, whatever the fields of the objects hold. What a
  constructor guarantees is about those fields, so a list of
  constructors would add nothing.

  In the API, `ClauseResult.constructorsNeeded` and
  `ClauseResult.constructorsUsed` hold the classes and where each
  constructor is declared.

  The constructor ran at an earlier time, so what it read of a `var`
  field, of a module variable that can change or of an array's
  element says nothing of now, and a field with `var` holds whatever
  was last written to it. A `debug requires` is not taken, since a
  release build does not check it. A `static requires` is taken for a
  `final` class only (#1627). A call in an initializer is known by
  what its callee ensures.

  The verifier does this for the classes of the files being verified.
  When `zena verify` is run without a path, those are the files of
  the package it is run in. Of a class of another package the
  verifier uses only the types and the clauses, such as an `ensures`
  on its constructor. A release of that package that changes no type
  and no clause then breaks no proof here. A generic class and an extension class are not read this way.
  Neither is a class with a constructor the compiler makes (#1627): a
  case class, a class that declares no constructor, and a subclass
  that declares none.

- **A failure about an object the function made is a fault.** What such
  an object holds is known, from its constructor and from what the
  calls on it ensure, so no value the verifier lacks can change the
  outcome:

  ```zena
  export function stepped(): i32
    ensures (result == 3)
  {
    let counter = new Counter(3, 10);
    counter.increment();
    return counter.count;
  }
  ```

  ```
  stepped: 'ensures (result == 3)' is not proved. It always fails, where result = 4.
  ```

  A call that breaks its callee's `requires` on such an object is a
  fault in the same way: a second `increment()` of a counter made at
  its limit, or a resource taken back twice.

- **What a field holds when the function is called is unknown.** So
  `ensures (result > this.count)` on `return this.count + 1` is not
  proved, since the count may be the largest `i32`. The report gives
  the field as the source writes it, with the value that breaks the
  clause:

  ```
  Counter.bumped: 'ensures (result > this.count)' is not proved. It fails when the function is called with this.count = 2147483647, where result = -2147483648. Nothing the verifier knows rules that out.
  ```

  That is not a fault for an unmarked clause: the verifier chose the
  count, and does not know that an object like that exists. A
  `requires` clause that rules the state out lets the proof go through.

  A callee's `requires` that fails at a call for the state of an object
  the function was handed is reported the same way, in the caller's
  names. For `take(): i32 requires (this.#held != 0 && this.#lent == 0)`
  called as `slot.take()` on a parameter:

  ```
  takesFromAnother: the call of 'Slot.take': 'requires (this.#held != 0 && this.#lent == 0)' is not proved. It fails when the function is called with slot.#held = 0, slot.#lent = 1. Nothing the verifier knows rules that out.
  ```

## What it does not know

Each of these is a value the verifier treats as unknown, so a clause
that depends on one is reported as not proved even when it is true. The
report says when that may be the case.

- **What a loop leaves in its variables**, beyond its invariants. After
  a loop, a variable the loop changes can be anything its unmarked
  invariants and its own test allow: after `while (i < n)`, `i >= n`.
  An unmarked invariant is relied on whether or not it was proved,
  because the program checks it. A `debug` or `static` one is relied on
  once it is proved, and not before.
- **What a call returns, beyond what its callee ensures.** That covers
  a callee with no `ensures`, a callee's `debug ensures` (a release
  build does not check it, and a caller is not told whether it was
  proved), a call of a function value, and, in a program, a call of a
  method that a subclass in the program overrides.
- **What a constructor's body computes, and most `var` fields of a new
  object.** After `new`, the verifier knows what a `var` field holds
  only when all three of these are true:

  - the constructor stores a parameter in the field, as
    `new(this.count)` and `new(count: i32) : #count = count` do;
  - the constructor has no body and the class has no superclass, since
    a body, or a superclass's constructor, could assign the field
    again;
  - the class is in the files being verified.

  For anything else a caller should know about a
  field, write an `ensures` on the constructor. That includes every
  field of a generic class and of a class of another package. A
  constructor of an extension class cannot have an `ensures` yet
  (#933).

- **What a superclass's constructor is given by a subclass's.** An
  object of a subclass has what the superclass's constructor requires
  and stores. That the subclass passed it `id + 1` is not known of the
  superclass's fields.
- **A field that is not an `i32`, an `i64` or a reference**: a float, a
  field of a narrow integer type. The same goes for a record's field
  and for a module variable.
- **What a module `let` was given, unless it is a literal.** After
  `let limit = 10;`, `limit` is 10 in every function, and so for
  `true` and `false`. A `let` given anything else, `-1` and a call
  among them, is set by code that runs when the program starts, and a
  function that runs before that reads zero. The verifier treats such
  a `let` as it does a `var`.
- **Whether a record's optional field is there.**
- **Which objects a call writes, when it writes through a field.** A
  callee that assigns `this.inner.left` forgets `left` for every
  object, also for one the callee cannot reach.
- **What a call through a function value leaves alone**: nothing. A
  call through an interface leaves everything alone when the member
  is `readonly` or a getter, and nothing otherwise.
- **That two references the function was given are two objects**,
  unless a clause says so. A new object is known to differ from every
  reference the function has by then. It is not known to differ from
  one the function reads later out of a field, though that object is
  older too when the field was written before.
- **Which elements a call writes.** A call that may write an element
  of one `i32` array forgets the elements of every `i32` array, also of
  one the function made and never handed over.
- **An array's elements that are not `i32`, `i64` or references**: an
  array of bytes, of floats.
- **A `GrowableArray`'s elements**, which are in an array it holds in a
  field.
- **Strings, floats.**
