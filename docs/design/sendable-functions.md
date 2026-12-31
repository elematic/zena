# Sendable Functions

## Status

Proposal. All six steps of its
[implementation order](#implementation-order) are built. A module
variable and a
`static` field can be declared `local`
([Module state](#module-state)), and the standard library declares all
of its module state `local`. The compiler reports a use of ordinary
module state in code that a worker can run ([Reach](#reach)).
[What is built](#what-is-built) lists where that check does less than
this document describes.

The `sendable` function type is built
([The `sendable` function type](#the-sendable-function-type)): the
syntax, the four ways to get a value, the checks of what a closure
captures, the two subtype rules, and the
[representation](#representation). The check of module state runs on
every function that gets the type, so the first example below is an
error today. `run` and `map` of a `WorkerPool` take a function of a
`sendable` type, and the library type `SendableFunction<F>`, which
they took before, is removed. The error for a closure that changes an
object it captured is built too, for the writes the compiler can
trace back to the captured variable
([What the compiler checks](#what-the-compiler-checks)). A function of
a `sendable` type is a Sendable value: a channel carries one, and it
can be anywhere in a message that a value can be
([How a value of the type is used](#how-a-value-of-the-type-is-used)).

Every choice in this document is decided but one.
[Decision 4 of concurrency.md](./concurrency.md#decisions) records two
rules. A function that runs in a worker may not use a module variable
whose value can change, in its own body or in a function it calls,
unless the variable is declared as one that each instance has for
itself. And a closure that runs in a worker may not write to an object
it captured. The rows of [Decisions](#decisions) decide the rest:

- The word that declares a variable as one that each instance has for
  itself is `local`.
- The compiler finds the functions a worker calls by following calls
  from the places in the source where a function is handed over to run
  in a worker ([Reach](#reach)).
- The type of a function that can be sent is written
  `sendable (item: A) => R`, and a function of that type is a Sendable
  value.
- A function that runs in a worker may write to an object it was
  handed as a parameter.
- `let started = now()` is treated like a variable whose value can
  change, though nothing can assign it: `now` asks the host for the
  time, so each instance has its own value. The same holds for every
  module `let` whose initializer calls a function that the host
  provides ([Local and ordinary](#local-and-ordinary)).
- A closure's write to a captured object is an error when the compiler
  could follow the object from the captured variable to the write. A
  write that it could not follow compiles.

One row is open: whether to build `readonly` function types now or
when a first use needs them
([`readonly` function types](#readonly-function-types)).

## Overview

A worker is a second instance of the program, with its own copy of
every module variable ([concurrency.md](./concurrency.md#model)). This
program counts the files it hashes:

```zena
var hashed = 0;

function hashFile(path: String): Hash {
  hashed += 1;
  return hash(readFile(path));
}

let hashes = await pool.map(paths, hashFile);
console.log(`hashed ${hashed} files`); // prints 0
```

`pool` is a `WorkerPool` of `zena:worker`, and `map` runs `hashFile` in
the pool's workers. Each worker adds to its own `hashed`. The `hashed`
of the instance that called `map` stays 0, and nothing in the source
says why. The same happens when a worker reads a module variable that
the calling instance has set: the worker sees its own, which still has
the initial value.

A closure that captures a `var` has the same fault, and the compiler
already rejects it. This document proposes three things:

1. **A function that runs in a worker may not use an ordinary module
   `var`.** That covers a read and an assignment, in the function's
   own body and in every function it calls. `hashFile` above becomes
   an error at `pool.map`, and the error names `hashed`. Only the
   first instance of the program can then use `hashed`, so `hashed`
   has one value in the program. [Terms](#terms) says which `let`s the
   rule covers too.
2. **A module variable can be declared as one that each instance has
   for itself.** The task queue of `zena:async` and a table that a
   function fills on first use are meant to exist once in each
   instance. The declaration says so, here with the word `local`, and
   a function that runs in a worker may use such a variable.
3. **`sendable` is a modifier of a function type.** A function value
   has the type `sendable () => R` when the compiler has made the
   checks of this document on it, and an instance can then send it to
   another. `pool.run` takes one:

   ```zena
   run<R extends Sendable>(work: sendable () => R): Future<R>;
   ```

   A value of this type can be kept in a variable or a field, returned
   from a function, and called like any function. It replaces the
   library type `SendableFunction<F>`, which `run` took before and
   which could be neither kept nor called.

`sendable` is written only in a function type and before an arrow
function. The check of the first rule follows calls into function
declarations, methods and members of interfaces, and none of those
takes a modifier. [Reach](#reach) says how the compiler follows the
calls.

## Terms

- **Instance.** One running copy of the program's Wasm module. The
  program starts as one instance, the **first instance**, and each
  worker is another.
- **Module variable.** A variable declared at the top level of a
  library.
- **Module state.** A module variable, or a `static` field of a
  class, whose value can be different at two moments. That is every
  `var`, and a `let` whose type has something in it that can be
  assigned: a `HashMap`, a growable array, an object of a class with a
  `var` field. A `let` of a type with nothing to assign, such as a
  number, a `String` or a record of them, is a **constant** and is not
  module state. The compiler decides this from the type, and it
  already does so for the purity rules
  ([pure-functions.md](./pure-functions.md#the-rule), "state read").
  The rules of this document are about module state. Where an example
  says "module variable", the variable is a `var`.
- **Local** and **ordinary.** Module state is local when its
  declaration says that each instance has its own, and ordinary
  otherwise.
- **Sendable**, with a capital. The interface of `zena:worker` for a
  value that can be copied into a message
  ([concurrency.md](./concurrency.md#sendable-types)). A number, a
  `String` and a class that declares it are Sendable. So is a function
  of a `sendable` type, and no other function.
- **A function that crosses.** A function value that one instance
  sends, so that another instance runs its code. The closure in
  `pool.run(() => hashFile(path))` crosses.
- **Function id.** A number that the compiler gives a function. Every
  instance runs the same module, so the number names the same function
  in each. `FunctionId<F>` is the type of the id of a function of type
  `F`
  ([concurrency.md](./concurrency.md#how-a-function-reference-reaches-the-worker)).
- **Entry function.** The function that a new worker runs first. The
  program names it when it starts the worker, with a `FunctionId<F>`.
- **Crossing point.** A place in the source where a function gets a
  type that lets it run in another instance: a `sendable` function
  type, or `FunctionId<F>`. The compiler makes its checks there,
  whether or not the program sends the function later.
- **Reach.** All the code that can run in a worker.
  [Reach](#reach) says how the compiler collects it.

## The `sendable` function type

`sendable` is written before a function type:

```zena
sendable () => Hash
sendable (item: String) => Future<Hash>
```

A value of the type `sendable F` is a function that an instance can
send. Where the value was made, the compiler knew which code the
function runs and which values it captured, and it checked the
function against [the rules](#what-the-compiler-checks).

### Where a value of the type comes from

There are four ways to get one. Each of the first three is a crossing
point.

- **An arrow function written where the type is expected.** The
  argument of `pool.run` is the common case. An annotated variable, a
  field and a `return` work the same way:

  ```zena
  function hashTask(path: String): sendable () => Hash {
    return () => hashFile(path);
  }
  ```

- **An arrow function with `sendable` before it**, as `async` is
  written before one. Its type is `sendable () => Hash` here, without
  an annotation:

  ```zena
  let work = sendable () => hashFile(path);
  let hash = await pool.run(work);
  ```

- **The name of a top-level function, where the type is expected.**
  `pool.map(paths, hashFile)` passes `hashFile` for a parameter of type
  `sendable (item: String) => Hash`.
- **A value that already has the type.** A function with a `sendable`
  parameter can pass its argument on, store it, or put it in an array
  of type `Array<sendable () => Hash>`.

A value of an ordinary function type never becomes `sendable`. In
`let f = () => hashFile(path); pool.run(f)`, the type of `f` is
`() => Hash`, which does not say what `f` captured. The author moves
the closure into the call, or writes `sendable` before the arrow.

Starting a worker does not change. The function that starts one keeps
taking a `FunctionId<F>` for the entry function, and the place where a
function's name becomes a `FunctionId<F>` is a crossing point with the
same checks.

### How a value of the type is used

`sendable F` is a subtype of `F`. A `sendable () => Hash` can be
called, and it can be passed to any function that takes a
`() => Hash`. A call runs it in the calling instance, as for any
function value.

A function of a `sendable` type is a Sendable value
([row 5 of Decisions](#decisions)). It can be anywhere in a message
that a value can be: the message itself, a part of a tuple, a record
or an array, or a field of a class that declares `Sendable`. So a
channel can carry functions to a worker that is already running:

```zena
type Step = sendable (value: i32) => i32;

async function apply(steps: Own<Receiver<Step>>, results: Own<Sender<i32>>): Future<void> {
  while (let (true, step) = await steps.receive()) {
    await results.send(step(10));
  }
}

let amount = 5;
using worker = spawn(apply);
await worker.send((value) => value + amount); // `amount` is copied with the function
```

The worker sends 15 back, and the program reads it with
`worker.receive()`. The closure at `send` is a crossing point like one
at `run`, with the same three checks
([What the compiler checks](#what-the-compiler-checks)). A closure
that crosses can also capture a `sendable` function, which is copied
with the other captured values. An ordinary function type is still not
Sendable, and the error says so: "'() => i32' is a function whose type
is not 'sendable'".

The receiver gets a new function, with copies of the values the
function captured. Three things are worth knowing about those copies:

- A function value that a message reaches twice is copied once, as a
  class object is. An array of a hundred settings that all hold the
  same callback arrives as a hundred settings with one callback, and
  `===` on two of those callbacks is true as it was for the sender.
  The values the callback captured are written once too. The same
  function sent in two messages arrives as two functions.
- A class object is copied once for a message
  ([concurrency.md](./concurrency.md#sendable-types)), and that holds
  for a captured object too. After the message
  `(counter, () => counter.count)` is read, the function reads the
  count of the `counter` that arrived beside it. Two functions that
  captured the same object share one copy of it.
- An object can hold a function that captured the object, as a button
  that holds its own handler does, and both arrive that way. Such an
  object holds the function in a field that can be assigned and can be
  null, because the function is created after the object.

`run` and `map` of a pool send their function this way too, with
`encode`. `serve`, which is planned
([concurrency.md](./concurrency.md#stage-5-worker-apis)), will do the
same.

A value of one `sendable` type cannot be used as a value of another
`sendable` type: a `sendable () => Dog` is not a
`sendable () => Animal`. The message holds a function id. The
receiving instance looks the function up by the id and checks that it
has the type the receiving code names, and that check passes only for
the function's exact type.

concurrency.md has two rules for an argument whose type differs from
the parameter's, and both stay:

- An arrow function written for a `sendable () => i32` may return a
  value of a refinement type of `i32`, such as the length of a string,
  which is a `NonNegative`. The closure is compiled as a `() => i32`,
  so no subtype rule is involved.
- The name of a generic function `same<T>(value: T): T`, written for a
  `sendable (value: i32) => i32`, stands for `same<i32>`.

### What the compiler checks

The compiler checks three things.

**What the function captures.** This is checked at the crossing point,
and these rules are built today:

- Each captured variable is a `let` of a Sendable type. The other
  instance gets a copy of its value.
- A captured `var` is an error.
- A captured function value of an ordinary function type is an error,
  because only a function of a `sendable` type is Sendable. A closure
  that captured a `var` cannot get a `sendable` type, so a closure
  that crosses cannot capture and call one. It can capture and call a
  `sendable` function, whose own captures were checked where it got
  the type.
- Three kinds of closure are errors today, and each waits for more
  work in the compiler: one that captures `this`, one that captures an
  `Own<T>`, and one written in a generic function.

**Which module state a worker can use.** No body in the
[reach](#reach) reads or assigns ordinary module state. This is new.
[Module state](#module-state) and [Reach](#reach) describe it.

**What the function writes.** A closure that crosses may not write to
an object that it reaches from a captured variable, through any number
of fields, in its body or in a function it calls. The worker would
change its copy, and the object in the instance that sent the closure
would stay as it was. The rule is decided
([concurrency.md](./concurrency.md#closures-that-cross)):

```zena
let totals = new GrowableArray<i32>();
await pool.run(() => {
  totals.push(hashFile(path)); // error: the worker's copy of `totals` grows
});
```

The error is at the closure. It names the captured variable and the
calls that lead to the write: "This closure crosses to another
instance, and it calls 'push', which writes an element of an array.
That writes to an object the closure reached from 'totals', which it
captured."

The check is built
([open-captured-writes.zena](../../packages/compiler/src/lib/codegen/ir/open-captured-writes.zena))
for the writes that the compiler can trace back to a captured
variable. It looks at each closure that crosses and captured
something. For every assignment to a field or to an array element, in
the closure's body and in the functions the body calls, it works out
where the body got the object that is assigned to. The assignment is
an error when the object came from a captured variable by these steps:

- a read of a field, of an array element, or of a part of a tuple or a
  record;
- a cast, and a `for`-in over an array or a collection;
- a local variable, including one that holds either of two objects
  after an `if`;
- a call that takes the object, as its receiver or as an argument. The
  compiler goes on in the function that is called, to any depth. For a
  call through an interface it goes on in the method of every class of
  the program that implements the interface;
- the result of a call, when the function returns an argument or an
  object it read out of one, as a lookup in a map does;
- a closure that the body creates. The compiler treats the new closure
  as called, and goes on from the variables that the new closure
  captured.

An object that came from a captured variable in another way is not
traced, and a write to it compiles: the worker changes its copy and
nothing says so. These are the known cases:

- A callback writes through its own parameter:
  `items.map((item) => { item.count += 1; return item; })` for a
  captured `items`. `map` calls the callback through the parameter
  that holds it, and the compiler does not trace an object into a
  call of that kind. So it does not know that `item` is an element of
  `items`.
- The closure puts a captured object into an object or an array that
  it made, reads the object back out, and writes to it.
- The closure hands a captured object to a function value that it did
  not create, such as one it read from a field, and that function
  writes to the object.
- The closure assigns a captured object to a local `var` inside a
  `try`, and writes to the object through that variable. A local
  variable that is assigned inside a `try` is not traced.

So every error is for a write that the compiler traced from the
captured variable to the assignment. Where a local variable holds
either of two objects after an `if`, and one of them came from a
captured variable, a write through it is an error whichever branch
the program takes. Some writes to a captured object are not errors.
[Decision 9](#decisions) is to report only what was traced, and not
every write that the compiler cannot rule out.

One cost of forbidding these writes is known: a closure that sorts
the array it captured and returns it is an error, and the author has
to call a function that returns a sorted copy.

A write through a parameter of the function that crosses compiles
([decision 6](#decisions)). In
`pool.map(buffers, (buffer) => fill(buffer))`, each worker fills its
own copy of a buffer, and the arrays in `buffers` stay as they were.
That write is lost as a write through a captured variable is. The
decision rests on what a person reading the program expects. A
captured variable has the name of a variable a few lines above the
closure, and the reader expects a write to it to show in that
variable after the call. A parameter is a new name for a value that
the function was handed, and the reader has no such variable in
view. Forbidding the write would also make a
top-level function an error at `pool.map` whenever it writes to its
parameter.

### What is built of the type

The type checker has the type as the sections above describe it
([sendable-function.zena](../../packages/compiler/src/lib/checker/sendable-function.zena)):
the syntax, the four ways to get a value, and both subtype rules. The
checks of what a closure captures, and the check of module state
([Reach](#reach)), run wherever a function gets the type, and so does
the check of what a closure writes. Four choices were made while
building:

- **`sendable` is not a reserved word.** The parser reads it as a
  modifier only before a function type and before an arrow function.
  It tells `sendable (x) => x` from a call `sendable(x)` by the `=>`
  after the closing parenthesis. `let sendable = 1` and a call
  `sendable(1)` mean what they did.
- **The result type of an arrow with `sendable` before it is widened**
  as the type of an unannotated `var` is. The arrow function
  `sendable () => 1` has the type `sendable () => i32`. One `sendable`
  type is not a subtype of another, so an arrow whose result type was
  the literal type `1` would fit no parameter.
- **A closure written as an argument is checked after the call has
  chosen its signature.** A call picks an overload and infers type
  arguments before it gives its arguments their types. While it does
  that, a closure or a top-level function's name of the type
  `() => i32` counts as a value for a parameter of the type
  `sendable () => i32`, whatever the closure captures. The captures
  are checked once the signature is picked, when the parameter it has
  is `sendable`. Between `f(work: sendable () => i32)` and
  `f(work: () => i32)`, a closure written as the argument takes the
  first, which is the more specific one because `sendable F` is a
  subtype of `F`, and a variable that holds a function takes the
  second. A closure that captures a `var` is then an error at the
  first: the call does not go back to the second.
- **A program cannot test for the type.** `value is sendable () => i32`
  and the same with `as` are errors, and so is a pattern that names the
  type. A function value records that it has a `sendable` type and how
  it is called, and not which `sendable` type it has
  ([Representation](#representation)). So the test would answer yes
  for a function that was made as a `sendable () => NonNegative`,
  since a `NonNegative` is held as an `i32`, and one `sendable` type
  is not used as another. A test in a generic function, `value is T`,
  cannot be an error where it is written, because `T` stands for a
  `sendable` type only in some of the function's uses. With
  `sendable () => i32` for `T` it answers yes for that function, and
  no for a function of the type `() => i32`. A cast to such a `T`
  gives the function the type `sendable () => i32`, and a pool still
  runs it
  ([sendable_recast_test.zena](../../packages/stdlib/tests/worker/sendable_recast_test.zena)).
  So the test written with the type could be allowed with the same
  answers. It stays an error because nothing has needed it.

## Module state

### Local and ordinary

Module state is ordinary unless its declaration says `local`:

```zena
var hashed = 0; // ordinary

local var queue: TaskQueue | null = null; // each instance has its own
local let interned = new HashMap<String, Symbol>();
```

Both kinds are compiled the same way, and at run time every instance
has its own copy of both. The word changes what the compiler accepts:

- Code that runs in a worker can use a variable declared `local`. It
  uses the variable of the instance it runs in.
- Code that runs in a worker cannot use ordinary module state. So only
  the first instance uses it, and it has one value in the program.

`local` is for state that belongs to an instance by design:

- The state of a library that every instance runs for itself. The task
  queue of `zena:async` is one case. Every `await` uses it, and each
  instance schedules its own tasks.
- A value that a function computes on first use and keeps. The case
  mapping tables of `zena:core` are filled that way. Each instance
  fills its own, with the same contents.
- A cache for each worker. A parser that runs on a pool can keep a
  table of interned names in each worker.

A `static` field of a class takes the word in the same way:
`static local var`.

A program with no crossing point is not checked, and its module
variables need no word. Nothing makes the author of a package write
the word either, when the package has no crossing point of its own. A
program that calls the package from a worker then gets the error, so a
package that is meant to be used from workers marks the state that
each instance should have.

A `let` of a value that cannot change can still differ between
instances ([row 7 of Decisions](#decisions)). A module `let` is
initialized in each instance, when the instance first reads it.
`let started = now()` holds a number, so it has nothing in it to
assign, and each instance has its own time in it. `now` is a host
function: the host provides it, and it can answer each instance
differently. So a module `let`, or a `static` field, of a value that
cannot change counts as module state when its initializer calls a host
function. The call can be in the initializer, in any function that the
initializer leads to, or in the initializer of a variable that one of
them reads. Code that runs in a worker can read such a `let` only when
it is declared `local`:

```zena
let started = now();

function elapsed(): i64 {
  return now() - started;
}

// error: 'elapsed' crosses to another instance, and it reads
// 'started', whose initializer calls 'now', which is a host function.
// Each instance has its own 'started'. Declare it 'local let' if that
// is meant.
await pool.run(elapsed);
```

Every other `let` of a value that cannot change stays a constant.
`let limit = square(64)` computes the same number in every instance,
and any code may read it.

Three things an initializer can lead to do not count:

- **A use of `local` state.** `let shout = 'abc'.toUpperCase()` is the
  same string in every instance, and `toUpperCase` builds its tables
  in a `local` variable the first time it runs. The standard library
  has many such caches and scratch buffers, and the compiler cannot
  tell one from a `local` variable that the value depends on. So
  `let first = requests`, where `requests` is a `local var`, is not
  reported, though each instance reads its own `requests`.
- **A host function whose result depends on its arguments alone.** On
  a JavaScript host the string operations are functions of the host.
- **Creating an `Error`.** On some targets an error asks the host for
  a stack trace when it is created. An initializer that can throw is
  still a constant.

Kotlin/Native's first memory model had the same two kinds. A top-level
variable could be used only from the main thread unless it was
annotated `@ThreadLocal`, and a use from another thread failed when
the program ran.

### The error

The error is reported at a crossing point. It names the variable, and
the calls that lead to it when there are any. For the overview's
program, and for the same program with a closure:

```
main.zena:8:35: 'hashFile' crosses to another instance, and it assigns
the module variable 'hashed'. Each instance has its own 'hashed'.
Declare it 'local var' if that is meant.

main.zena:8:32: This closure crosses to another instance, and it calls
'hashFile', which assigns the module variable 'hashed'. Each instance
has its own 'hashed'. Declare it 'local var' if that is meant.
```

The compiler already writes such a chain of calls in another error:
the one for a `spec` clause that calls a function which changes
something
([open-effects.zena](../../packages/compiler/src/lib/codegen/ir/open-effects.zena)).

When the variable is in a package that the author cannot change, the
function cannot run in a worker. That is the right answer when the
package relies on one value for the whole program. When the package
means the variable as a cache, the fix is the word `local` in the
package.

### The standard library and the compiler

The standard library declares all of its module state `local`: 45
module `var`s, 38 module `let`s and one static field. Most are in
libraries that a worker's code uses: the task queue and the current
scope of `zena:async`, the stream state of the WASI layer, the output
streams of `console`, the preopened directories of `zena:fs`, the case
mapping tables, the step counter of `zena:regex`. Each is state that an
instance keeps for itself. The `let`s are mostly tables: an array of
constants that the type system lets a program assign into, such as the
round constants of SHA-256, or an object that every instance builds in
the same way, such as `console`.

[module-state.zena](../../packages/compiler/src/dev/module-state.zena)
prints the module state that a library declares without the word. It
is how the list was made, and it prints nothing for the standard
library now.

The compiler's library sources declare 61 module `var`s in 15 files.
Its `let`s have not been counted. The compiler is planned to run its
front end on workers
([concurrency.md](./concurrency.md#the-compiler-as-a-client)). When it
does, each variable that the workers' code uses has to be read, to
decide whether it gets the word or the code changes.

The bootstrap compiler has to accept the word before the standard
library can use it, so the word is added in one change and used in the
next ([bootstrapping.md](./bootstrapping.md)).

## Reach

The **reach** is all the code that can run in a worker. The compiler
collects one reach for the program. It starts with the body of every
function at a crossing point and adds, until nothing new is found:

1. the body that a call in the reach names. A call of a function by
   its name names one body, and so does a call of a method that no
   subclass can override. A constructor, a field's initializer, a
   getter, a setter and an operator are bodies that a call names in
   the same way;
2. the body of each closure that a body in the reach creates, and of
   each function that a body in the reach uses as a value;
3. for a call through an interface, or of a method that a subclass can
   override: that method in each class that a worker can have an
   object of;
4. the initializer of each module variable that a body in the reach
   reads.

For rule 3, a worker can have an object of a class in two cases:

- A body in the reach constructs one.
- One can arrive in a message. Code in a worker reads a message as a
  value of a type that the source states: the type of a variable that
  a closure captured, a parameter type of a function that crosses, or
  the item type of a channel. The classes that can arrive are the
  classes that a value of that type can hold: the type's own class,
  the classes of its fields, and so on through their fields. For an
  interface that extends `Sendable` they are the classes of the
  program that implement it.

A read or an assignment of ordinary module state in any of these
bodies is the error. The compiler reports it at the first crossing
point from which it found a chain of calls to the body. For a body
that rule 3 added, the chain ends with the call through the interface.

### Calls through function values and interfaces

A call of a function value adds nothing to the reach by itself. Take a
closure that crosses and maps over an array:

```zena
pool.run(() => lines.map((line) => line.trim()));
```

`map` calls its parameter, and the body of `map` does not say which
function that is. The reach still has the function's body. Every
function value in a worker got there in one of two ways. Either code
that ran in the worker created it, and then rule 2 added its body:
here the outer closure creates `(line) => line.trim()`. Or it arrived
in a message as a `sendable` function, and then its body was a
starting point of the reach. A function value cannot arrive in any
other way, because an ordinary function is not Sendable.

The same holds for objects. An object in a worker was constructed by
code that ran in the worker, or it was built from a message, and rule
3 counts the class in both cases. So a `for` loop over a `HashMap`
calls the iterator of `HashMap`, and the reach has that method.

The reach is one for the program because a worker runs many functions
that crossed, one after another, and they can share objects. Suppose
one call stores an object in a `local` variable, and a later call
reads the variable and calls a method of the object through an
interface. The class was constructed by the first call's code, and the
method is called by the second's. With one reach, both are in it.

One reach costs two things. An iterator class that only one pool's
code constructs counts for every loop through an interface in every
worker's code, so an error can name a method that the worker in
question never calls. And a function at a crossing point is checked
even when the program never sends it.

The argument of this section is why the design has no `sendable`
modifier for a function declaration, a method or an interface member.
[pure-functions.md](./pure-functions.md) needs `readonly` on an
interface member for a similar check, because a function that promises
to change nothing can be handed any object by its caller. A worker has
only the objects and functions that code in the reach made or that a
message brought, and the reach accounts for both.

A function that crosses can call a host function, which is a function
that the program imports from the runtime, such as the one that reads
a file. A host function has no body in the program, and it acts on the
instance that calls it: a worker that reads a file uses its own
descriptors.

### Where the check runs

The check needs the bodies of every library that the reach touches. It
runs after every library of the compilation has been type-checked, as
the check of `spec` clauses does. Both work on the form that the
compiler turns a checked body into before it generates code. For each
function in that form the compiler already records which module
variables the function and the functions it calls read and assign,
with the call that explains each one
([open-writes.zena](../../packages/compiler/src/lib/codegen/ir/open-writes.zena)).

`zena check` on a library collects the reach with the classes that the
library and its imports have. A build of a program collects it again
with the whole program. So a program can get an error at a crossing
point inside a package it depends on. Suppose the package sends a
value of a Sendable interface to a worker and calls a method on it
there, and the program has a class that implements the interface with
a method that uses ordinary module state. The error then names the
program's method and variable. A design with a declared promise would
report this at the program's class
([A promise in signatures](#a-promise-in-signatures)).

A closure written in a generic function is not supported yet. When it
is, the closure has a body for each set of type arguments that the
program uses, and each of those bodies is a starting point of the
reach.

### What is built

The check is `workerStateUses` in
[open-worker-reach.zena](../../packages/compiler/src/lib/codegen/ir/open-worker-reach.zena).
It is the last step of type-checking a program (`checkWorkerReach` in
[compiler.zena](../../packages/compiler/src/lib/compiler.zena)), after
the check of `spec` clauses, and it runs only when the program imports
`zena:worker` or gives a function a `sendable` type. `zena check`, a build and the editor all type-check a
program this way, so all three report the error. A library that has an
error of another kind is not searched for crossing points until that
error is fixed.

The check collects the reach by the four rules above. It differs from
what this document describes in two places:

- A crossing point is a place where a function gets a `sendable`
  type, or an argument for a `FunctionId<F>` parameter. The check
  looks for
  crossing points in the functions of the program's own libraries and
  in every function that those functions call, directly or through
  other calls. It does not look in a function of a package that
  nothing in the program calls.
- The classes that can arrive in a message are taken from these types:
  the parameter types and the result type of the function that
  crosses, the types of the variables that a closure captured, and the
  type arguments of a class or interface of `zena:worker` that a body
  in the reach names. A body that names `Receiver<Job>` gives `Job`. A
  type parameter among these types gives no class. So when a generic
  function reads a `T` from a channel and calls a method on it through
  an interface, the reach can lack that method of the class that `T`
  stands for, and a use of module state in the method is then not
  reported.

A body in the reach is read with its `debug` clauses and without its
`spec` clauses, because a `spec` clause never runs.

The rule about a `let` whose initializer calls a host function
([Local and ordinary](#local-and-ordinary)) needs a second search. The
reach does not say which of its bodies an initializer leads to. Code
that runs in a worker may call a host function anywhere, so a body in
the reach that calls `now` may have nothing to do with an initializer.
So for each initializer in the reach that belongs to a `let` or
`static` field of a value that cannot change, declared without
`local`, the check collects the bodies that this one initializer leads
to. It uses the same four rules, and for rule 3 it counts only the
classes that those bodies create objects of. It leaves out the
constructors of `Error` and its subclasses. When one of the collected
bodies calls a host function, the read of the `let` that brought the
initializer into the reach is an error, reported at the crossing point
like any other use of module state.

The compiler leaves the body of a standard library function unchecked
until something needs it, and `zena check` needs few of them. The
reach check needs every body it walks. So `zena check` on a program
that uses workers now type-checks the standard library bodies that the
workers' code leads to. A build type-checks those bodies anyway. For
[mandelbrot.zena](../../examples/workers/mandelbrot.zena) the reach
check takes about as long as the rest of the type check, and about a
tenth of the time of a build. The module that the build writes has the
same bytes with the reach check and without it.

[open-writes.zena](../../packages/compiler/src/lib/codegen/ir/open-writes.zena)
already computes, for each function, the module state that the
function and everything it calls can read and assign. The reach check
does not use that result. For a call through an interface,
`open-writes.zena` counts the method in every class of the program,
and rule 3 counts only the classes that a worker can have an object
of. So the reach check walks the bodies itself. For each body the
compiler keeps a list of the functions, variables and classes that the
body names
([open-summary.zena](../../packages/compiler/src/lib/codegen/ir/open-summary.zena)),
and the walk reads those lists.

## Representation

This section describes what is built. What it costs in code size and
in time is not measured.

A function value is a closure: a struct with a function reference and
a context that holds the captured values
([closure-dispatch.md](./closure-dispatch.md)). A value of a
`sendable` type is a struct with two more fields, and its struct type
is a subtype of the closure's. The fourth field is a number, described
below. The third field is a reference to the function's **writer**, a function that the compiler makes for each
closure and each top-level function that gets a `sendable` type. The
writer takes the context and a message, and writes three things to the
message ([concurrency.md](./concurrency.md#closures-that-cross)):

1. the function id of a function of `zena:worker` that reads the rest
   in the other instance;
2. the function id of the closure's **maker**, the function that
   builds the closure again in the other instance from the captured
   values;
3. the captured values, which it reads from the context.

A call reads the function reference and the context, as for any
closure. Code that holds the value as an ordinary function type does
not know about the two fields after them.

`encode<T>` writes a function that is somewhere in a `T` by calling
the function's writer. `decode<T>` reads one with
`$messageReadFunction<F>` of
[message.zena](../../packages/stdlib/zena/worker/message.zena). That
function reads the two ids and calls the function that the first id
names, with the second id and the message. The called function reads
the captured values and calls the maker, which it finds by the second
id. The compiler makes one
copy of `$messageReadFunction` for each `sendable` type that the
program reads from a message.

The captured values are not written with `encode` and read with
`decode`, because of what those two do last. A message with class
objects in it has **late parts**: fields and array elements that are
left out where they occur and written after the value, so that objects
which point at each other can cross
([concurrency.md](./concurrency.md#cycles)). `encode` writes a value
and then every late part that waits, and `decode` reads in the same
order. Take a message with a folder in it, whose late field `parent`
waits to be written, and after the folder a button with a field that
holds a function. The function captured a counter. If the function's
writer called `encode` for the counter, that call would write the
counter and then the folder's `parent`, in the middle of the button's
fields. The reader makes an object when it has read the object's
fields, so it would read `parent` before it has made the button, and
`parent` may point at the button.

So message.zena has `encodePart` and `decodePart`, which write and
read one value and leave the late parts to the `encode` or `decode`
that the program called. Only message.zena can call them. The writer
does its writing in a function of message.zena, which calls
`encodePart`, and the function that the first id names calls
`decodePart`. Written this way, the captured values belong to the
message around the function. An object is copied once for a message,
so a captured object that the message holds in another place is copied
once.

A top-level function passed by name becomes a closure with an empty
context. It has a maker too, which takes no values, and its writer
writes none.

The captured values are stored once, in the context. They are copied
when the function is written to a message, and not when the closure
is created.

A function value that a message reaches twice is written once, in the
way a class object is ([concurrency.md](./concurrency.md#sendable-types)).
The writer of the message gives each function value it writes a
number, and the value keeps the number in its fourth field. When
`encode` comes to a value whose number the message already has, it
writes the number and nothing else, and `decode` gives the function it
made for that number. The field costs no memory on Wasmtime, which
rounds the size of an object up to 16 bytes: the struct is 32 bytes
with it and without it.

Three things differ from the sketch this section had before the type
was built:

- The third field is the writer itself. The sketch had a description
  object there, with the maker's id and the writer in it. The writer
  knows the maker's id, so the object would hold nothing more.
- A top-level function has a maker. The sketch sent the function's own
  id. With a maker, the instance that receives a function gets a value
  of the `sendable` type in the same way for a name and a closure.
- The makers and writers exist only in a program that has
  `zena:worker` in it, because the writer calls a function of that
  library. In a program without it, a function can still get a
  `sendable` type, and the third field of its value is null. Nothing
  in such a program can send the function.

## `readonly` function types

A function type cannot say that a function is read-only, as it cannot
say today that a function can be sent. A function declaration and a
member can be declared `readonly`, which promises that a call changes
nothing that existed before it. For a call that can run only one body,
the compiler works the answer out from the body without a declaration.
An ordinary function type makes no promise, so a read-only function
cannot call a function value
([pure-functions.md](./pure-functions.md#open-questions), "Function
types").

The syntax and the conversions proposed above for `sendable` work for
`readonly` too:

- `readonly (item: T) => boolean` is a function type.
- An arrow function written where that type is expected is checked as
  a read-only body and has the type. So is an arrow with `readonly`
  before it.
- The name of a function that is read-only converts where the type is
  expected.
- `readonly F` is a subtype of `F`, and a value of an ordinary function
  type never becomes `readonly`.
- A type can have both modifiers: `readonly sendable (item: T) => R`.

The check differs. A read-only function runs in the same instance as
its caller, and the caller can hand it any function value. So the
argument of [Reach](#reach) does not hold for it, and a read-only
function that calls its parameter needs the promise in the parameter's
type:

```zena
readonly function all<T>(items: Array<T>, test: readonly (item: T) => boolean): boolean
```

`all` cannot be given an arrow that writes. That suits a function
that contract clauses call. It does not suit `map` and `filter`, which
take any function. The compiler has the body of `map`, so at each call
of `map` it could treat the call as read-only when the function passed
to it is. pure-functions.md has not decided that, and this document
does not either.

Recommendation: build `sendable` first, because workers need it now.
Add `readonly` function types with the same parser and conversion code
when a contract clause has to pass an arrow function to a read-only
function.

## Isolated functions

[isolated-functions.md](./isolated-functions.md) proposes a type
`Isolated<Target, Fn>` for a function that runs somewhere else: on a
worker, on the ZenaFX window thread, as a shader or as a macro. Its
open questions ask whether the type is written as a generic type or as
a modifier of a function type, and they give `sendable (x: T) => R` as
an example.

This document is the worker case of that proposal, written as a
modifier. If the general type is built too, `sendable F` is another
way to write `Isolated<Worker, F>`, and the rules here are the rules
of the `Worker` target: a captured variable is a `let` of a Sendable
type, a module variable is local or a constant, and host functions are
allowed. That proposal left open whether a worker function may use
module variables. This document answers it.

## Alternatives considered

### A promise in signatures

`sendable` would also be written on function declarations, on methods
and on interface members, as `readonly` is. There it would mean that
the function uses no ordinary module state. A call through an
interface would be allowed in a worker only when the member says
`sendable`, and every class that implements the member would be held
to it.

This reports an error at the class that breaks the promise, and a
package's public promise is in its source.

It costs a modifier on almost every member of the standard library's
interfaces, starting with `Iterator.next`, since a `for` loop over
anything but an array calls it. A function that calls its parameter
needs more. `map` would have to take a `sendable (item: T) => U` to be
callable in a worker, and then `map` could no longer take an ordinary
closure. So the signature of `map` would have to say that `map` keeps
the promise when its argument does, and so would the signature of
every interface member that takes a function. pure-functions.md
considered signatures that track what a function does, and turned them
down because they change every function type and most of the standard
library's signatures.

[Reach](#reach) gives the same guarantee without the modifier. The
promise can be added later for the boundary of a package, if errors
reported inside a dependency turn out to be a problem.

### The rule on the variable alone

Under this alternative every module variable that a program with
workers uses would have to carry a word, and the compiler would not
check which functions use it.

Rust works this way. It checks what a closure captured before a thread
runs it, and it has no rule for the functions that the closure calls.
Its rule for a global is on the variable: a `static` has to be safe to
share between threads, and a variable for each thread is declared with
`thread_local!`. Swift 6 also puts its rule on the variable.

In Rust a `static` is one variable that every thread sees, so the rule
on it has something to protect. Zena has no shared variable. Every
module variable is one per instance, and a word on it could only
repeat that. `hashFile` in the overview would still compile and still
count in each worker. In this design the check of the reach is what
makes an ordinary variable different: no worker can use it.

### Module variables allowed

Each instance has its own module variables and the compiler says
nothing. Dart's isolates and JavaScript's workers do this, and it is
what concurrency.md recommended before. A cache for each worker needs
no word. It was decided against because the overview's program
compiles and prints 0.

### A check of the body only

The compiler would reject a function that crosses when its own body
names an ordinary module variable, and would not follow calls. That is
a small change to the capture check. One helper function defeats it:
`() => bump()` compiles when `bump` assigns the variable. An author
who passes the check by accident is told that the code is safe when it
is not.

### A decorator

`@sendable` before an arrow function could mark a crossing point. A
decorator cannot be written in a type, so a parameter, a field and a
result would still need a type for a function that can be sent. The
other promises that a caller sees, `async` and `readonly`, are
keywords, and `sendable` follows them.

### A generic type

The library type `SendableFunction<F>`, which `run` and `map` took
before the `sendable` type was built, could have stayed as the
surface, with the check of module state added where a function became
one. It was a type, so a signature could say that a parameter takes a
function that can be sent. What it lacked is the subtype relation: a
`SendableFunction<F>` could not be called, and it could not be passed
where an `F` is expected. A value of it could only be made by writing
a closure or a function's name as an argument.

### Every closure sendable when it can be

Rust infers `Send` for every closure from what it captures. The
compiler could give every arrow function that passes the checks a
`sendable` type without being asked. Each such closure needs a maker
and a function that writes its captured values, which is code that
most closures would never use. The checks would also run for every
closure in every program.

## Decisions

The first option of each row is the decision where the row is decided,
and the recommendation where it is not. Every row but row 8 is
decided, and the sections above describe the first option of each.
The decided rule for a write through a captured value has no row here:
it is part of decision 4 of concurrency.md. Row 9 is about how much of
it the compiler enforces.

| #   | Question                                                        | Options                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | --------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | What code that runs in a worker may do with module state        | **It may not read or assign ordinary module state, in the body of a function that crosses or in anything that body calls.** / Only the body is checked: one helper function defeats it. / Module variables are allowed: lost writes compile.                                                                                                                                                                                                                                                                                                                                                                                |
| 2   | How the check treats a call whose target the body does not name | **By reach: every function value and object in a worker was made by code in the reach or came in a message.** No modifier on declarations or interface members. / A declared promise, `sendable` on interface members and on the types of function parameters: errors at the class that breaks it, and a modifier on most interface members.                                                                                                                                                                                                                                                                                |
| 3   | How a program writes the type of a function that can be sent    | **A modifier of a function type, `sendable (item: A) => R`,** a subtype of the ordinary type, with `sendable` before an arrow for a value that has no annotation. / The library type `SendableFunction<F>` that `run` took before. / Only the generic type `Isolated<Worker, F>` of isolated-functions.md, with no modifier.                                                                                                                                                                                                                                                                                                |
| 4   | The word for module state that each instance has its own of     | **`local`**, after "thread-local": `local var`, `local let`, `static local var`. It can be misread as a variable inside a function. / `worker var`: the first instance has one too, and it is not called a worker. / A decorator, `@local`.                                                                                                                                                                                                                                                                                                                                                                                 |
| 5   | Whether a `sendable` function is a Sendable value               | **Yes.** A channel carries one, a record or a class holds one, and a closure that crosses captures one. / No: a function crosses only through `zena:worker`'s own functions, `run` and `map`.                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 6   | A write through a parameter of a function that crosses          | **Allowed.** A parameter is a new name for a value the function was handed, and a top-level function that writes to its parameter can be passed by name. / An error, as a write through a captured value is: the write is lost in the same way.                                                                                                                                                                                                                                                                                                                                                                             |
| 7   | A module `let` whose initializer calls a host function          | **It counts as module state,** so worker code reads it only when it is `local`. / It is a constant when its type is: `let started = now()` then has a different value in each instance and nothing says so.                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 8   | When `readonly` function types are built                        | **After `sendable`, when a contract clause has to pass an arrow function,** with the same syntax and conversion rules. / Together with `sendable`. / Not at all: a read-only function stays unable to call a function value.                                                                                                                                                                                                                                                                                                                                                                                                |
| 9   | Which writes through a captured value are errors                | **The writes the compiler traced from the captured variable** ([What the compiler checks](#what-the-compiler-checks)). Every error is for a traced write, and some writes to a captured object compile. This is what is built. / Every write, unless the compiler can show that the object written to was made by the closure. No write to a captured object compiles, and some closures that write only to their own objects are errors: one that calls a function value it did not create, which the compiler has to assume writes to a captured object, and one that fills a list it read back out of an object it made. |

## Implementation order

1. Parse `local` on a module variable and on a `static` field, and
   record it on the declaration. Nothing is checked yet. Then the
   checked-in bootstrap compiler is replaced by one that knows the
   word ([bootstrapping.md](./bootstrapping.md)). This step is built.
2. Write `local` on the module state of the standard library. This
   step is built.
3. The check of the reach, at the places that were crossing points
   before step 4: an argument for a parameter of the library type
   `SendableFunction<F>` and an argument for a `FunctionId<F>`
   parameter. The error has the chain
   of calls. This step gives the overview's program its error, and it
   does not depend on the steps after it. This step is built
   ([What is built](#what-is-built)).
4. The `sendable` function type: the syntax, the type and its two
   subtype rules, the four ways to get a value, and the
   representation. `run` and `map` take it, and `SendableFunction<F>`
   is removed. This step is built
   ([What is built of the type](#what-is-built-of-the-type),
   [Representation](#representation)).
5. The error for a write through a captured value. This step is built
   for the writes the compiler can trace
   ([What the compiler checks](#what-the-compiler-checks)).
6. A `sendable` function as a Sendable value. This step is built
   ([How a value of the type is used](#how-a-value-of-the-type-is-used),
   [Representation](#representation)).

Each step lands with tests under `tests/language/`, and steps 3 to 6
with changes to the language reference and the website.
