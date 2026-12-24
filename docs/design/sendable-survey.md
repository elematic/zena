# Sendable Types in Other Languages

## Status

A survey of how other languages decide what a program may send to
another thread, actor or process, and a recommendation for Zena's
workers. The recommendation makes three choices, which are decisions
14 to 16 in the
[table of decisions in concurrency.md](./concurrency.md#decisions).

- Decision 14 is made as recommended, and built: a class is Sendable
  only when it declares `Sendable`. Case classes with no `var` field
  and error classes are the exceptions.
- Decision 15 is made, and not as recommended. The recommendation was
  no warning for a Sendable class whose objects can change. The
  decision is a lint rule that a program turns on, which is not written
  yet ([#1980](https://github.com/elematic/zena/issues/1980)).
- Decision 16 is made as recommended, and not built: a handle to a
  remote object holds a copy of a field that is never assigned again,
  and has no field that it reads from the object without `await`.

Each statement about another language was read in the source that is
linked after it.

## Overview

A Zena program can run a function in a **worker**: a second instance of
the program on another thread ([concurrency.md](./concurrency.md)). Two
instances share no memory, so a value that is sent to a worker is
copied. The instance that started a worker is its **parent**. A type
whose values can be sent is **Sendable**.

The survey asks how a class should become Sendable. Zena's first rule
let the compiler find out by itself for a `final` class of a program:
the class was Sendable when all of its fields were, and its declaration
did not mention `Sendable`. Only a class that other classes can extend,
and a class of the standard library, had to say so.

That rule accepted this program:

```zena
final class Log {
  lines = new GrowableArray<String>();

  add(line: String): void {
    this.lines.push(line);
  }
}

final class Job {
  path: String;
  log: Log;
  new(this.path, this.log);
}

async function hashFiles(
  jobs: Own<Receiver<Job>>,
  hashes: Own<Sender<String>>
): Future<void> {
  while (let (true, job) = await jobs.receive()) {
    job.log.add(`hashing ${job.path}`);
    await hashes.send(sha256(await readFile(job.path)));
  }
}

let log = new Log();
using worker = spawn(hashFiles);
await worker.send(new Job('README.md', log));
```

`spawn` starts a worker that runs `hashFiles`. What the parent sends
with `worker.send` arrives on the function's first parameter, `jobs`,
and what the function sends on `hashes` goes back to the parent.

The author of `Job` gave it a `Log` to write to. The worker receives a
copy of the `Job`, and with it a copy of the `Log`. The line the worker
adds is in the copy, and the parent's `log` stays empty. Nothing in the
program says that a `Log` is copied. Neither class mentions `Sendable`,
and a `Log` is in the message only because `Job` has a field of that
type. The compiler now rejects the program, because `Job` does not
declare `Sendable`
([A class declares `Sendable`](#a-class-declares-sendable)).

The survey was made to answer three questions about this:

1. Should a class have to declare that it is Sendable?
2. Should the compiler or the linter warn about a Sendable class whose
   objects can change, such as a class with a `var` field?
3. A program also needs objects that are not copied: an object that
   stays in its instance while other instances call it. What should
   such an object be called? Another instance can call one of its
   methods and await the result. Can it do anything else with the
   object?

## What each system does

Three things were asked of each system: how a type comes to be one that
can be sent, what sending does to a value, and what a program holds in
place of an object that stays where it is.

Some words in the table. Sending **copies** a value when the receiver
gets a second one, **moves** it when the sender cannot use it
afterwards, and **shares** it when both sides then hold the same
object. A **frozen** object, in E, Agoric and Ruby, is one whose fields
can no longer be assigned. An **actor**, in Swift, Pony and
Orleans, is an object that other code holds a reference to and calls
asynchronously, and that runs one call at a time.

| System                   | A type can be sent when                                                                          | Sending a value                                                              | For an object that stays, it has      |
| ------------------------ | ------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------- | ------------------------------------- |
| Rust                     | All of its parts can: the compiler decides                                                       | Moves it                                                                     | Nothing the survey found              |
| Swift                    | A struct that is not public: the compiler decides. A class, and most public structs: it declares | Copies a struct, shares an object of a class; a `sending` parameter moves it | An actor                              |
| Pony                     | The reference to the value says so, where it is used                                             | Moves an `iso`, shares a `val`                                               | An actor, held as a `tag`             |
| Dart                     | It is not one of a few listed classes, and has not opted out                                     | Copies it; shares what cannot change                                         | A `SendPort`                          |
| JavaScript               | It has no function and no DOM node in it                                                         | Copies it, without its class; moves a buffer when asked                      | With Comlink, a value given `proxy()` |
| Java RMI                 | It declares `Serializable`, or a class above it does                                             | Copies it                                                                    | A class that implements `Remote`      |
| .NET remoting            | It declares `[Serializable]`                                                                     | Copies it                                                                    | A subclass of `MarshalByRefObject`    |
| Orleans                  | It declares `[GenerateSerializer]`                                                               | Copies it, also between two actors on one machine                            | A grain, held as a grain reference    |
| E                        | Its author makes it pass-by-copy, and it is frozen                                               | Copies it                                                                    | Every other object                    |
| Agoric                   | It is a frozen record of data                                                                    | Copies it                                                                    | An object made with `Far()`           |
| Erlang                   | Always                                                                                           | Copies it                                                                    | A process, held as its identifier     |
| Ruby Ractor              | Nearly always                                                                                    | Shares a frozen object, copies any other, moves it when asked                | A `Ractor`                            |
| Python `multiprocessing` | Nearly always                                                                                    | Copies it                                                                    | An object served by a manager         |
| Wasm component model     | It is one of the types a component's interface can name                                          | Copies it; moves an owned handle                                             | A resource, held as a handle          |

Notes on the rows, with sources:

- **Rust.** `Send` is the name for a type whose values can go to
  another thread, and `Sync` for one that threads can share. "If a type
  is composed entirely of Send or Sync types, then it is Send or Sync"
  ([Rustonomicon](https://doc.rust-lang.org/nomicon/send-and-sync.html)).
  A channel's `send` "takes ownership of its parameter", and using the
  value afterwards is a compile error
  ([The Rust Programming Language](https://doc.rust-lang.org/book/ch16-02-message-passing.html)).
  The survey found nothing in the language for an object that stays in
  its thread.
- **Swift.** A struct or enum that is not public is `Sendable` without
  saying so when all of its stored members are. "Public non-frozen
  structs and enums do not get an implicit conformance", because the
  conformance "would become part of the contract with clients of the
  API". A frozen struct, in Swift, is a public one whose author has
  promised not to change its stored members. A class has to declare
  `Sendable`. The compiler accepts the
  declaration when the class is `final` and has only immutable stored
  properties of `Sendable` types. With `@unchecked Sendable` the
  compiler does not check, and the author has to "ensure that this is
  safe"
  ([SE-0302](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0302-concurrent-value-and-concurrent-closures.md)).
  After a call that passes a value to a `sending` parameter, "the
  caller cannot use the argument value again"
  ([SE-0430](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0430-transferring-parameters-and-results.md)).
  Actor types "implicitly conform to `Sendable`": what is sent is a
  reference to the actor.
- **Pony.** A class is not sendable or unsendable. Each reference has a
  capability, and capabilities "apply to variables, rather than to the
  type as a whole". A sender that passes on an `iso` reference "gives
  up the ability to both read from and write to that object". A `val`
  reference is to an object that is "globally immutable", so it can be
  shared. A `tag` reference allows neither reading nor writing, and is
  enough to send a message to an actor
  ([reference capabilities](https://www.ponylang.io/learn/tutorial/reference-capabilities/reference-capabilities/),
  [passing and sharing](https://www.ponylang.io/learn/tutorial/reference-capabilities/passing-and-sharing/)).
- **Dart.** Dart's workers are called isolates, and a program sends to
  an isolate through a `SendPort`, which can itself be sent. Between
  isolates that were started from the same program, a message "can
  contain any object", with a list of exceptions such as `ReceivePort`.
  A class opts out with `@pragma('vm:isolate-unsendable')`. Strings and
  other immutable objects are shared, and "all other objects will be
  copied"
  ([`SendPort.send`](https://api.dart.dev/dart-isolate/SendPort/send.html)).
- **JavaScript.** `postMessage` copies with the structured clone
  algorithm. A function or a DOM node throws. Of a class instance, "the
  prototype chain is not walked or duplicated", so the copy is a plain
  object
  ([MDN](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Structured_clone_algorithm)).
  A program can ask for an `ArrayBuffer` and a few other kinds of object
  to be moved, and then "the original object is no longer usable"
  ([transferable objects](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Transferable_objects)).
  [Comlink](https://github.com/GoogleChromeLabs/comlink) is a library
  that turns `postMessage` into method calls on an object in another
  worker. "By default, every function parameter, return value and
  object property value is copied", and a value wrapped in
  `Comlink.proxy()` stays where it is: the other side gets a proxy
  that calls it.
- **Java.** `Serializable` has "no methods or fields", and "all
  subtypes of a serializable class are themselves serializable"
  ([`Serializable`](https://docs.oracle.com/en/java/javase/21/docs/api/java.base/java/io/Serializable.html)).
  RMI passes such an object "by copy". An object of a class that
  implements the marker interface `Remote` is not copied: "the stub for
  that remote object is passed instead"
  ([RMI object model](https://docs.oracle.com/en/java/javase/21/docs/specs/rmi/objmodel.html)).
- **.NET.** Remoting copies an object whose class has `[Serializable]`.
  For an object whose class extends `MarshalByRefObject`, "a proxy is
  passed to the remote application"
  ([`MarshalByRefObject`](https://learn.microsoft.com/en-us/dotnet/api/system.marshalbyrefobject)).
  Orleans, an actor framework, requires `[GenerateSerializer]` on each
  type that is sent. "The Orleans runtime makes a deep copy of the
  method arguments", also when caller and callee are on one machine.
  The copy protects "against the calling code modifying the argument
  objects"
  ([serialization](https://learn.microsoft.com/en-us/dotnet/orleans/host/configuration-guide/serialization),
  [immutability](https://learn.microsoft.com/en-us/dotnet/orleans/host/configuration-guide/serialization-immutability)).
  An actor, which Orleans calls a grain, is reached through a grain
  reference, "a proxy object implementing the same grain interface as
  the corresponding grain class"
  ([grain references](https://learn.microsoft.com/en-us/dotnet/orleans/grains/grain-references)).
- **E and Agoric.** In E an object is passed as a reference to it
  unless its author made it pass-by-copy. Pass-by-copy "is
  discretionary. To be able to be passed by copying, an object needs
  only to be frozen, but not all frozen objects have to be
  pass-by-copy"
  ([auditors](http://www.erights.org/elang/kernel/auditors/index.html),
  [CapTP](http://www.erights.org/elib/distrib/captp/index.html)).
  Agoric's JavaScript libraries follow E. A record that is copied is
  frozen and has only data properties
  ([CopyRecord guarantees](https://github.com/endojs/endo/blob/master/packages/pass-style/doc/copyRecord-guarantees.md)).
  An object made with `Far()` has only methods, and arrives as a
  reference
  ([Agoric documentation](https://docs.agoric.com/guides/js-programming/far)).
- **Erlang.** The send expression "sends the value of `Expr2` as a
  message", whatever the value is
  ([expressions](https://www.erlang.org/doc/system/expressions.html)).
  "All data in messages sent between Erlang processes is copied", with
  two exceptions that a program cannot observe
  ([efficiency guide](https://www.erlang.org/doc/system/eff_guide_processes.html)).
  A value cannot be changed after it is made: "a variable can only be
  bound once", and an update of a map "returns a new map". A process is
  known to other processes by its identifier, which they send messages
  to
  ([Elixir's guide](https://elixir.hexdocs.pm/processes.html), for the
  same virtual machine).
- **Ruby.** Ruby's workers are called Ractors. A frozen object that
  refers only to such objects is shared between Ractors. Any other
  object is copied, or with `move: true` is moved, and the sender's
  next use of it raises `Ractor::MovedError`. A few kinds of object, a
  thread for one, cannot be copied. A `Ractor` object can be shared,
  and a program sends to a Ractor through it
  ([Ractor](https://docs.ruby-lang.org/en/master/language/ractor_md.html)).
- **Python.** `multiprocessing` pickles what a program sends, and "in
  most cases, no additional code is needed to make instances picklable"
  ([`pickle`](https://docs.python.org/3/library/pickle.html)). The
  documentation of `multiprocessing` calls what arrives "a re-created
  object that does not share memory with the original object". A
  manager serves an object to other processes through a proxy, "an
  object which refers to a shared object which lives (presumably) in a
  different process"
  ([`multiprocessing`](https://docs.python.org/3/library/multiprocessing.html)).
- **Wasm component model.** A component is a WebAssembly program with
  declared interfaces, and two components share no memory. The types in
  an interface are records, lists, variants and numbers, and a value of
  such a type is copied "directly between the caller's and callee's
  memories". An interface can also declare a resource: an object that
  stays in the component that made it. Another component holds a
  handle to it, and passing an `own` handle takes it away from the
  sender
  ([Explainer](https://github.com/WebAssembly/component-model/blob/main/design/mvp/Explainer.md)).

## How the systems avoid a surprising copy

The surprise in the overview needs three things at once. The value is
copied. The program can tell the copy from the original, here by adding
a line to one of them. And nothing the programmer wrote says that a
copy is good enough. Most of the systems take one of the three away.

**The value moves.** In Rust, in Pony with `iso`, in Swift with
`sending`, and in Ruby with `move: true`, the sender cannot use the
value after it is sent. There is one object at any time, so nobody can
compare two.

**The value cannot change.** Erlang's data cannot be changed after it is
made, so a copy and its original stay equal. Pony shares a `val`, Swift
shares an instance of a `Sendable` class, and Ruby shares a frozen
object: each is safe because nobody can write to the object. E and
Agoric copy only frozen objects. The component model copies only
records, lists, variants and numbers, which have no field to assign.

**The author says so.** Java, .NET and Orleans copy an object only when
its class was marked. Swift asks a class, and a public struct, for the
word `Sendable`. E leaves pass-by-copy to the author even for an object
that is frozen.

**None of the three.** JavaScript, Dart, Python and Ruby copy objects
that can be changed, of classes that declared nothing. Ruby moves a
value only when the program asks. The first three explain the result
to their users:

- MDN: "Data passed between the main page and workers is copied, not
  shared… The page and worker do not share the same instance"
  ([Using web workers](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Using_web_workers)).
- Flutter: "any value passed to an isolate, even if mutated on that
  isolate, doesn't change the value on the original isolate"
  ([Isolates](https://docs.flutter.dev/perf/isolates)). Dart's site
  has an issue titled "Explain implicit copying of variables on
  'Isolates' page"
  ([dart-lang/site-www 5843](https://github.com/dart-lang/site-www/issues/5843)).
- Python: a manager is a process that keeps an object and lets other
  processes call it through a proxy. Suppose the object is a
  dictionary, and one of its values is an ordinary list. A process that
  reads that value through the proxy gets a copy of the list. What it
  appends is in the copy and no other process sees it, because "the
  proxy has no way of knowing when the values contained within are
  modified"
  ([Proxy Objects](https://docs.python.org/3/library/multiprocessing.html#proxy-objects)).
  A report of this, "Can't add/append in set/list inside shared dict",
  was closed as "an inevitable, and documented, consequence"
  ([bug 36119](https://bugs.python.org/issue36119)).

With its first rule, Zena was in the last group for a `final` class.

## What Zena can use

**Moving** needs the compiler to know that the sender holds no other
reference to the value. Zena knows that for a value of type `Own<T>`.
A channel's `Sender` and `Receiver` are sent that way already: after a
program sends one in a message, the compiler rejects its next use of
it. `Own<T>` is for a `resource class`, which holds something that has
to be released. An ordinary object can be referred to from anywhere.
Swift proves that a group of ordinary objects has no reference from
outside the group
([SE-0414](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0414-region-based-isolation.md)),
and a rule like that is a larger addition to Zena than workers are.
Kotlin/Native checked the same thing when the program ran: an object
graph could go to another thread only "if no references to it remain".
JetBrains removed that model, citing "a number of deficiencies that
hinder wider Kotlin/Native adoption"
([roadmap](https://blog.jetbrains.com/kotlin/2020/07/kotlin-native-memory-management-roadmap/)).

**Forbidding change** would mean that nothing in a message can be
changed: a Sendable class would have no `var` field, and no field that
holds a collection that can grow. Zena's messages need both. A program
sends a `HashMap` or a `GrowableArray` so that the receiver can go on
filling it. Suppose a folder holds its children, and each child has a
field for the folder it is in. One of the two has to be made first, so
a program can only build this by assigning the child's `parent` field,
or the folder's list, after both objects exist. The code that reads a
message does the same: it makes the objects and assigns `parent`
afterwards
([Cycles](./concurrency.md#cycles)).

**A declaration by the author** is the way that is left. The next
section says what it would be.

## Recommendation

### A class declares `Sendable`

This is decision 14, which is made as this section recommends, and
built. A class is Sendable only when its declaration says so, or the
declaration of a class or an interface above it does. That holds for a
`final` class too:

```zena
final class Job implements Sendable {
  path: String;
  log: Log;
  new(this.path, this.log);
}
```

The compiler then checks the fields. Here it reports that `log` is of
type `Log`, which is not Sendable. The author of `Job` now decides, and has two choices.
The first is to declare `Log` Sendable as well, which says in the
program that a `Log` is copied. The second is to give `Job` something
that reaches the parent's log: the sender of a channel of lines,
`Own<Sender<String>>`, which moves to the worker and delivers to the
parent.

Some types need no declaration: records, tuples, enums, and a case
class with no `var` field, the `case` variants of a sealed class
included. The fields of such a value cannot be assigned, and `==`
compares two of them by their fields, so a program already treats two
equal ones as the same value. The fields are still checked: a case
class with a `Log` in it is Sendable only when `Log` is. A sealed class
is Sendable when each of its variants is. A case class with a `var`
field declares `Sendable`, as an ordinary class does.

An error class also needs no declaration, whether or not other classes
can extend it. Errors have that rule today: `Error` and the classes
under it are Sendable when their fields are
([Errors](./concurrency.md#errors)). An error is made to be handed to
code far from where it happened, and a worker has to be able to report
any failure.

The rule does not make every copy visible. `GrowableArray` declares
`Sendable` once, for every program. A record or a case class with a
`GrowableArray` in a field is therefore still Sendable without saying
so, and what the receiver adds to the array is not in the sender's
array. There the program at least shows the array, in the type of the
field. The overview's `Job` showed only a `Log`.

Three reasons for asking classes to declare, the first from the survey
and two from Zena:

- JavaScript, Dart and Python copy objects that can change without a
  declaration, and each had to explain the copy to its users
  afterwards. The systems that ask for a declaration put the decision
  with the author of the class, who knows whether a copy of it works.
- The standard library's classes followed this rule before the classes
  of programs did. The compiler copied an object of one only when the
  class declared `Sendable`
  ([The standard library's value classes](./concurrency.md#the-standard-librarys-value-classes)).
  The rule was added because fields alone gave wrong answers. Of the
  standard library's `final` and sealed classes that declare nothing,
  about 100 have fields that are all Sendable. Copied field by field,
  15 of them arrive as wrong values. `BumpAllocator` holds an address
  in the sender's memory. `Extension` stands for a component that the
  program loaded, and holds a number that means something only in the
  instance that loaded it. A compiled `Regex` keeps,
  for each state of its pattern, the number of the matching step that
  last visited the state. Those numbers come from a counter in a
  variable of the regex library, and the receiver's counter starts
  again at zero. Classes in programs can hold the same kinds of things.
- The code that reads a message makes an object without running its
  constructor, and the code that writes one reads private fields
  ([What a copy skips](./concurrency.md#what-a-copy-skips)). Brian
  Goetz describes Java's serialization the same way: it "constitutes an
  invisible but public constructor, and an invisible but public set of
  accessors"
  ([Towards Better Serialization](https://github.com/openjdk/amber-docs/blob/master/site/design-notes/towards-better-serialization.md)).
  With a declaration, a class gets that second constructor only when
  its author asked for it. The declaration also makes being Sendable
  part of what the class promises. A function cannot be sent. Without
  the declaration, a package that adds a private field holding a
  function to one of its `final` classes breaks every program that
  sends the class, though the package never said the class could be
  sent. That is Swift's reason for asking public structs
  to declare.

The last point decided it: a library should not be held to a promise
that it did not make.

The cost is one clause on each class that is sent and is not a case
class. A class hierarchy has it once: when a class or an interface
declares `Sendable`, the classes under it are Sendable and are checked
([Sendable types](./concurrency.md#sendable-types)). The compiler's
syntax tree, the largest message planned so far, has about 110 node
classes, and nearly all are case classes without `var` fields
([Sending the AST](./concurrency.md#sending-the-ast)).

Alternatives:

- **The first rule.** A `final` class is Sendable by its fields.
  Nothing to write, and the program in the overview compiles.
- **Swift's rule for structs, applied to classes.** A class that its
  package does not export is Sendable by its fields, and an exported
  class declares. That answers the reason about what a package promises
  and leaves the program in the overview as it is, because `Log` and
  `Job` can be in one package.

### A lint rule for a class that can change

This is decision 15. The question was whether the compiler or the linter
should report a Sendable class whose objects can change, for example
one with a `var` field. The decision is a lint rule that is off by
default, so that a program which wants the report can turn it on. The
rule is not written yet
([#1980](https://github.com/elematic/zena/issues/1980)). The compiler
reports nothing.

This section recommended no report at all, and its reasons are why the
rule is off by default.

A rule about `var` fields does not find the program in the overview.
`Log` has no `var` field. Its field `lines` always holds the same
array, and what changes is the array. A rule that finds `Log` has to
report every class that holds something that can change, a collection
included, and most classes that a program sends hold one.

Under the declaration rule, such a class is also one whose author said
that a copy works. Often the part that changes is the reason to send
the object: a buffer the receiver fills, a node's `parent`, a map the
receiver adds to. A warning would mostly be reported for code that is
right.

No system in the survey warns here. Swift, Pony and Ruby refuse to
share an object that can change, which they must, because two threads
would then write to one object. The systems that copy such an object
report nothing where it is sent.

A lint rule that is off by default costs a program nothing until it
asks for it. It reports a `var` field in a class that declares
`Sendable`. It does not report `Log`, which has no `var` field. Each of
the linter's rules has a fix that the tool applies, and this one would
have none.

Alternatives:

- **No report.** The question comes back if programs keep changing an
  object after sending it and expecting the receiver to see the change.
- **The same rule, on by default.** It reports every tree whose nodes
  have a `var parent`.
- **An error for using a value after it was sent**, as in Swift and
  Rust. It reports the mistake itself, at the place it is made. The
  compiler would have to know that nothing else refers to the value,
  which [What Zena can use](#what-zena-can-use) describes under
  "Moving".

### Remote objects and handles

Nearly every system in the survey that copies values has a second kind
of thing for an object that is not copied, and the program says which
kind an object is: Java's `Remote`, .NET's `MarshalByRefObject`,
Agoric's `Far()`, Comlink's `proxy()`, an actor in Swift and Pony, a
resource in the component model. E has it the other way round: an
object stays unless its author made it pass-by-copy. Waldo and his
co-authors argued in 1994 that the difference has to be visible:
"Distributed objects are different from local objects, and keeping that
difference visible will keep the programmer from forgetting the
difference"
([A Note on Distributed Computing](https://sites.cc.gatech.edu/classes/AY2010/cs4210_fall/papers/smli_tr-94-29.pdf)).

Zena's plan for workers has this kind already, in
[stage 5](./concurrency.md#stage-5-worker-apis). Its example is a
search index:

```zena
interface Index extends Remote {
  search(query: String): Future<Array<Hit>>;
}
```

An object of a class that implements `Index` stays in the instance
that made it. Other instances hold a **handle**, whose `search` sends
a call to the object and completes when the answer arrives. Stage 5
calls the object a **remote object**. Neither name is "resource", which
in Zena already means a `resource class`. The recommendation is to keep
both names. That agrees with the first option of
[decision 5](./concurrency.md#decisions): a handle can be made only for
an interface that says `Remote`.

With the declaration rule, the two kinds read alike. A class that
implements `Sendable` is copied, and an interface that extends `Remote`
gives handles. An ordinary class that says neither cannot be in a
message.

What is new here is decision 16: whether a handle has anything but
methods.
A handle's methods all return a `Future`, because a call goes to
another thread. Swift's actors have one exception. Code outside an
actor can read a `let` property of the actor without `await`: "a
cross-actor reference to immutable state is allowed from anywhere in
the same module as the actor is defined", and "the property type must
conform to `Sendable`"
([SE-0306](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0306-actors.md)).
The value never changes, so no call is needed to read it. For Zena that
would be a getter of a `Remote` interface, such as a `name` on `Index`.
The value would be copied into each handle when the handle is made. A
Zena interface's getter can be implemented by a getter with a body,
which can give a different value each time. So the compiler would
check, at each class that implements the interface, that the member is
a field without `var` and of a Sendable type.

[What a handle offers](./concurrency.md#what-a-handle-offers) in
concurrency.md works this out, and compares it with two other ways to
give a handle fields: a handle type that the compiler computes from the
class, as TypeScript computes Comlink's `Remote<T>`, and a field that
is read from the object without `await`. The decision is the copied
getter, on an interface that the author writes, and no field that is
read without `await`.

## Decisions

The three choices are decisions 14, 15 and 16 in the
[table of decisions in concurrency.md](./concurrency.md#decisions).
The first option of each row is what was decided.

## References

- Jim Waldo, Geoff Wyant, Ann Wollrath and Sam Kendall,
  [A Note on Distributed Computing](https://sites.cc.gatech.edu/classes/AY2010/cs4210_fall/papers/smli_tr-94-29.pdf),
  Sun Microsystems Laboratories, 1994.
- Brian Goetz,
  [Towards Better Serialization](https://github.com/openjdk/amber-docs/blob/master/site/design-notes/towards-better-serialization.md), 2019.
- Swift Evolution:
  [SE-0302](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0302-concurrent-value-and-concurrent-closures.md)
  (`Sendable`),
  [SE-0306](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0306-actors.md)
  (actors),
  [SE-0414](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0414-region-based-isolation.md)
  (region-based isolation) and
  [SE-0430](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0430-transferring-parameters-and-results.md)
  (`sending`).
