# Concurrency and Parallelism

## Status

Concurrency inside one program is built. Parallelism is not: a Zena
program runs on one thread, and this document is the plan for changing
that with **workers**.

Built, with the document that describes each:

- `async` functions, `await` and `Future<T>`, compiled to state machines
  ([async.md](./async.md), [async-runtime-shape.md](./async-runtime-shape.md)).
- `TaskGroup`, cancellation that unwinds past `catch`, `try … cancel { }`
  and `shielded { }` ([cancellation.md](./cancellation.md),
  [owner-futures.md](./owner-futures.md), [task.md](./task.md)).
- `Stream<T>`, `for await` and `async gen` ([streams.md](./streams.md),
  [async-iteration.md](./async-iteration.md),
  [stream-sharing.md](./stream-sharing.md)).
- `resource class`, `Own<T>`, `Borrow<T>` and `using`
  ([ownership.md](./ownership.md)).
- `readonly` functions and inferred purity
  ([pure-functions.md](./pure-functions.md)).
- In the `zena` command: running another Wasm program on its own thread
  (`zena:wasm`), loading a component as an extension on its own thread
  (`zena:extensions`), and spawning processes (`zena:process`).

Not built: everything under [Design](#design). Its first stage needs
compiler work: a number for each function a worker can be given to run.
The choices that are still open are listed under
[Decisions](#decisions), each with a recommendation.

## Overview

A Zena program is one WebAssembly instance. Its `async` functions take
turns on one thread: while one function waits for a file, another runs.
No two of them ever run at the same instant, so a program that hashes ten
thousand files, or compiles four hundred libraries, uses one core.

To use a second core, the program needs a second instance on a second
thread. This document calls that second instance a **worker**.

JavaScript has workers too. A JavaScript worker is a separate script, and
the two sides exchange copies of a fixed set of built-in types through
`postMessage`. A class instance arrives as a plain object without its
methods. A program that wants more than that writes its own message
protocol, or uses a library such as Comlink that builds calls out of
messages at run time.

Zena workers can do more, for five reasons:

- **A worker runs the same compiled program as its parent.** Both sides
  have the same classes, with the same fields, and the same functions. The
  compiler can write, for each class, a function that encodes an object
  and a function that decodes one, and the two always agree.
- **Ownership.** A worker and each end of a channel are `resource
class`es. Dropping one closes it, on every path out of a block, and a
  value that has moved to another worker cannot be used by the worker it
  left.
- **Cancellation.** Cancelling a `TaskGroup` can cancel the workers
  started under it, and the work running inside them, with the rules
  programs already use for tasks.
- **Capture and purity analysis.** The compiler knows what a closure
  captures and what a function writes, so it can check a closure before
  the closure runs in another instance.
- **Zena has its own host.** The `zena` command already runs other
  programs and extensions on threads of their own. A worker is a third
  kind of child.

The plan has eight stages. Each one is useful without the stages after
it.

| Stage | What a program can do                                                       | Changes                          |
| ----- | --------------------------------------------------------------------------- | -------------------------------- |
| 1     | Start a worker at a function and exchange byte messages with it             | host, compiler, standard library |
| 2     | Send typed values, including its own classes, over typed channels           | host, compiler, standard library |
| 3     | Have workers stop when their owner drops them or their group is cancelled   | host, standard library           |
| 4     | Run a function or a closure on a pool of workers and await the result       | compiler, standard library       |
| 5     | Give a worker an API: an object in one worker called from another           | compiler, standard library       |
| 6     | Run all of the above in browsers and Node.js                                | JavaScript runtime               |
| 7     | Share immutable data and byte buffers without copying them at every send    | host, compiler, standard library |
| 8     | Build a smaller module for a worker; possibly a `for` loop that uses a pool | compiler                         |

## Terms

- **Program**: what one `zena build` produces, a `.wasm` file. For the
  `zena` command the file is a WebAssembly component, a wrapper that
  declares the file's imports and exports in WIT, the component model's
  interface language. This document says "module" for the compiled code
  inside the file.
- **Host**: the software that runs a program and provides what the
  program imports: the `zena` command, built on wasmtime, or the
  JavaScript runtime in a browser or Node.js.
- **Instance**: one running copy of a program, with its own heap and its
  own copy of every module variable.
- **Worker**: an instance of the program that the program started, on
  another thread.
- **Parent**: the instance that started a worker.
- **Handle**: a value in an instance that stands for something the host
  holds, such as an open file. Its class is a `resource class`.
- **Owned, moved, dropped**: the words of [ownership.md](./ownership.md).
  A value of a resource class `R` is written `Own<R>` and has one owner.
  Passing it to a function, returning it or sending it **moves** it, and
  the compiler rejects a later use of the variable it was moved from.
  When the owner goes out of scope without having moved the value, the
  value is **dropped**: the compiler calls its `dispose` method there. A
  `Borrow<R>` lends the value to a function for the length of a call.
  This document says "a receiver" for a value of type `Own<Receiver<T>>`.
- **Task group**: a `TaskGroup` runs several `async` functions as tasks
  and waits for all of them. Cancelling the group cancels each task at
  its next `await` ([cancellation.md](./cancellation.md)).
- **Channel**: a queue of messages between instances, held by the host.
  A channel has **senders** and **receivers**; each is a handle.
- **Message**: what one `send` puts in a channel: bytes, plus the handles
  that move with them.
- **Sendable**: a type whose values can be put in a message.
- **Transfer encoding**: the bytes the compiler's encoders write for a
  Sendable value. Only instances of one build of one program read them.

## Constraints

**An object lives in one instance.** A Wasm GC reference belongs to the
instance that allocated it, and no engine Zena runs on lets two threads
use one instance's heap. The proposal that would let two threads share
GC objects, shared-everything-threads, is not implemented in wasmtime
([its proposal status page](https://docs.wasmtime.dev/stability-wasm-proposals.html)
lists it as unimplemented), no browser has it turned on, and the older
threads proposal shares linear memory only, which a Zena program does
not keep its objects in. So a value reaches another worker by being copied, or,
when the value is a handle, by the host moving what the handle stands
for. The design is written so that a shared heap, when one exists, makes
copies cheaper without changing what programs mean; see
[A shared heap](#a-shared-heap).

**The `zena` command already runs children on threads.** `zena:wasm` runs
a program on a new thread, as an instance with a heap of its own, and
returns its exit status and
captured output; `zena test -j` is built on it. `zena:extensions` loads a
component on a thread of its own and forwards calls to it as WIT values
([extensions.rs](../../packages/runtime-wasmtime/src/extensions.rs)).
Two things are missing for workers: a way to start the _same_ program
again at another function, and channels.

**Bytes cross one at a time.** A program hands bytes to the host through
its linear memory, the flat array of bytes a Wasm module has beside its
GC heap. Sending a `FixedArray<u8>` copies it into linear memory with a
loop over single bytes, and receiving one copies it out the same way
([memory.zena](../../packages/stdlib/zena/component-runtime/memory.zena)).
Wasm has no instruction that copies between linear memory and a GC array
in bulk. Stage 1 measures what the two loops cost. From stage 2 an
encoder writes an object's fields straight into linear memory and a
decoder reads them from it, so a typed message is never built as a byte
array first and copied a second time.

## Model

### A worker is a second instance of the same program

Suppose `main.zena` builds to `main.wasm`. The parent is an instance of
`main.wasm` that started at `main`. A worker is another instance of
`main.wasm`, on another thread, that starts at a different function.

This has four consequences.

1. **No second build.** There is one output file. Starting a worker
   makes another instance of a program the host already holds, so a
   host that compiles to machine code does that once. Stage 3 has the
   one exception on wasmtime, for workers that the host can end by
   force.
2. **The two sides agree on every type.** A `Point` in the parent and a
   `Point` in the worker are the same class with the same fields in the
   same order. The decoder in the worker was compiled from the same
   declaration as the encoder in the parent. Nothing has to be described
   in the message and nothing has to be validated on arrival.
3. **A new instance runs no startup code.** A Zena library's variables
   initialize on first read.
4. **Each instance has its own module variables.** Suppose a library has
   `var requestCount = 0` and the parent has counted to 12. A worker that
   reads `requestCount` gets 0, and a worker that adds to it changes its
   own copy. A module-level cache is a cache per worker. This is how
   processes behave, and it is the main thing a programmer has to know
   about workers.

A worker built as a separate, smaller module is stage 8. A separately
compiled program is an extension, which exists today and speaks WIT.

### How a value crosses

| Way    | What happens                                                                                        | Which values                                                    |
| ------ | --------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| Copied | The sender encodes the value; the receiver builds an equal one. The sender keeps its own.           | Sendable data (stage 2)                                         |
| Moved  | The host moves a handle to the receiver. The sender's variable is moved-from, as with any `Own<T>`. | Channel ends (2), remote objects (5), writable byte buffers (7) |
| Shared | Nobody can change the value, so a program cannot tell one shared object from a copy in each worker. | Frozen values and frozen byte buffers (7)                       |

## Design

### What a host provides

Workers need two interfaces from the host, `channels` and `workers`,
outlined under stage 1. They are Zena's own: no WASI interface starts a
second instance of the calling program. Any host that runs components
with async functions can implement them, and the JavaScript runtime
implements the same contract in its own way (stage 6). This section is
that contract. What a Zena program can observe about workers has to
follow from it and from nothing else about a host.

- **A worker is another instance of the calling program**, with a heap
  and module variables of its own. It gets the WASI world its parent
  has: the same arguments, environment variables and directories, and
  the parent's standard output and error. A worker can do nothing its
  parent cannot. The host runs it by calling the program's export
  `zena-worker`, an async function with no parameters and no result,
  which every program that can start a worker has.
- **Workers may run at the same time as their parent.** A host with
  threads runs each worker on one. A host without threads can still run
  workers, one instance at a time, switching when the running instance
  waits. A program computes the same results there, because instances
  share nothing a program can write to. It gains no speed, and a worker
  that never awaits holds up its parent.
- **A channel is a bounded queue of messages that the host holds.** It
  keeps the order of the messages one sender sent. A message goes to
  exactly one receiver. `send` waits while the queue is full, and
  `receive` waits while it is empty. The channel closes when its last
  sender is dropped.
- **The host reports how a worker ended**: its entry returned, it
  exited with a code, it trapped, the host ended it by force (stage 3),
  or it could not be started. The text that comes with a trap is for
  people to read. Its wording differs between hosts, and a program must
  not parse it.
- **A worker can be asked to stop.** Stage 3 adds a function `stop` to
  the `worker` resource, and the worker sees a call of it as
  cancellation at its next `await`. Every host can do that much. Ending
  a worker that never awaits needs a host that can interrupt running
  code, and not every host can. Stage 3 says what a program gets on a
  host that cannot.

The interfaces use resources, async functions and plain data: records,
options, tuples and lists of bytes. They use no `stream` and no
`future`, so a host needs async functions from the component model's
async support and nothing more.

What the `zena` command does on wasmtime is one implementation and not
part of the contract. A worker there is an operating system thread with
a wasmtime `Store` of its own, as an extension is. The host keeps the
compiled component each instance was made from, so starting a worker
compiles nothing, with the one exception in stage 3. A channel is a
queue in the host process.

### Stage 1: workers and byte channels

The two host interfaces, in outline:

```wit
interface channels {
  resource sender {
    /// Waits while the channel is full. False when no receiver is left.
    send: async func(bytes: list<u8>) -> bool;
    clone: func() -> sender;
  }

  resource receiver {
    /// None when the channel is empty and no sender is left.
    receive: async func() -> option<list<u8>>;
    clone: func() -> receiver;
  }

  channel: func(capacity: u32) -> tuple<sender, receiver>;
}

interface workers {
  /// How a worker ended: its entry returned, it called `exit`, it
  /// trapped, or it could not be started.
  enum outcome { returned, exited, trapped, failed }
  record finished { outcome: outcome, exit-code: s32, message: string }

  resource worker {
    /// Starts another instance of the calling program, which runs the
    /// function with the number `entry`.
    start: static func(entry: u32, input: receiver, output: sender) -> worker;
    /// Waits until the worker has ended.
    wait: async func() -> finished;
  }

  /// In a worker: the `entry`, `input` and `output` its parent passed
  /// to `start`.
  connection: func() -> option<tuple<u32, receiver, sender>>;
}
```

A channel with several receivers hands each message to one of them;
that is all a worker pool needs for a shared job queue. A receiver of a
closed channel reads what is left and then gets `none`.

In stage 1 a message is bytes. From stage 2 a message also carries
senders and receivers, which move to the instance that receives the
message.

The standard library wraps this as `zena:worker`:

```zena
import {functionId, spawnWorker, ByteReceiver, ByteSender} from 'zena:worker';

export async function main(): Future<i32> {
  // Makes two channels and starts the worker with one end of each.
  // `worker` keeps the other two ends.
  using worker = spawnWorker(functionId(shout));
  await worker.send(request); // request: FixedArray<u8>
  // `receive` gives (true, bytes), or (false, _) once the channel closed.
  if (let (true, reply) = await worker.receive()) {
    console.log(`${reply.length} bytes back`);
  }
  return 0;
}

// The worker's entry: any top-level function with these parameters.
async function shout(
  input: Own<ByteReceiver>,
  output: Own<ByteSender>,
): Future<void> {
  while (let (true, message) = await input.receive()) {
    await output.send(uppercase(message)); // any function from bytes to bytes
  }
}
```

When `main`'s block ends, `worker` is dropped, and with it the parent's
sender. The channel closes, the loop in `shout` ends, and the worker
returns. In stages 1 and 2 that is the only way a parent ends a worker:
a worker that does not read its input runs until the program exits.
Stage 3 adds a request to stop.

#### How a function reference reaches the worker

`functionId(shout)` names the function, and the compiler checks the
name and the function's type as it does for any call. A name in a
string would be checked by nobody until a worker failed to start.

A reference to a function is an object in the parent's heap, so the
reference itself cannot cross. `functionId` gives a number instead,
which the compiler picks for the function. The parent sends the number,
and the worker looks the function up in a table that the compiler built
into the program. Parent and worker are the same program, so they have
the same table.

```zena
// In zena:worker:
export opaque type FunctionId<F> = i32;
export declare function functionId<F>(f: F): FunctionId<F>;
export function functionIdFromNumber<F>(number: i32): FunctionId<F>;
export declare function functionOf<F>(id: FunctionId<F>): F;

export function spawnWorker(
  entry: FunctionId<WorkerEntry>,
  capacity: i32 = 16,
): Own<Worker>
```

`WorkerEntry` is the type of `shout`:
`(input: Own<ByteReceiver>, output: Own<ByteSender>) => Future<void>`.

When the program runs, a `FunctionId<F>` is the number and nothing
else. `F`, the function's type, exists for the checker, so
`spawnWorker` cannot be given the id of a function with other
parameters. `id as i32` is the number to send, `functionIdFromNumber`
makes an id from a number that arrived, and `functionOf` gives the
function to call. `functionOf` traps when the number is not the id of a
function of type `F`. The type is `opaque`, which means that only
`zena:worker` can make a value of it: a program gets an id from
`functionId` or `functionIdFromNumber`, and not by casting a number.

`functionId` and `functionOf` are declared without a body because the
compiler writes their code at each call. For `functionId(shout)` that
code is the number of `shout`, so the argument has to be the name of a
top-level function. The compiler cannot tell which function a variable
holds:

```zena
spawnWorker(functionId(shout)); // a top-level function, named here

let entry: WorkerEntry = if (loud) shout else whisper;
spawnWorker(functionId(entry)); // error: 'entry' is a variable

let chosen = if (loud) functionId(shout) else functionId(whisper);
spawnWorker(chosen); // accepted: an id is an ordinary value
```

The conversion is a call, and the compiler does not do it by itself
where `spawnWorker` expects an id. A reference to a function then
always means the function value, wherever it is written.

A top-level function gets a number only if some `functionId` call that
the program can reach names it, so a program that calls none has no
table.

The host never calls `shout` itself. In the new instance it calls one
function of `zena:worker`, which the compiler exports as `zena-worker`
from a program that can reach `spawnWorker`. `zena-worker` asks the
host for the worker's `connection`, which holds the number and the two
channel ends. It looks the number up in the table and calls the
function it finds, `shout`, with the two ends.

A number in the table does what the name of an export does: it names a
function to code outside the instance. The program could export each
entry function instead, and the host could call that export. For a
worker of the same program that saves nothing, costs something, and
leaves a case out. It saves nothing because the compiler would still
have to turn `functionId(shout)` into the export's name at that call.
It costs an entry in the component's interface for every entry function,
where other programs and tools see it. And it leaves out the closures
that stage 4 sends: a closure is not a declaration, and every closure
that crosses would need an export of its own. An export is the right
way to name code in a component that is built separately, and an
extension's functions are named that way
([runtime-components.md](./components/runtime-components.md)).

#### Why a channel is not a WIT stream

The component model has a type for values that arrive over time,
`stream<T>`, and one for a value that arrives later, `future<T>`. Zena
binds both: a `stream<u8>` from WASI is a `Stream<u8>` in a program. A
channel is something else, for three reasons.

- A stream has one writer and one reader. A pool's job queue has many
  readers, and many workers write results to one queue.
- Only the readable end of a stream can be passed to another component,
  and only as an argument or a result of a call. A `PoolHandle`
  (stage 4) holds a sender and travels inside a message, which a
  stream's writable end cannot do.
- A stream has no buffer. Each write waits for a read, so a parent that
  sends ten jobs waits ten times for a worker to be ready.

So the channel is a queue that the host holds, and `send` and `receive`
are async functions on its ends. An async function already returns its
result the way a `future<T>` does, which is why `receive` and `wait` do
not return one.

A stream could still carry the messages out of a receiver that has one
reader. With `messages: func() -> stream<list<u8>>` the host writes
queued messages to the stream, and a read with room for several takes
as many as the host has ready, where `receive` takes one message per
call. Whether that is faster is a measurement for this stage, and
[decision 9](#decisions) records the choice. A stream of bytes between
a worker and a file or a socket is an ordinary `Stream<u8>` and needs
nothing from this design.

This stage is where the cost of a message is measured: the time to start
a worker, the time for a round trip of an empty message, and the
megabytes per second of a large one.

### Stage 2: Sendable values and typed channels

The compiler learns which types can be put in a message and writes their
encoders. Channels get a type parameter, and an entry's parameters say
what the worker receives and sends:

```zena
import {functionId, spawn, Receiver, Sender} from 'zena:worker';

class FileHash(path: String, digest: FixedArray<u8>)

async function hashFiles(
  paths: Own<Receiver<String>>,
  hashes: Own<Sender<FileHash>>,
): Future<void> {
  for await (let path in paths) {
    await hashes.send(new FileHash(path, sha256(await readFile(path))));
  }
}

export async function main(): Future<i32> {
  using worker = spawn(functionId(hashFiles)); // Own<Worker<String, FileHash>>
  await worker.send('README.md');
  worker.close(); // no more paths: the worker's loop ends
  for await (let hash in worker) {
    console.log(hash.path);
  }
  await worker.join(); // waits for hashFiles to return
  return 0;
}
```

`spawn` takes a function id, as stage 1's `spawnWorker` does, and the
number reaches the worker the same way. The function's two parameters
say what the worker receives and what it sends: here a receiver of
`String` and a sender of `FileHash`. `FileHash` is a class the program
wrote, and a value of it arrives in the parent as a `FileHash`, with its
methods.

A `FunctionId<F>` is itself a Sendable value (the list is below): its
number is what crosses, so a message can name a function for the
instance that gets the message to call.

#### Sendable types

`Sendable` is an interface the compiler knows, like `Hashable`. These
types are Sendable:

- Primitives, enums, `String` and `BigInt`.
- Records, tuples and arrays whose parts are Sendable.
- A `final` class, a sealed class or a case class whose fields are all
  Sendable, private fields included. The class does not have to declare
  it. A generic class is Sendable for the type arguments that make its
  fields Sendable, so `HashMap<String, FileHash>` is and
  `HashMap<String, () => void>` is not.
- A class that other classes can extend, or an interface, when its
  declaration says so: `interface Shape extends Sendable`. The compiler
  then checks, at each class that extends or implements it, that the
  class's fields are Sendable.
- `Own<R>` for a resource class the host can move: `Own<Sender<T>>` and
  `Own<Receiver<T>>`, and later remote objects and byte buffers. The
  value moves.
- A `FunctionId<F>`. It crosses as its number.
- An `Error`. A subclass whose fields are all Sendable arrives as that
  subclass. Any other arrives as a plain `Error` with the same message
  and the name of its class. The stack trace crosses as text in both
  cases.

These are not: a closure, `Borrow<T>`, `Future<T>`, `Stream<T>`, a host
reference such as a JavaScript object, and a resource class the host
cannot move, such as an open file. Stage 4 lets a closure cross in one
place, as the argument of a call that runs it on a worker.

For a `final` class the compiler can decide by looking at the class
alone. For a field of type `Shape`, the object in the field can be any
implementation, written in any library, which is why an extendable class
or an interface has to declare it. This is [decision 2](#decisions).

#### What a copy preserves

A copy has the same class as the original and equal fields. Within one
message, a class instance that is reached twice arrives as one object.
Arrays are class instances, so an array reached twice arrives as one
array.
Suppose a message holds a `Symbol` and the `Node` that declares it, and
the `Symbol` has a field that points to that `Node`. After decoding, the
field of the received `Symbol` points to the received `Node`. Cycles
arrive as cycles.

Records, tuples and strings have no identity that a program relies on,
so the encoder writes them where they occur.

To recognize a class instance it has already written, the encoder needs
to look the object up, and Wasm GC gives an object no address. Two
mechanisms are candidates: a hidden `i32` field in each Sendable class
that holds the object's position in the message being written, or a map
keyed by the identity hash that
[weak-references.md](./weak-references.md) describes. Either one costs
something for every object, including the objects of a plain tree. If
the tree workload in [Example workloads](#example-workloads) shows the
cost is high, a class could opt out and be written where it occurs, like
a record. This is [decision 3](#decisions).

Two messages are two copies. Sending the same object twice gives the
receiver two objects.

#### What a copy skips

The decoder allocates an object and fills in its fields. It does not run
the constructor. That is sound for a reason particular to workers: the
bytes were written by the same program, from an object whose constructor
did run. A `Port` field that held a value between 1 and 65535 in the
sender holds the same value in the receiver. Bytes from anywhere else
get no such trust, so the transfer encoding is not a file format: it has
no version, it changes with every build, and nothing but a channel
between instances of one build reads it. Data that is stored or leaves
the program goes through `zena:json`, protobuf or CBOR, as it does today.

A copy cannot carry what only means something in its own instance. An
index into a module-level table is an example: the receiver's table is a
different table. For those cases a class writes its own pair of
functions, `[Sendable.encode](writer)` and a static
`[Sendable.decode](reader)`, and the compiler calls them in place of the
field-by-field ones. A class of interned names writes the name's text
and interns it again in `decode`. A class that holds a cache writes
everything but the cache.

#### How encoders are built

The compiler already writes members for a class from its fields: `==`
and `hashCode` for a case class, and the code that drops the fields of a
resource class. Encoders are a third case. For a field whose type is an
extendable class or an interface, the encoder calls the encoder of the object's
own class, as a virtual method. Each class that has an encoder gets a
number, the same in every instance, which the encoder writes first and
the decoder branches on.

A class gets an encoder when one of its values can appear in a message:
it is the type of a channel, or of a field of such a type, and so on
down; or it implements a Sendable interface that appears there. A
program that starts no worker has no encoders.

### Stage 3: lifetime

A worker is an `Own<Worker<In, Out>>`, a resource like an open file.

- **Dropping it stops it.** When the `using` block ends, or the handle
  goes out of scope, the worker's input closes, as in stage 1, and the
  worker is also asked to stop. The method that runs on a drop is not
  `async` and cannot wait for the worker, so a program that wants the
  worker to finish its work first closes the input and awaits `join()`.
- **Cancelling its group stops it.** `spawn` registers the worker with
  the task group of the task that called it. Cancelling that group asks
  the worker to stop, even if the handle has since moved to another
  variable or into an object.
- **Its failure reaches whoever joins it.** `join()` is built on the
  host's `wait`. If the entry function throws, `join()` throws a copy of
  that error in the parent. If the worker traps (fails in
  a way no `catch` in the worker sees, such as a failed cast), `join()`
  throws a `WorkerError` with the trap's message. When a worker fails and
  its handle is dropped without a `join()`, the host prints the failure
  to standard error. A failed worker's ends of its channels are dropped,
  so a parent that is reading sees the end of the channel.
- **The program's end stops it.** When `main` returns, the host ends
  every worker still running, without asking.

Being asked to stop means cancellation inside the worker. The library
code that calls the entry function runs it in a `TaskGroup`, and a stop
request from the parent cancels that group. The entry function then
unwinds as any cancelled task does, and its `try … cancel { }` blocks
run.

Cancellation is delivered at an `await`. A worker in a loop that never
awaits does not notice. For a worker that was spawned with the option
`interruptible`, the host waits a short time after the request to stop
and then ends the worker by force: the worker stops wherever it is, and
the host discards the instance. Nothing is left half-done in memory
that another instance can see, because no other instance can see the
worker's heap. A byte buffer the worker was writing (stage 7) is
dropped with the worker's other handles, since the worker owned it. A
file the worker was writing stays as far as it got, as when a process
is killed.

Not every host can interrupt running code. On a host that cannot,
spawning with `interruptible` throws, so a program that depends on
interruption finds out when it starts the worker and not when the
worker fails to stop. A program asks first with
`Worker.canInterrupt`.

The host's part of this stage is small. The `worker` resource gets
`stop`, `start` gets the `interruptible` flag, and one more function
says whether the host can interrupt. In the worker, a future from the
host settles when `stop` is called. The `outcome` enum gets one more
case, for a worker the host ended by force.

On wasmtime, interruption is epoch interruption: the worker traps at its
next loop iteration or call. It needs machine code that checks a
counter in every loop, which is slower. `zena` compiles a program that
way today only for a run with a time limit. So the first interruptible
worker makes the host compile the program a second time, and
interruptible workers run that slower code. A pool takes the option
too, for all of its workers. Whether the option exists, and whether it
is on by default, is [decision 6](#decisions).

### Stage 4: calls and pools

A channel is the right tool for a stream of values. Much parallel work
has a simpler shape: call a function somewhere else and await its result.

```zena
using pool = WorkerPool.create(parallelism()); // one worker per core

// A top-level function, called once for each path.
let hashes = await pool.map(paths, sendable(hashFile));

// A closure. `path` and `limit` are copied to the worker that runs it.
let limit = 4096;
let size = await pool.run(sendable(() => countLinesOver(path, limit)));
```

`sendable` marks the function that crosses. It is described under
[Closures that cross](#closures-that-cross).

`pool.run` returns a `Future`. If the function throws, awaiting the
future throws a copy of the error, made by the rules of stage 2. If the
awaiting task is cancelled, the call in the worker is cancelled too.

A pool is a set of workers that read jobs from one channel. Each worker
runs a loop that receives a job and starts it as a task. Tasks take
turns only at an `await`, so the loop gets its turn when every job the
worker holds is waiting, or when the worker holds none. A worker in the
middle of a computation takes nothing, and a worker whose jobs all wait
for files takes another job. A limit on the jobs one worker may hold
keeps a worker from collecting jobs it cannot run soon. Work spreads
without the pool assigning it.

A job can start more jobs. `pool.handle()` gives a `PoolHandle`, which
is Sendable, so a closure can capture one and call `run` on it from
inside a worker. While the job awaits those results, its worker takes
other jobs. That gives fork and join: split a problem, run the parts on
the pool, combine the results, at any depth.

When a worker of a pool traps, or the host ends it by force (stage 3),
the futures of its jobs fail with a `WorkerError` and the pool starts a
replacement.

How finely to split is bounded by the cost of a message. Hashing one file
per job is worthwhile. Adding two numbers per job is not, and never will
be while each job is a copy. Stage 1's measurements say where the line
is. Some pools give each worker a queue of its own and let an idle
worker steal jobs from another's queue. That helps when jobs are many and
small. For jobs the size of a file, one shared channel is enough, and
the pool can change how it queues jobs later without changing its API.

#### Closures that cross

A closure can run on a worker when the compiler can send what it
captured. What crosses is the closure's function number and its captured
values. The rules, checked where the closure is written:

- Every captured variable is a `let`, and its type is Sendable. A
  captured `var` is an error, because the two sides would each have their
  own.
- A captured value is copied, by the rules of stage 2. A captured
  `Own<T>` moves, as it does when passed to a function.
- `this` is captured only if its class is Sendable, and the worker gets a
  copy.

The compiler already computes a closure's captures
([capture.zena](../../packages/compiler/src/lib/analysis/capture.zena)).

The closure is marked where it is written, by a call:
`sendable(() => countLinesOver(path, limit))`. `sendable` is to a
closure what stage 1's `functionId` is to a function's name: the
compiler writes the code for the call. It checks the closure against
these rules at that call, and gives the closure's code a number in the
table of stage 1. The call's value is a `SendableFunction<F>`, where
`F` is the closure's type. It holds the number and the captured values.
The parameters of `run` and `map`, and of stage 5's `serve`, have that
type.

The argument of `sendable` has to be a closure written there, or the
name of a top-level function. A top-level function captures nothing, so
`sendable(hashFile)` holds the number that `functionId(hashFile)` gives
and no values. A closure that was first stored in a variable is an
ordinary closure value, whose captures the compiler can no longer see,
so `let f = () => …; pool.run(sendable(f))` is an error.

A `SendableFunction<F>` is not a Sendable type, and neither is an
ordinary closure. The argument of `run`, `map` or `serve` stays the
one place a closure crosses.

The other way to mark the closure is by the type of the parameter. A
closure written as the argument of `run` would be checked and converted
with no call around it, because the parameter's type says so. That is
what [isolated-functions.md](./isolated-functions.md) proposes, with a
type `Isolated<Target, Fn>` whose `Target` names where the function
runs. It is shorter at each call. It also makes an expression mean
something else because of where it stands, which is why stage 1's
`functionId` is a call. This is [decision 11](#decisions).

The three rules leave two more things to decide:

- **A write through a captured value.** Suppose the closure captures
  `let results = new HashMap<String, Hash>()` and sets `results[path]`.
  The worker changes its copy, and the parent's map stays empty. The
  recommendation is a fourth rule that makes this an error. It needs an
  addition to the purity analysis, which records what a function writes
  ([purity.zena](../../packages/compiler/src/lib/analysis/purity.zena))
  but does not yet follow a closure's captured values.
- **A use of a module variable.** The closure sees the worker's copy.
  The analysis can already tell which functions read or write a module
  variable, so the compiler could reject them. That would also reject a
  parser that keeps a string table per worker, which is correct and
  useful. The recommendation is to allow it.

Both are [decision 4](#decisions).

### Stage 5: worker APIs

Some workers are long-lived services: a search index, a database
connection, a compiler front end that keeps its state. Messages are a
poor way to talk to one. The program should call methods.

```zena
interface Index extends Remote {
  add(path: String, text: String): Future<void>;
  search(query: String): Future<Array<Hit>>;
  watch(query: String): Future<Own<Receiver<Hit>>>;
}

class TrigramIndex implements Index { … }

// Starts a worker, constructs the object there, returns a handle to it.
using index = await serve<Index>(sendable(() => new TrigramIndex()));

await index.add('README.md', text);
let hits = await index.search('worker');
```

`index` is an `Own<Index>`: a handle to the `TrigramIndex` in the
worker. Behind the handle is a class the compiler wrote, which
implements `Index`: its `search` encodes the argument, sends a call
message, and completes a future when the reply arrives. In the worker, a
matching dispatcher decodes the call and invokes `TrigramIndex.search`.
The handle holds a sender of the channel the dispatcher reads, so the
host needs nothing new for this stage.

The rules:

- **Every method returns a `Future`.** A call to another thread cannot
  return at once.
- **Arguments and results are Sendable.** They are copied or moved by
  the rules of stage 2.
- **Calls interleave as tasks do.** The object's worker has one thread.
  Each call is a task there, and two calls take turns at each `await`,
  as two tasks calling a local object would.
- **A handle is owned, and can be cloned.** `index.clone()` gives a
  second handle, which can be sent to another worker. The object is
  released when its last handle is dropped, and a worker that `serve`
  started stops then. Comlink has to ask programs to call `releaseProxy`,
  or wait for one side's garbage collector to notice; ownership makes the
  release happen at a known point.
- **A handle can be made for a local object.** `remote(listener)` wraps
  an object of the calling instance in a handle. Passing that handle to
  a method of `Index` lets the worker call the parent's object, which is
  how a callback works. Every instance that makes a handle runs a
  dispatcher. Code that should work with an index wherever it lives
  takes a `Borrow<Index>`, and a caller with a local `TrigramIndex`
  wraps it first. A call through a handle whose object is in the calling
  instance is a direct call, with no message.
- **A result that arrives over time is a channel.** `watch` returns a
  receiver of `Hit`, which moves to the caller. The caller reads hits as
  they come, and the worker waits when the caller is slow. When the
  caller drops the receiver, the next `send` in `watch` reports that
  nobody is listening and `watch` returns. The worker keeps running.
- **Cancellation crosses.** Cancelling the task that awaits `search`
  cancels the call in the worker.

`Own<Index>` is an owned value whose type is an interface. Today
[ownership.md](./ownership.md) has `Own<T>` only for a `resource class`,
so this stage needs an addition there: `Own<I>` and `Borrow<I>` for an
interface `I` that extends `Remote`. Only handles have those types. A
`TrigramIndex` stays an ordinary class, and a variable of type
`TrigramIndex` is not owned.

The Zena interface plays the part WIT plays between components. WIT is
still the tool for code in another language or another build: an
extension. Between instances of one build the interface needs no second
description, and it has no limits on recursive types, unions or
callbacks, because both sides were compiled from it.

Whether a handle is made only for a type that says `Remote`, or for any
interface whose methods all return futures, is
[decision 5](#decisions).

### Stage 6: JavaScript hosts

`zena build` has two targets for JavaScript hosts. A `zena-js` module
imports its host functions from the `@zena-lang/runtime` package, in a
browser or in Node.js. A `js` module imports nothing but JavaScript's
own string functions.

The `zena-js` target gets the same `zena:worker` library over Web Workers
and Node's `worker_threads`. A compiled `WebAssembly.Module` can be
posted to a worker, so the browser compiles the program once. A message's
bytes travel as a transferred `ArrayBuffer`. A channel end is a
`MessagePort`, which JavaScript can already move between workers.

The `js` target has no host imports for async work, so it has no
workers.

### Stage 7: sharing

Copying is the wrong cost in two cases: a large value that many workers
read, and a large block of bytes that passes from one worker to the
next.

**Frozen values.** Some values can never change: a `String`, a record of
immutable parts, a `final` or sealed class whose fields are all `let`
and all immutable. The purity analysis has a predicate for this,
`isImmutableType`. The predicate also accepts a function value, which is
not Sendable, so a value that is shared has to pass both tests.

`freeze(value)` takes such a value and returns a `Frozen<T>`, and
`frozen.value` reads it back as a `T`. A `Frozen<T>` is Sendable. No two
copies of a frozen value can come to differ, so the system is free to
choose how to deliver one. Without a shared heap, the host keeps the
encoded bytes once, each worker decodes them the first time it reads
`value`, and sending the `Frozen<T>` again sends a small number. The
host frees the bytes when the last `Frozen<T>` for them is gone. A
program uses this for a configuration, a symbol table, or a parsed
library that every worker reads. With a shared heap the same program
sends a pointer.

**Byte buffers.** A `SharedBytes` is a block of bytes outside any
instance's heap, held as `Own<SharedBytes>`. Its owner can write it.
Sending it moves it: the receiver can write it and the sender can no
longer use it, which the move checker already enforces for local
variables. Its method `freeze()` consumes the `Own<SharedBytes>` and
returns a `FrozenBytes`, which can be cloned and sent to any number of
workers, all of which can read and none of which can write. One writer
or many readers is the rule Rust enforces with borrows; here it follows
from `Own` and one consuming method. The host frees the block when its
last handle is dropped.

Where the bytes live decides what this saves. If the host holds them, a
move copies nothing but each read copies bytes into the instance. If
they live in a linear memory that every worker imports, a read is a load
instruction, and a typed view (an `extension class` over an offset) reads
structured data in place. A core module can import a shared memory under
the threads proposal, which wasmtime implements. Whether a component can
is not known and has to be found out before this part is designed. The
JavaScript runtime has `SharedArrayBuffer` for the same purpose.

#### A shared heap

When wasmtime and browsers implement shared GC objects, three things
change, and no program has to:

- A `Frozen<T>` is sent as a reference.
- Moving a mutable object graph without copying becomes possible, for a
  graph nothing else points into. [ownership.md](./ownership.md) calls
  this `Own<C>` over an ordinary class. The compiler would have to prove
  that no other reference to the graph exists, and none of it is built.
- Lending part of a structure to a worker for the length of a block, to
  read or to change, becomes possible with `Borrow<T>` and a mutable
  borrow.

None of this is designed here. The stages above are chosen so that each
one's rules stay true: what is Sendable, what moves, and what is frozen
do not depend on whether bytes were copied.

### Stage 8: worker modules and parallel loops

**A module per worker.** A worker that is a second instance of the whole
program carries code it never runs. On wasmtime that costs little,
because instances share compiled code. In a browser every worker
instantiates the module, and a small worker module starts faster. The
compiler can emit, for an entry function, a module with only what the
entry reaches; [isolated-functions.md](./isolated-functions.md) describes
that extraction for ZenaFX window functions, macros and shaders. Both
modules come from one compile, so they are given the same class numbers
and function numbers and the transfer encoding still agrees. A separate
module is also where a worker could be given fewer capabilities than its
parent ([capabilities.md](./capabilities.md)).

One idea for marking a worker's code is a new declaration, an inline
module: a block inside a library that names an entry point, encloses the
code that belongs to the worker, and has its own variables. The pieces
above already do each of those. A function reference is the entry point,
the code reachable from it is the worker's code, and every instance has
its own module variables. So no new declaration is planned.

**Parallel loops.** A loop whose iterations do not depend on each other
is `pool.map` with the loop body as the closure. A loop form could be
syntax for exactly that, with stage 4's capture rules:

```zena
let results = new HashMap<String, Hash>();
for (let path in paths) parallel(pool) {
  results[path] = hashFile(path); // a write through a captured value
}
```

The example shows why the syntax may not be worth having. A body that
looks like ordinary code invites a write to a captured value. With the
fourth rule of stage 4 this loop is an error, and without the rule each
worker fills its own copy of `results` and the parent's stays empty.
The loop that does compile has to produce its results as values, and
then it is `pool.map` with more syntax. Decide after stage 4 has users.

## The compiler as a client

The first large client is the compiler. `zena build --time` on the
`zena` command's own program, 367 files at `-O1`, measured for
[async-compiler.md](./async-compiler.md): load 0.34 s, parse 0.91 s,
scope analysis 0.65 s, check 1.7 s, code generation 69.7 s of 73.3 s.
In that measurement "code generation" is everything after the check:
deciding what the program reaches, lowering each function from its AST
to the compiler's intermediate representation (ZIR), optimizing, and
emitting Wasm bytes. How the 69.7 s divides between those is not
measured, and it decides which of the splits below pays most.

### Where the pipeline can be parallel

The compiler is moving to the pipeline in
[checks-and-proofs.md](./checks-and-proofs.md#compiler-pipeline-overview).
Each function is checked and then lowered to **open ZIR** on its own,
before the compiler knows which functions the program reaches. Open ZIR
leaves open what depends on the whole program: whether reading a field
is a load or a call through a vtable, and what a type parameter stands
for. One step for the whole program then picks the reached functions,
decides those things, which gives **concrete ZIR**, and emits them.
[open-zir.md](./open-zir.md) has the four stages of that move, and its
first is built. Until its third stage is, lowering still runs after
reachability and reads the whole-program `WasmModule` object.

The table lists that pipeline's steps, the unit each works on, and
whether two units can be worked on at the same time.

| Step                                            | Unit                   | At the same time?                         | What the work reads                                                        |
| ----------------------------------------------- | ---------------------- | ----------------------------------------- | -------------------------------------------------------------------------- |
| Parse, build scopes                             | library                | yes                                       | the file                                                                   |
| Check signatures                                | group of libraries     | groups that do not import each other      | the interfaces of the libraries the group imports                          |
| Check a body, lower it to open ZIR, check moves | function               | yes                                       | the function's library and the interfaces that library imports             |
| Work out what each function reads and writes    | package                | packages that do not depend on each other | the package's open ZIR                                                     |
| Value analysis, the solver (`--verify`)         | function               | yes                                       | the function's open ZIR, its callees' clauses and what they read and write |
| Reachability                                    | program                | no                                        | every library's outline (defined below)                                    |
| Open ZIR to concrete ZIR, per-function cleanup  | function               | yes                                       | the function's open ZIR and what reachability decided                      |
| Inlining and the other `-O2` passes, pruning    | program                | no                                        | every reached body                                                         |
| Layout, then emitting bytes                     | program, then function | emitting, yes                             | the function's concrete ZIR and the final layout                           |

A group of libraries is a set that import each other in a cycle; most
groups are one library. A clause is a `requires` or `ensures` of a
function, and the solver is what `--verify` proves clauses with. Every
step above reachability in the table depends on the source of one
library or one package and on what its imports declare. That is the
part the new pipeline means to cache per file, as a `.zir` file
([ir.md](./ir.md#13-zir-as-a-disk-format-for-incremental-compilation)).
The same independence lets a worker do it.

### The front half: a library per worker

A worker is given a library. It parses the file, checks it, lowers each
function to open ZIR, and sends back the library's `.zir` bytes. They
hold the open ZIR bodies and the library's **outline**: its interface,
which is what checking another library against it needs, and what
reachability needs without the bodies (the classes it declares and what
they extend and implement). The parent, or the cache, keeps the bytes.

This needs byte messages and nothing more, so stage 1 is enough. The
worker's protocol and the cache are one format with one writer and one
reader, and a library that is in the cache is one no worker has to
compile.

To check a library a worker needs the interfaces of the libraries it
imports, as checker objects in its own heap. It can get them in two
ways. It can load them from those libraries' outlines, which is what
compiling against a cached library needs in any case. Or it can
recompute them, by parsing the imports and checking their signatures,
which costs each worker some of the 3.6 s that come before code
generation today.

Open ZIR has to meet three conditions to be sent, and the cache needs
the same three:

- **Its tables hold keys, not objects.** An open ZIR body is flat `i32`
  arrays for instructions, plus two tables for everything the
  instructions name: types (`OpenType`) and functions, classes and
  fields (`OpenRef`). In memory the entries point at the checker's
  `Type` objects. The written form needs a description of each type
  that the reader turns back into its own `Type` object, and a symbol
  written as the path of its library and its id.
- **Ids do not depend on what was compiled before.** Every parse numbers
  its nodes from one counter today, which belongs to the library
  loader, so a file's node ids depend on which files were parsed before
  it. Symbols are numbered the same way. Each file has to number its
  nodes and symbols from zero.
- **A body's output depends on its input alone.** The compiler already
  has to produce the same bytes from the same sources: the test suite
  builds the compiler with itself twice and fails unless the two
  outputs are equal ([bootstrapping.md](./bootstrapping.md)). The same
  has to hold for each library's `.zir`.

The solver can be spread over workers in the same way. With `--verify`
each function's clauses are proved from that function's open ZIR and
its callees' clauses, one function at a time, and a proof can take far
longer than compiling the function. Workers that each take a function
and return verdicts need byte messages and the written form of open
ZIR, as a library per worker does.

### The back half: after reachability

Reachability reads every library's outline and stays in one instance.
After it, turning a function's open ZIR into concrete ZIR and running
the per-function cleanup passes is work on one function, and so is
emitting its bytes at the end. Between those two sit the passes that
read and change every body: inlining and devirtualization at `-O2`, and
at every level the passes that delete what nothing uses and then fix
the layout of every struct and vtable.

So a worker in the back half needs what reachability decided: the
classes, their vtables and the index of everything. There are two ways
to give it that.

1. **Each worker runs reachability itself**, from the same outlines.
   Reachability gives the same answer from the same input, so every
   worker decides the same things. The parent sends ranges of
   functions and gets concrete ZIR or bytes back. This needs stage 1
   only, and costs each worker the time and memory of reachability.
2. **The parent sends what reachability decided**, as a frozen value
   (stage 7). This needs stages 2 and 7.

The whole-program passes in the middle need every body in one instance.
So with either way the bodies return to the parent as concrete ZIR and
go out again to be emitted, or the passes themselves are split, which
is not designed. Whether the back half is worth building depends on how
the 69.7 s divides, which has to be measured first.

Before open ZIR is finished there is a cruder experiment with the
compiler as it is, where reachability comes before lowering. Each
worker runs the whole compiler from the same files through
reachability, and the parent hands out ranges of functions to lower,
optimize and emit at `-O1`. It needs stage 1 only. Two things in the
compiler have to change for it. Lowering adds types and globals to the
`WasmModule` today, for the exception tag and for the state machines of
`async` functions and generators, and two workers would add different
things at the same index. And the body of a standard library function
is checked only when something reaches it
([lazy-body-checking.md](./lazy-body-checking.md)), so it has to get
the same types and ids in whichever worker checks it. The experiment
would show how far the per-function work scales. Its own code is thrown
away once libraries are lowered one at a time. Which of these to build
first is [decision 7](#decisions).

### Sending the AST

With a library per worker, a build never sends an AST: the worker that
parses a file also checks and lowers it. An AST crosses when a tool
parses in workers and uses the trees in one instance, as the language
service could. It is also a good first large message to test stage 2
with. It has about 110 node classes, nearly all case classes with
immutable fields, no parent pointers, and no types or symbols on the
nodes (those live in tables keyed by node id). The parser interns
identifiers in a string table, as a fast path for equality that nothing
else depends on, so each worker keeps its own table and identifiers
cross as text. `ScopeBuilder.build` reads one
file too, and its result holds `Symbol` objects that point to their
declaring `Node`s, so the result and the AST travel in one message and
the pointers arrive intact
([What a copy preserves](#what-a-copy-preserves)). Both need the
per-file ids above. Parsing is 1% of a compile, so this is a test of
sending a large tree of user classes more than a speedup.

## Example workloads

Smaller programs come first. Each one is a test and a benchmark for the
stage it needs.

| Workload                                                           | Stage | What it exercises                                                                         |
| ------------------------------------------------------------------ | ----- | ----------------------------------------------------------------------------------------- |
| Echo: send a buffer, get it back                                   | 1     | Start time, round-trip time, bytes per second                                             |
| Mandelbrot rows: the parent sends row numbers, workers send pixels | 1     | Many small requests, large replies, scaling with cores                                    |
| Hash every file in a directory                                     | 2     | A user class in a message, file I/O inside a worker                                       |
| A tree of case classes, sent and compared                          | 2     | Encoder speed per object, with and without identity tracking                              |
| `zena fmt --check` and `zena lint` over a workspace                | 4     | A pool, `map`, errors and diagnostics crossing; a real tool                               |
| SAT portfolio: one formula, several solver settings, first wins    | 4     | An interruptible pool: the losers never await; a formula is integer arrays, cheap to send |
| Parallel parse of the compiler's own sources                       | 4     | 110 node classes, tens of megabytes of tree                                               |
| Check and lower the compiler's libraries, one library per worker   | 1     | `.zir` bytes back to the parent; needs open ZIR lowered before reachability               |
| A search index served by one worker                                | 5     | A remote object, results over a channel, release on drop                                  |

## Implementation order

1. In the compiler, `functionId` for a top-level function, the table of
   function numbers, and the export every worker starts at. The `channels` and `workers` host
   interfaces on wasmtime, and `zena:worker` over them, with byte
   messages. The echo and Mandelbrot workloads, with their
   measurements recorded in this document.
2. `Sendable` in the checker; encoders and decoders; class numbers;
   handles in messages; `Sender<T>`, `Receiver<T>` and `spawn(entry)`.
3. Stop on drop and on cancellation, `join()`, errors across, and
   interruption of a worker that does not await.
4. `WorkerPool`, `run` and `map` for top-level functions; then closures.
5. `Remote` interfaces: the handle and dispatcher classes.
6. The `zena-js` runtime.
7. Frozen values; `SharedBytes`.
8. Worker modules.

In the compiler, per-file node and symbol ids and a written form for
open ZIR's tables are changes of their own, which the `.zir` cache
needs too, and can start at any time. A library per worker can follow
stage 1 once lowering no longer waits for reachability
([open-zir.md](./open-zir.md), stage 3). Sending ASTs to one instance
needs stage 4.

## Decisions

Each row is a choice that is still open. The first option is the
recommendation.

| #   | Question                                            | Options                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| --- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | What code a worker runs                             | **A second instance of the program.** One build, and types agree by construction. / A module emitted per entry from the start: smaller, which matters in browsers, and nothing works until the compiler can do it (stage 8 adds it later). / A separately compiled program: that is an extension.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 2   | How a type becomes Sendable                         | **Inferred for `final`, sealed and case classes and records; declared for extendable classes and interfaces.** / Always declared: every data class says so. / Always inferred from the whole program: errors appear far from their cause.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 3   | Whether a message keeps object identity             | **Yes, for every class instance, with a per-class opt-out if it measures slow.** Needed for a symbol that points at a node. / Trees only: simpler and faster, and a cycle is an error.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 4   | What the compiler rejects in a closure that crosses | **A captured `var` and a write through a captured value; module variables are allowed.** / Also any use of a module variable: rules out per-worker caches. / Only non-Sendable captures: lost writes compile.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 5   | Which interfaces get handles                        | **Interfaces that extend `Remote`.** The declaration says the object stays where it is. / Any interface whose methods all return futures: less to write, and whether a value is copied or referenced follows from a rule the reader has to know.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 6   | Ending a worker that never awaits                   | **An option at spawn and on a pool, off by default, and an error at spawn on a host that cannot interrupt.** On wasmtime, code that can be interrupted checks a counter in every loop, which slows it, and the program is compiled a second time with those checks. / Always on. / Never: such a worker runs until `main` returns.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 7   | What compiler workers exchange first                | **A library's `.zir` bytes: a worker checks and lowers a library and sends back its open ZIR and outline.** One format for the cache and for workers, and byte messages are enough; it waits for open ZIR that is lowered before reachability. / Each worker runs today's compiler through reachability and takes a range of functions to lower and emit: possible now, shows how the per-function work scales, and is thrown away afterwards. / The parent runs reachability and sends what it decided to every worker as a frozen value: needs stages 2 and 7.                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 8   | Names                                               | **`zena:worker`, `Sendable`, `Remote`, `Frozen<T>`.** [isolated-functions.md](./isolated-functions.md) already uses `Sendable` and `Frozen<T>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 9   | What a channel is at the host boundary              | **A queue the host holds, with async `send` and `receive` on its ends.** Many senders, many receivers, and ends that move inside messages. / The same queue, with a receiver's messages read as a `stream<list<u8>>`: one read can take several messages; to be measured in stage 1. / A WIT stream as the channel: one writer and one reader, no buffer, and only the readable end can be passed on.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 10  | How a program names the function a worker starts at | **`functionId(shout)`: a call the compiler handles, which gives the number it picked for the function, typed `FunctionId<F>`.** The name and type are checked like any call, and a reader sees where a function becomes a number. / No call: the compiler turns a function into its number where it is named as the argument for a parameter of a special type (`Isolated<Target, F>`). Shorter, and a plain reference then means something else because of where it stands. / An export per entry function, which the host calls by name: the compiler does the same work to turn the reference into the name, every entry function is in the component's interface, and the closures of stage 4 would each need an export. / The name of an export as a string: needs no compiler change, and a wrong name fails when the worker starts. / A name as a string, which the worker looks up in a registry that the program's own code fills when it starts: the same failure, and the registry is one more thing to keep in step with the code. |
| 11  | How a closure that crosses is marked                | **A call around it, `sendable(() => …)`, which gives a `SendableFunction<F>`.** A function is marked the same way in stage 1, and a reader sees which closures the capture rules apply to. / The type of the parameter the closure is an argument for (`Isolated<Target, Fn>`): `pool.run(() => …)` with nothing around the closure, which is checked and converted because of where it stands.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |

## Alternatives considered

**Waiting for shared-everything-threads.** Threads that share a GC heap
would make most copies unnecessary. No engine Zena runs on has them, and
a design that needs them cannot be used until one does. Workers are
useful now, and their rules were chosen to stay true with a shared heap.

**WIT streams as channels.** A `stream<T>` connects one writer to one
reader with no buffer, and only its readable end can be passed on. A
channel here has many senders and receivers, a bounded buffer, and ends
that travel in messages.
[Why a channel is not a WIT stream](#why-a-channel-is-not-a-wit-stream)
has the comparison and the one place a stream may still be used.

**A worker's entry named by a string.** `spawnWorker('shout')` with
`shout` an export of the program needs no compiler change. Nothing
checks the name until a worker fails to start, and it works only for
exported functions of the entry library, not for a function of a
package or for a closure.

**A function that becomes an id where an id is expected.**
`spawnWorker(shout)`, with a parameter type that makes the compiler
turn a function named there into its number, is the shape
[isolated-functions.md](./isolated-functions.md) proposes, with the
type `Isolated<Target, F>`. `spawnWorker(shout)` looks like a call that
is passed a function value and is not one:
`let f = shout; spawnWorker(f)` is an error. With `functionId(shout)`
the rule that the argument is a name belongs to one function, whose
only purpose is to give the number. `Target`, the type's first
parameter, says where the function runs, and no part of this design
uses it.

**Processes.** `zena:process` can start `zena` again and talk over
pipes. A worker in the same process starts from a module that is already
compiled, shares its parent's file grants without a second command line,
and can be handed channel ends and buffers by the host.

**WIT between workers.** The extension loader already runs a component on
a thread and passes it WIT values. Using it for workers would mean
declaring every message type in WIT, without recursive types or
callbacks, and converting each Zena class to a record and back by hand.
It remains the mechanism for code from another build.

**JSPI as the async driver.** JavaScript Promise Integration suspends the
whole Wasm stack when an import returns a promise. A program then cannot
start two requests and wait for both, because the first suspends
everything. State machines do not have that limit and work on every
host, so Zena's `async` uses them everywhere
([async.md](./async.md)). JSPI is still of interest for one thing:
calling a promise-returning JavaScript function from code that is not
`async`.

**Stackful coroutines.** A suspended task with its own stack costs tens
of kilobytes. A state machine keeps only the variables that are live at
the `await`. A user interface with thousands of waiting views needs the
smaller of the two.

**Actors as a language feature.** An `actor` declaration with `receive`
clauses would give isolation and message passing in one construct. A
`Remote` interface on a worker gives the same isolation with ordinary
classes and methods, and typed results.

**Regions.** An earlier draft grouped objects into regions, allocated
through a context that every `new` consulted, so that a whole graph
could be moved or frozen at once. It is a design for a shared heap.
While values are copied, a message already carries a whole graph.

## References

- [WASI 0.3 concurrency](https://github.com/WebAssembly/component-model/blob/main/design/mvp/Concurrency.md):
  the async ABI the component targets use.
- [Shared-everything threads](https://github.com/WebAssembly/shared-everything-threads):
  the proposal for sharing GC objects between threads.
- [Notes on structured concurrency](https://vorpus.org/blog/notes-on-structured-concurrency-or-go-statement-considered-harmful/):
  the model behind `TaskGroup` and worker lifetimes.
- [Swift `Sendable`](https://docs.swift.org/swift-book/documentation/the-swift-programming-language/concurrency/#Sendable-Types)
  and [Rust `Send` and `Sync`](https://doc.rust-lang.org/nomicon/send-and-sync.html):
  marking the types that may cross a thread boundary.
- [Pony reference capabilities](https://www.ponylang.io/learn/#reference-capabilities):
  unique and immutable references as the two that can be sent.
- [Comlink](https://github.com/GoogleChromeLabs/comlink): remote objects
  over `postMessage`.
