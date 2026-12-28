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
zena check --verify path/to/file.zena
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
cd packages/router && zena check --verify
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
parameter (a `match` on it), or whose type
parameter is bounded by an interface or by a class nothing can extend.
The command reports their clauses as not verified. They are verified
where a program uses them. For a generic whose body depends on the
class, the report says what in the body does:

```
src/generic.zena:40:3: 'spec ensures (result == n)' is not verified: its function's body matches on `value`, which depends on the class passed for a type parameter. It is verified where a program uses it.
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
- **A cast to a refinement type** (`n as Positive`, with
  `type Positive = i32 where (self > 0)`) checks the type's `where`
  condition where the cast is written, and the verifier asks about the
  condition there. A cast that can fail is no fault: a cast is how a
  program asks whether a value passes. `--verbose` lists each cast as
  proved or not, at the line of the cast, and past a cast the condition
  is known.
- **A parameter of a refinement type** passes the type's condition, and
  the function's body is verified with that known: in
  `function half(n: Positive)`, `n > 0` holds as if the function
  required it. Nothing is asked at a call, because the type checker
  accepts only a `Positive` there.
- **A value of a refinement type that a body reads** passes the
  condition too: what a call returns, a field, an array's element, a
  variable. With `port: Positive` in a record, `server.port > 0` holds
  wherever the record came from. A value declared with a type
  parameter, `value: T`, is not known to pass a condition.
- **A `spec` clause** is never checked, so it is a fault unless it is
  proved, also when the verifier fails to prove it only for want of
  knowing something. A `spec requires` is the exception inside its
  own function: the body supposes it, and proving it is each caller's
  part, which the verifier asks about at each call.
- **A `static` or `debug` clause is proved only where its condition
  has a value.** The condition `div(total, n) >= 0` has none when `n`
  is 0, and `values[i] > 0` has none when `i` is not an index. A build
  that runs a clause stops there. A build that does not run it goes
  on, so for these clauses the verifier also has to show that the
  condition can be computed. Suppose `share(total: i32, n: i32)` has
  `spec requires (div(total, n) >= 0)`:

  ```text
  sharedByNone: the call of 'share': 'spec requires (div(total, n) >= 0)' is not proved. It always fails.
  ```

  "Fails" in such a report means that the condition is false or has no
  value. In the same way, the code after a `debug` clause is verified
  without supposing that the clause's condition could be computed.
  Only what can stop the computing has to be shown: a division, an
  index, a reference that may be null, a call that may throw. That a
  length is not negative, or that a call kept what its callee ensures,
  is used as in any other proof.

The command prints the faults and exits with 1 when there is one. An
unmarked or `debug` clause it could neither prove nor show to fail is
counted in
the last line and printed only with `--verbose`, as the proved ones
are. `ClauseResult.canFail`, `isObligation` and `isFault` are the same
distinctions for a caller of `Verifier`.

From Zena, `Verifier` runs directly over a pre-reachability `OpenProgram`:

```zena
let checked = await session.checkForBuild('main.zena');
let openProgram = collectReachableOpenProgram(checked.program, true, true);
let verifier = new Verifier();
verifier.verifyProgram(openProgram, false);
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

That invariant need not be written. The verifier looks for the bounds
of a loop's counters itself, and proves the same function without it:

```zena
export function countFound(limit: i32): i32
  requires (limit >= 0)
  ensures (result == limit)
{
  var i = 0;
  while (i < limit) {
    i += 1;
  }
  return i;
}
```

```
countFound: 'ensures (result == limit)' is proved.
```

- **What the verifier proposes.** A turn of this loop adds a constant
  above zero to `i`. For a variable that every turn adds such a
  constant to, or leaves alone, the verifier proposes conditions of
  two kinds. The variable is not below the value it had when the loop
  was entered, which is `i >= 0` here. And for each `<`, `<=`, `>` or
  `>=` in the loop that compares the variable with a value that no
  turn changes, the variable is not above that value, which is
  `i <= limit` here. A variable that every turn subtracts such a
  constant from, or leaves alone, gets the same conditions with
  "below" and "above" exchanged.
- **The limit can be a value that the loop computes again in each
  turn.** In `while (i < values.length)` the loop reads the length
  each time round. The verifier proposes `i <= values.length` as it
  proposes `i <= limit`. The same holds for a field, for a module
  variable, and for a sum, a difference or a product of such values,
  constants and values from before the loop:
  `while (i < this.items.length - 1)` gives
  `i <= this.items.length - 1`. `lengthFound`, `belowLastFound`,
  `quotaFound` and the methods of `Shelf` in `test-files/loops.zena`
  return such counters.
- **The condition is about what the limit holds at the top of each
  turn.** For a field with `var`, as in `while (i < this.used)`, the
  verifier proposes `i <= this.used` without looking at whether the
  loop assigns `used`. The proof of the condition settles that. A
  loop that lowers `used` in each turn breaks the condition, and it is
  dropped (`Shelf.drainedFound`). A loop can also assign `used` and
  keep the condition (`Shelf.raisedFound`).
- **A limit that reads another variable of the loop gets no
  condition**, as in `while (i < current.length)` where the loop
  assigns `current`. Neither does a limit that a call returns, such as
  the `length` of a `GrowableArray`.
- **A proposed condition is proved before a proof relies on it**, by
  induction, as a written invariant is. With `i += 2` in `countFound`
  the verifier still proposes `i <= limit`. A turn that begins with
  that condition true can end with it false, so it is not proved, and
  `ensures (result == limit)` is reported as not proved.
- **A callee's `requires (index >= 0)` is proved at a call that
  passes a counter**, when the counter goes up and starts at 0 or
  above. The counter can be that of a `while` loop, of a `for` loop
  or of `for (let i in 0..n)`.
- **The verifier tries to prove the proposed conditions of a
  function only when one of the function's clauses needs them.**
  [The design](../../docs/design/verifier.md#loop-facts-the-verifier-finds)
  says how it finds that out. Verifying this package takes the same
  28 seconds with the conditions as without them.
- **A report does not mention the proposed conditions**: not the
  ones a proof rests on, and not the ones that were not proved.

An `invariant` is still needed for what the verifier does not find: a
condition that relates two variables of a loop, such as `sum == i`; a
bound on a variable that a turn changes by anything other than a
constant; a bound by a value that the loop computes again in each
turn, such as the `length` of a `GrowableArray` read in the loop's
test, which is a call of a getter; and anything
about a loop in a callee's body that the verifier reads.

A direct call is known by its callee's clauses. A clause that those do
not prove may be proved from the callee's body, which a point of the
list below describes. First the clauses:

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

  A `spec requires` has to be proved at every call.

- **What the callee ensures is supposed after the call**, for an
  unmarked `ensures`, which the callee checks before it returns, and
  for a `static` one, which is the callee's to prove.

- **A call is also known by its callee's body**, for a clause that
  the callee's clauses do not prove. `double` has no `ensures`, so a
  call of it says nothing about the result, and the verifier reads
  its body:

  ```zena
  function double(n: i32): i32 {
    return n + n;
  }

  export function doubleOfThree(): i32
    ensures (result == 6)
  {
    return double(3);
  }
  ```

  ```text
  doubleOfThree: 'ensures (result == 6)' is proved. The proof read the body of 'double'.
  ```

  Such a proof rests on the body of `double`. An edit to that body can
  undo the proof, and `zena check --verify` then reports the clause of
  `doubleOfThree` as not proved.

  The verifier may read a callee's body when all of these hold:
  - The call can run only that function: a top-level function, a
    static method, a constructor, or a method, getter or setter that
    no class overrides. A call through an interface and a call of a
    method that a subclass overrides are known by the method's clauses
    alone, and a call of a function value by nothing.
  - The function is in a file being verified: one of the files that
    `zena check --verify` was given, or with no paths a file of the package it
    is run in. So the verifier does not read the body of a function of
    another package. That package may change the body in a release
    that changes none of the function's clauses, and a proof here must
    not break then.
  - The function is not `async` and not a generator. A call of one
    returns before the body's statements run.

  A function that returns several values, such as one declared to
  return `inline (i32, i32)`, is read like any other.

  It reads the body only for a clause that it does not prove without
  the body, and only when the clause uses what the call returns or
  what the call may have written. There is one exception. Before the
  verifier reports a clause as failing for some arguments, it reads
  every body it may read of the calls in the function, because one of
  those calls may throw for those arguments. With `--verbose` the
  command names each body that a proof read.

  When the clause is still not proved, the verifier also reads the
  bodies of the calls inside the bodies it read, by the same rules.
  Suppose `quadruple(n)` returns `double(double(n))`, and
  `quadrupleOfThree()` returns `quadruple(3)` and has
  `ensures (result == 12)`. The body of `quadruple` says nothing
  about the result of the calls of `double` inside it, so the
  verifier reads the body of `double` for them:

  ```text
  quadrupleOfThree: 'ensures (result == 12)' is proved. The proof read the body of 'quadruple' and 'double'.
  ```

  What reading a body does not give:
  - The reading ends at the calls inside a callee's body. A call
    inside the body of `double` would be known by its clauses alone:
    it is one call further down than the verifier reads. Suppose
    `countDown(n)` returns 0 when `n <= 0`, and otherwise returns
    `countDown(n - 1)`. A clause that says `countDown(1) == 0` is
    proved, and one that says `countDown(2) == 0` is not:
    `countDown(2)` calls `countDown(1)`, which calls `countDown(0)`.
    The verifier reads the body for the first two calls and not for
    the third, so it does not know what `countDown(0)` returns.
  - A loop in the body is known by its invariants. The verifier
    proposes bounds only for the loops of the function it is
    verifying, and not for the loops of a callee's body that it
    reads. A function that computes its result in a loop needs an
    `ensures` to tell its callers about the result.
  - A call inside a callee's `requires` is read the same way. Suppose
    `takesSmall(n)` has `requires (isSmall(n))`, and `isSmall(n)`
    returns `n < 10`:

    ```text
    smallThree: the call of 'takesSmall': 'requires (isSmall(n))' is proved. The proof read the body of 'isSmall'.
    smallThirty: the call of 'takesSmall': 'requires (isSmall(n))' is not proved. It always fails.
    ```

    The call of `isSmall` counts as a call written where `takesSmall`
    is called, so a call inside the body of `isSmall` is still read,
    and a call inside the body of that one is not. A call inside a
    callee's `ensures` is not read.

- **Two calls of a function that changes nothing give the same
  result**, when their arguments are the same and nothing that the
  function reads was written between them. `takesSmall` requires
  `isSmall(n)`, and the caller tests `isSmall(n)` first:

  ```zena
  function isSmall(n: i32): boolean {
    return n < 10;
  }

  function takesSmall(n: i32): i32 requires (isSmall(n)) {
    return n;
  }

  export function smallChecked(n: i32): i32 {
    if (!isSmall(n)) {
      return 0;
    }
    return takesSmall(n);
  }
  ```

  ```text
  smallChecked: the call of 'takesSmall': 'requires (isSmall(n))' is proved.
  ```

  The verifier does not read the body of `isSmall` for this. It needs
  only that the call in the `if` and the call in the clause return
  the same value. Four things have to hold:
  - The function assigns no field, module variable or array element
    that a caller can see, and neither does a function it calls. It
    is not `async` and not a generator.
  - Everything it reads is a field, a module variable or an array
    element. A function that calls a host function, or a function
    value, may read anything.
  - It returns one integer or boolean. A function that returns an
    object may make a new one each time.
  - The two calls have the same arguments, and no assignment or call
    between them may have written a field, module variable or array
    type that the function reads. Suppose `ledger.isOpen()` reads the
    field `#count`. After `other.bump()`, which assigns `#count`,
    `ledger.isOpen()` is another call, because `other` may be
    `ledger`.

  "The same arguments" means the same value in the source: the same
  variable, or the same expression of the same values. The verifier
  does not work out that two different expressions are equal.

  The verifier finds all of this in the function's body, and the
  function needs no marker. So an edit that makes `isSmall` count its
  calls in a module variable undoes the proof above.

  When the verifier reads the body for one of the two calls, what the
  body says holds for the other call too. After
  `let small = isSmall(3);`, what `takesSmall(3)` requires is proved,
  and the proof reads the body of `isSmall`.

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
  writesEither: 'ensures (other.count == old(other.count))' is not proved. It fails when the function is called with counter and other the same object, other.count = 134217728, where result = 0. Nothing the verifier knows rules that out.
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
    forgets `values[1]` too. A clause that needs `values[1]` is then
    proved only by reading the body of `setFirst`, where the verifier
    may read it. An array of another element type is another array,
    and is left alone.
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
- **After `new`, the verifier knows what the constructor leaves in
  each field**, for a class of the files being verified. A `new` is a
  call that can run only one function, the one the compiler makes of
  the constructor: the entries of the initializer list, and the
  statements of the constructor's body. The verifier reads it as it
  reads the body of any callee.

  ```zena
  final class Doubled {
    var value: i32;

    new(this.value) {
      this.value = this.value * 2;
    }
  }

  export function six(): i32
    ensures (result == 6)
  {
    return new Doubled(3).value;
  }
  ```

  The verifier reads a constructor only for a clause that it cannot
  prove from the constructor's `ensures` clauses, and only at the
  `new` expressions whose objects the clause uses. `zena check --verify
--verbose` then names the constructor after "is proved":

  ```text
  six: 'ensures (result == 6)' is proved. The proof read the body of 'Doubled.<constructor>'.
  ```

  Such a proof rests on the constructor's body. An edit to the body
  can undo the proof, and `zena check --verify` then reports the clause of
  `six` as not proved.

  The function that the compiler makes for a subclass's constructor
  does not contain the initializer lists and the body statements of
  the constructors of the classes above the subclass. The compiler
  makes two functions from each of those constructors, one for its
  initializer list and one for the statements of its body, and the
  subclass's function calls them. The verifier reads them by the
  rules for a call inside a body that it reads. So it reads them
  where the `new` of the subclass is written in the function being
  verified, and not where the `new` is inside a function that it
  calls. Suppose `Floor` has the field `var level: i32`, the
  constructor
  `new(start: i32) : level = start { if (this.level < 0) { this.level = 0; } }`
  and a method `reading()` that returns `this.level`, and `Raised`
  extends `Floor` with `new(start: i32) : super(start) {}`. The
  function `raisedIsThree` returns `new Raised(3).reading()` and has
  `ensures (result == 3)`. `zena check --verify --verbose` prints:

  ```text
  raisedIsThree: 'ensures (result == 3)' is proved. The proof read the body of 'Raised.<constructor>', 'Floor.<ctor-init>', 'Floor.<ctor-body>' and 'Floor.reading'.
  ```

  `Floor.<ctor-init>` is the function that the compiler made from
  `Floor`'s initializer list, and `Floor.<ctor-body>` the one it made
  from the statements of `Floor`'s constructor body.

  For a class of another package the verifier does not read the
  constructor. That package may change what its constructor stores in
  a release that changes none of the constructor's parameters or
  clauses, and a proof here must not break then. After
  `new Counter(3)` the verifier knows that the new object is a
  different object from every object the function being verified
  already had a reference to. It knows what a field of the new object
  holds only where the constructor has an `ensures` clause that says
  so, as in the next point.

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

  The constructor ran at an earlier time, so what it read of a `var`
  field, of a module variable that can change or of an array's
  element says nothing of now, and a field with `var` holds whatever
  was last written to it. A `debug requires` is not taken, since a
  release build does not check it. A `spec requires` is taken, since
  every call of the constructor has to prove it. A call in an
  initializer is known by what its callee ensures.

  The verifier does this for the classes of the files being verified.
  When `zena check --verify` is run without a path, those are the files of
  the package it is run in. Of a class of another package the
  verifier uses only the types and the clauses, such as an `ensures`
  on its constructor. A release of that package that changes no type
  and no clause then breaks no proof here. A generic class and an extension class are not read this way.
  A class with a constructor the compiler makes is: a case class, a
  class that declares no constructor, and a subclass that declares
  none.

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

- **A failure that is the same whatever an object holds is a fault.**
  Reading a field of `this`, or of a parameter whose type has no
  `null`, cannot stop a run. So a method that hands an argument on to
  a callee which requires a range for it is reported, also when it
  reads a field first. Here `bitVectorConstant` takes an `i32` and has
  `requires (width >= 1 && width <= MAX_WIDTH)`:

  ```zena
  zero(width: i32): Term {
    return this.#terms.bitVectorConstant(0, width);
  }
  ```

  ```
  Rewriter.zero: the call of 'Terms.bitVectorConstant': 'requires (width >= 1 && width <= MAX_WIDTH)' is not proved. It fails for width = -2147483519.
  ```

  The method needs the `requires` itself. Each call of it is then asked
  about in turn.

- **In a private function, such a failure is a fault only when a call
  leads to it.** Private is a top-level function that the package's
  public libraries do not export (for `zena check --verify <paths>`, the named
  files), and a method, getter or setter whose name starts with `#`.
  Code outside cannot call one, so the verifier looks at each call of
  it, with the function's body read at the call. Named `#zero`, the
  method above needs no `requires` while no call passes a width that
  breaks the clause, and `--verbose` prints:

  ```
  Rewriter.#zero: the call of 'Terms.bitVectorConstant': 'requires (width >= 1 && width <= MAX_WIDTH)' is not proved. It fails for width = -2147483519. No call of 'Rewriter.#zero' is shown to lead to that.
  ```

  A method `reset()` that returns `this.#zero(0)` makes it a fault,
  reported with the call:

  ```
  Rewriter.#zero: the call of 'Terms.bitVectorConstant': 'requires (width >= 1 && width <= MAX_WIDTH)' is not proved. The call at src/rewriter.zena:15:17, in 'Rewriter.reset', always leads to the failure.
  ```

  The verifier follows a private caller one more call up. A failure
  that is still certain in a private function two calls up is a fault,
  and so is one whose function's body is not read at a call (an
  `async` function) or whose clause is a loop's invariant: there a
  `requires` on the private function says what its calls pass. A
  `spec` clause has to be proved in the function by itself. A
  constructor is not private, and neither is a function that is used
  as a value or that a module variable's initializer calls.

## What it does not know

Each of these is a value the verifier treats as unknown, so a clause
that depends on one is reported as not proved even when it is true. The
report says when that may be the case.

- **What a loop leaves in its variables**, beyond its invariants and
  the bounds the verifier proved for its counters. After a loop, a
  variable the loop changes can be anything that its unmarked
  invariants, those bounds and its own test allow: after
  `while (i < n)`, the test gives `i >= n`.
  An unmarked invariant is relied on whether or not it was proved,
  because the program checks it. A `debug` or `static` one is relied on
  once it is proved, and not before.
- **What a call returns, beyond what its callee ensures, where the
  callee's body is not read.** That is a call through an interface, a
  call of a method that a subclass overrides, a call of a function
  value, a call of a function of another package, and a call of an
  `async` function or a generator. A callee's `debug ensures` is not
  supposed either: a release build does not check it, and a caller is
  not told whether it was proved.
- **What a call returns, beyond what its callee ensures, where the
  call is three calls down.** The verifier reads the bodies of the
  calls written in the function it is verifying, and the bodies of the
  calls inside those bodies. A call inside the body of one of those
  inner calls is the third call down, and its body is not read
  (docs/design/verifier.md, "Reading a callee's body").
- **What a call inside a callee's clause returns, where the body of
  the function called may not be read.** Suppose `takesSmall(n)` has
  `requires (isSmall(n))`, and `isSmall` is a function of another
  package. At a call of `takesSmall` the result of `isSmall(n)` is
  unknown, so the clause is proved there only when the function being
  verified also calls `isSmall` itself, with the same arguments and
  state: the two calls return the same value ("What it proves
  today"). No further question is asked about such a clause
  (docs/design/verifier.md, "Pure functions in conditions"). The same
  holds for a call inside a callee's `ensures`, whose body is never
  read.
- **That a call throws, where the callee's body is not read.** Suppose
  `mustBePositive(n)` throws unless `n > 0`, returns nothing, and has
  no clause. For a function whose body is
  `mustBePositive(n); return n;`, the first answer to
  `ensures (result > 0)` is a negative `n`. Where the verifier may
  read the body of `mustBePositive`, it then does, and the clause is
  proved. Where it may not, as for a function of another package, it
  reports the clause as failing for that `n`. The report is wrong,
  since the call throws for that `n`. Once `mustBePositive` has
  `ensures (n > 0)`, the clause is proved either way.
- **What a constructor of a class of another package leaves in a
  field**, beyond what the constructor's `ensures` clauses say. The
  author of that package says what a caller should know of such a
  field with an `ensures` on the constructor. One kind of constructor
  cannot have an `ensures` yet: the constructor of an extension class
  (#933).
- **An inherited field read through the subclass.** Suppose `Raised`
  extends `Floor`, and `Floor` declares the field `level` and a
  method `reading()` that returns `this.level`. For a `Raised`, the
  read `raised.level` is a call of an accessor that the compiler
  makes for `Raised`, and `zena check --verify` does not read that accessor's
  body yet (#1610). So the value of such a read is not known. That is
  also so when `Raised`'s constructor has
  `ensures (this.level >= 0)`, because that condition calls the
  accessor too. Until that is fixed, read the field in a method of
  the class that declares it, as `reading()` does.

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
- **Which elements a call writes, where the callee's body is not
  read or the callee writes them in a loop.** A call that may write an
  element
  of one `i32` array forgets the elements of every `i32` array, also of
  one the function made and never handed over.
- **An array's elements that are not `i32`, `i64` or references**: an
  array of bytes, of floats.
- **A `GrowableArray`'s elements**, which are in an array it holds in a
  field.
- **Strings, floats.**
