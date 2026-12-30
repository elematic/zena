# Concurrency and Parallelism

## Status

Concurrency inside one program is built. Parallelism inside one program
is built in its first stage: a program can run one of its top-level
functions in a **worker**, on another thread, and exchange byte messages
with it. The later stages in this document are a plan.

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
- Workers and byte channels, [stage 1](#stage-1-workers-and-byte-channels)
  of the design below, in `zena:worker`: `spawnWorker`, which starts a
  worker with a channel in each direction, and `byteChannel` and
  `startWorker` for a program that makes the channels itself. They work
  in a program run by `zena run`, by `zena test`, or by `zena-run`, the
  small binary that runs one compiled program. Function ids
  (`FunctionId<F>`, `functionId`, `functionOf`) need no host, so
  `zena:worker` has them in a program compiled for JavaScript too.
- The first parts of
  [stage 2](#stage-2-sendable-values-and-typed-channels):
  - The compiler knows which types are [Sendable](#sendable-types), and
    a program can bound a type parameter with `Sendable`. A class is
    Sendable only when it declares `Sendable`. Case classes with no
    `var` field and error classes are the exceptions. Of the `Own<T>`
    types, only an owned end of a channel satisfies the bound.
  - Messages written and read in linear memory: `MessageWriter` and
    `MessageReader` in `zena:worker`, with `sendMessage` and
    `receiveMessage` on a channel's ends and on a worker.
  - [Encoders and decoders](#how-encoders-are-built) that the compiler
    writes for a type: `encode(writer, value)` and `decode<T>(reader)`.
    A message can hold numbers, booleans, enums, strings, tuples,
    records, arrays, the classes and interfaces that a program
    declares, and `T | null` of these. A field whose type is a sealed
    class, a class that others extend, or an interface arrives as an
    instance of the class it had in the sender. An instance that a
    message reaches twice arrives as one object, and
    [cycles](#cycles) arrive as cycles. A message can also hold
    [the standard library's collections](#the-standard-librarys-collections):
    `GrowableArray`, `HashMap`, `OrderedHashMap`, `HashSet`,
    `OrderedHashSet` and `Box`, and its
    [value classes](#the-standard-librarys-value-classes): `BigInt`,
    `Decimal`, and eight classes of `zena:time`, `Instant` and `Date`
    among them. It can hold
    [unions of tuples](#unions-of-tuples) such as `Option<T>` and
    `Result<T, E>`, and
    [unions of classes and interfaces](#unions-of-classes) such as
    `Start | Stop` and `Shape | String`. A record can have
    [optional fields](#optional-fields-of-a-record), and a field can
    have the type `Sendable` itself. A message can hold an
    [`Error`](#errors), so a worker can answer with a
    `Result<T, Error>`. An error of any class can be sent. It arrives
    as an instance of its class or of a class above it, with the
    sender's stack trace as text. These do not work yet: the other
    classes of the standard library, and a union that has an array or
    a record among its members, or a tuple beside a class.
  - Channels of values: `Sender<T>`, `Receiver<T>` and `channel<T>()`.
  - `spawn`, which starts a worker at a function that takes a
    `Receiver<In>` and a `Sender<Out>`, and gives a `Worker<In, Out>`
    ([How a typed worker starts](#how-a-typed-worker-starts)).
  - [Channel ends in a message](#channel-ends-in-a-message). A value
    sent on a `Sender<T>` can hold an owned sender or receiver, as in
    `Sender<(String, Own<Sender<FileHash>>)>`, and the end moves to
    whoever receives the value. In a message that a program writes
    field by field, `moveInto` puts an end in the `MessageWriter` and
    `takeFrom` takes it out of the `MessageReader` on the other side.
  - `for await` over a `Receiver<T>` and over a `Worker<In, Out>`.
- [Stage 3](#stage-3-lifetime): `await worker.join()`
  waits for a worker to end, and throws if the worker failed. When the
  worker's entry threw an error, `join()` throws a copy of that error.
  A worker that failed and is dropped before the program learned of the
  failure has it written to standard error. `worker.stop()`, dropping
  a worker, and cancelling the task group it was started in each cancel
  the worker's entry at its next `await` or `checkCancellation()`. A
  worker started with the option `killAfter` is ended by the host,
  wherever it is, when it has not stopped that long after it was asked
  to ([What is built of stage 3](#what-is-built-of-stage-3)).
- The first part of [stage 4](#stage-4-calls-and-pools): a
  `WorkerPool` runs functions of the program in its workers.
  `pool.run(() => hashFile(path))` gives a `Future` of the closure's
  result. The closure runs in a worker, with copies of the values it
  captured. `pool.map(paths, hashFile)` gives the results in the order
  of the items
  ([What is built of stage 4](#what-is-built-of-stage-4),
  [Closures that cross](#closures-that-cross)). A function of a
  `sendable` type is a Sendable value, so a channel can carry
  functions to a worker and a message can hold one in a field.

Not built: the last part of stage 2, an encoder that a class writes for
itself, which waits for a program that needs one
([What a copy skips](#what-a-copy-skips)); the rest of stage 4, which
is cancelling one call, several calls in a worker at a time and
`PoolHandle`; stages 5 to
8 under [Design](#design); and starting a worker on a JavaScript host. The choices that are still open are listed under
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
in bulk. Stage 1 measures what the two loops cost
([What a worker and a message cost](#what-a-worker-and-a-message-cost)).
From stage 2 an encoder writes an object's fields straight into linear
memory and a decoder reads them from it, so a typed message is never
built as a byte array first and copied a second time.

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
- **A message is bytes, and the channel ends that move with them.** An
  end that is sent leaves the sending instance at the call of `send`,
  and belongs to no instance until an instance receives the message.
  When the last receiver of a channel is dropped, the host drops the
  messages still waiting in it, and with them their ends
  ([Channel ends in a message](#channel-ends-in-a-message)).
- **The host reports how a worker ended**: its entry returned, its
  entry threw an error (stage 3), it exited with a code, it trapped,
  the host ended it by force (stage 3), or it could not be started. The text that comes with a trap is for
  people to read. Its wording differs between hosts, and a program must
  not parse it.
- **A worker can be asked to stop.** Stage 3 adds a function `stop` to
  the `worker` resource, and the worker sees a call of it as
  cancellation at its next `await`. Every host can do that much. Ending
  a worker that never awaits needs a host that can kill running
  code, and not every host can. Stage 3 says what a program gets on a
  host that cannot.
- **The host says how many workers can run at the same moment**, which
  is at least one. A program asks with `parallelism()` to size a pool
  (stage 4). A host without threads answers one.

The interfaces use resources, async functions and plain data: records,
a variant, options, tuples and lists. They use no `stream` and no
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
  /// A channel end that a message carries.
  variant end { sender(sender), receiver(receiver) }
  record message { bytes: list<u8>, ends: list<end> }

  resource sender {
    /// Waits while the channel is full. False when no receiver is left.
    send: async func(bytes: list<u8>, ends: list<end>) -> bool;
    clone: func() -> sender;
  }

  resource receiver {
    /// None when the channel is empty and no sender is left.
    receive: async func() -> option<message>;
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
    /// Starts another instance of the calling program. `entry` is a
    /// number and `message` is bytes that the program chose: the host
    /// passes both on and reads neither.
    start: static func(entry: u32, message: list<u8>, input: receiver, output: sender) -> worker;
    /// Waits until the worker has ended.
    wait: async func() -> finished;
  }

  /// In a worker: the `entry`, `message`, `input` and `output` its
  /// parent passed to `start`.
  connection: func() -> option<tuple<u32, list<u8>, receiver, sender>>;
}
```

`entry` is the number of the function the worker starts at
([How a function reference reaches the worker](#how-a-function-reference-reaches-the-worker)).
`message` is the worker's **start message**: bytes the worker has
before it reads anything from a channel. `spawnWorker` passes an empty
one. Stage 2's `spawn` starts the worker at a function of `zena:worker`,
and the start message tells that function which function of the program
to call ([How a typed worker starts](#how-a-typed-worker-starts)).

A channel with several receivers hands each message to one of them, so
several workers can take jobs from one channel. A receiver of a closed
channel reads what is left and then gets `none`.

A stage 1 program sends bytes, and the list of ends is empty. Stage 2
uses the list: a message there also carries senders and receivers,
which move to the instance that receives the message
([Channel ends in a message](#channel-ends-in-a-message)).

The standard library wraps this as `zena:worker`:

```zena
import {spawnWorker, ByteReceiver, ByteSender} from 'zena:worker';

export async function main(): Future<i32> {
  // Makes two channels and starts the worker with one end of each.
  // `worker` keeps the other two ends.
  using worker = spawnWorker(shout);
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
Stage 3 adds a request to stop, which a drop makes too.

#### How a function reference reaches the worker

`spawnWorker(shout)` names the function, and the compiler checks the
name and the function's type as it does for any argument. A name in a
string would be checked by nobody until a worker failed to start.

A reference to a function is an object in the parent's heap, so the
reference itself cannot cross. What crosses is the function's id: a
number that the compiler picks for the function. The parent sends the
number, and the worker looks the function up in a table that the
compiler built into the program. Parent and worker are the same
program, so they have the same table.

```zena
// In zena:worker:
export opaque type FunctionId<F> = i32;
export declare function functionId<F>(f: F): FunctionId<F>;
export declare function functionOf<F>(id: FunctionId<F>): F;

export function spawnWorker(
  entry: FunctionId<WorkerEntry>,
  options: SpawnOptions = {}, // {capacity?: i32}: 16 messages if not given
): Own<Worker>
```

`WorkerEntry` is the type of `shout`:
`(input: Own<ByteReceiver>, output: Own<ByteSender>) => Future<void>`.

`spawnWorker` takes an id, and the `shout` in `spawnWorker(shout)` is a
function. One rule joins the two: the name of a top-level function,
written as the argument for a parameter of type `FunctionId<F>`, becomes
the function's id. The compiler does this at the call, because that is
where it can see which function is named. A `spawnWorker` that took the
function itself, as `entry: WorkerEntry`, could not find the id in its
own body: there `entry` is a variable, and the compiler cannot tell
which function a variable holds. Nor could it look the number up when
the program runs. A function value does not hold its number, each
reference to a function makes a new object, and WebAssembly cannot
compare two function references.
[Alternatives considered](#alternatives-considered) says what a
run-time lookup would take.

```zena
spawnWorker(shout); // a top-level function, named as the argument

let entry: WorkerEntry = if (loud) shout else whisper;
spawnWorker(entry); // error: 'entry' is a variable

let chosen = if (loud) functionId(shout) else functionId(whisper);
spawnWorker(chosen); // accepted: an id is an ordinary value
```

Only an argument of a call or of `new` is converted. Anywhere else a
function's name is the function value, as it is in the rest of the
language: `let id: FunctionId<WorkerEntry> = shout` is a type error.
`functionId(shout)` gives the id in those places. Its argument has to
be a name too, because the compiler has to see which function is named.
A function declared without a body has no id. Neither has an arrow
function: stage 4 has a type of its own for a closure that crosses. The
function's type has to be `F` itself, and not a type that is only
assignable to `F`, because `functionOf<F>` gives back only a function
whose type is `F`.

A generic function has an id for each of its specializations, and `F`
says which one is meant: `functionId<(value: i32) => i32>(same)` is the
id of `same<i32>`. Inside a generic function `F` can name that
function's type parameters, and the id is then of another
specialization in each specialization of the function around it.
`functionId(same)`, where nothing says a type, is an error.

When the program runs, a `FunctionId<F>` is the number and nothing
else. `F`, the function's type, exists for the checker, so
`spawnWorker` cannot be given the id of a function with other
parameters. `functionOf` gives the function to call, and `id as i32`
gives the number.

A program cannot make an id from a number. The type is `opaque`, which
means that only `zena:worker` can make a value of it. `zena:worker` has
a function that makes an id from a number, for the number the host
hands a new worker, and does not export it. So every id a program holds
was made from the name of a function of type `F`, and `spawnWorker`
cannot be passed a number that names no function, or a function of
another type.

`functionId` and `functionOf` are declared without a body because the
compiler writes their code at each call.

A top-level function gets a number only if code that the program can
reach takes its id, so a program that takes none has no table.

The host never calls `shout` itself. In the new instance it calls one
function of `zena:worker`, which the compiler exports as `zena-worker`
from a program that can start a worker. `zena-worker` asks the
host for the worker's `connection`, which holds the number, the start
message and the two channel ends. For a worker that `spawnWorker`
started, the start message is empty: `zena-worker` looks the number up
in the table and calls the function it finds, `shout`, with the two
ends.

A number in the table does what the name of an export does: it names a
function to code outside the instance. The program could export each
entry function instead, and the host could call that export. For a
worker of the same program that saves nothing, costs something, and
does not replace the table. It saves nothing because the compiler would
still have to turn the `shout` of `spawnWorker(shout)` into the export's
name at that call. It costs an entry in the component's interface for
every entry function, where other programs and tools see it. And the
table is needed anyway for the closures that stage 4 sends: a closure is
not a declaration with a name to export, and the worker that runs one
finds its code by number. An export is the right
way to name code in a component that is built separately, and an
extension's functions are named that way
([runtime-components.md](./components/runtime-components.md)).

#### Why a channel is not a WIT stream

The component model has a type for values that arrive over time,
`stream<T>`, and one for a value that arrives later, `future<T>`. Zena
binds both: a `stream<u8>` from WASI is a `Stream<u8>` in a program. A
channel is something else, for three reasons.

- A stream has one writer and one reader. A queue of jobs that several
  workers take from has many readers, and many workers write results to
  one queue.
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
call. Whether that is faster has not been measured, and
[decision 9](#decisions) records the choice. A stream of bytes between
a worker and a file or a socket is an ordinary `Stream<u8>` and needs
nothing from this design.

#### What a worker and a message cost

Two programs in `examples/workers/` measure this stage. The numbers are
from `zena run` on wasmtime, on a machine with 16 cores.

`echo.zena` starts a worker that sends back each message it gets.

| Measured                                                 | Time    | Rate     |
| -------------------------------------------------------- | ------- | -------- |
| Start a worker, send it an empty message and get it back | 0.5 ms  |          |
| An empty message to a running worker and back            | 36 µs   |          |
| 4,096 bytes to a running worker and back                 | 49.5 µs | 165 MB/s |
| 65,536 bytes to a running worker and back                | 208 µs  | 630 MB/s |
| 1,048,576 bytes to a running worker and back             | 2.86 ms | 733 MB/s |

The rate is the bytes that crossed, which is twice the message's size
because it crossed in both directions, divided by the time; a megabyte
here is a million bytes. Each crossing copies the message out of the
sender's heap and into the receiver's.

The 36 µs of an empty message is what a round trip costs before any
bytes: two `send` calls and two `receive` calls into the host, and each
message wakes the thread that waits for it. A job that takes less time
than that is cheaper to run where it is.

Most of the time for a large message goes to two loops in the program,
and little of it to the channel. A `FixedArray<u8>` lives in the GC heap, and the host reads
and writes linear memory. So a message is copied four times in each
direction: by a loop in the sender from the array into linear memory, by
the host out of that memory, by the host into the receiver's memory, and
by a loop in the receiver into a new array. The host's two copies are
`memcpy`. The two loops are Wasm code that moves at most four bytes each
time around, because Wasm has no instruction that copies between a GC
array and linear memory.

`MessageWriter` and `MessageReader` of `zena:worker` leave the loops
out. A writer keeps a message in linear memory from the start:
`writeF64` is one store there. `sendMessage` hands the host the
writer's bytes, `receiveMessage` gives a reader the bytes the host
wrote, and `readF64` is one load. `echo.zena` measures them with
messages of `f64` numbers. As in the table above, a time is for one
round trip and a rate counts the bytes of both directions:

| Measured                                                                    | Time    | Rate        |
| --------------------------------------------------------------------------- | ------- | ----------- |
| 4,096 bytes that are in linear memory already, to a worker and back, unread | 36 µs   | 225 MB/s    |
| 65,536 bytes, the same way                                                  | 41 µs   | 3,200 MB/s  |
| 1,048,576 bytes, the same way                                               | 119 µs  | 17,700 MB/s |
| 512 numbers (4,096 bytes): written, sent, read and written back, sent, read | 45 µs   | 183 MB/s    |
| 8,192 numbers (65,536 bytes), the same way                                  | 155 µs  | 850 MB/s    |
| 131,072 numbers (1,048,576 bytes), the same way                             | 1.94 ms | 1,080 MB/s  |

The first three rows are the channel alone. The parent sends a message
it wrote before the clock started, and the worker answers with one it
wrote once, so nobody writes or reads a number. A megabyte there and
back then takes 83 µs more than the empty message of the first table.

In the last three rows the parent writes every number, the worker reads
every number and writes it into its answer, and the parent reads every
number of the answer. That is four passes over the numbers for a round
trip, and they take nearly all of the time. The megabyte takes 1.82 ms
longer written and read than unread, which is about 3.5 ns for each of
its 524,288 writes and reads. The store or load is a fraction of that.
The rest is the call of `writeF64` or `readF64`, which happens once for
each number, and what the call does around the store: it loads the
writer's length and capacity from the writer object, compares them, and
stores the new length.

Even so, the megabyte of numbers takes two thirds of the 2.86 ms that
the megabyte `FixedArray<u8>` of the first table takes, and the
2.86 ms does not include turning numbers into bytes and back.

The compiler's encoders ([How encoders are built](#how-encoders-are-built))
do not call the writer for each number. `echo.zena` sends a
`FixedArray<f64>` on a `Sender<FixedArray<f64>>`, and the worker sends
back the array it received. Each side's encoder asks the writer once for
the room of the whole array and stores the elements in a loop, and each
side's decoder makes a new array and loads into it. As in the tables
above, a time is for one round trip and a rate counts the bytes of both
directions:

| Measured                                                                                     | Time    | Rate       |
| -------------------------------------------------------------------------------------------- | ------- | ---------- |
| An array of 512 numbers (4,096 bytes) to a worker and back                                   | 41 µs   | 200 MB/s   |
| An array of 8,192 numbers (65,536 bytes), the same way                                       | 78 µs   | 1,690 MB/s |
| An array of 131,072 numbers (1,048,576 bytes), the same way                                  | 0.72 ms | 2,900 MB/s |
| An array of 1,000 records `{id: i32, at: (f64, f64), station: String}`, to a worker and back | 0.26 ms |            |
| An array of 100,000 such records, the same way                                               | 32 ms   |            |

The megabyte of numbers takes 0.72 ms. That is a quarter of the 2.86 ms
of the megabyte `FixedArray<u8>` in the first table, and under half of
the 1.94 ms of the same numbers written one `writeF64` at a time in the
second table. The 0.72 ms also includes making two arrays of a megabyte,
one on each side, which the 1.94 ms does not.

The records each hold a string of about ten bytes. A record with a
string does not take the same number of bytes each time, so the encoder
of the array cannot work out where each record goes from its index. It
calls the record type's encoder for each record, and the array's
decoder calls the record type's decoder. A record arrives as three
objects: the record, the pair and the string. That takes about 130 ns
for a record in each direction, and 160 ns when the array is large.

`echo.zena` sends the same data as instances of a `final` class with
those three fields, and a full binary tree of instances that each hold
a number and two children:

| Measured                                                        | Time    | For an instance, each way |
| --------------------------------------------------------------- | ------- | ------------------------- |
| An array of 1,000 class instances with the fields of the record | 0.26 ms | 130 ns                    |
| An array of 100,000 such instances                              | 28 ms   | 141 ns                    |
| A tree of 1,023 instances, to a worker and back                 | 0.14 ms | 68 ns                     |
| A tree of 65,535 instances, the same way                        | 6.9 ms  | 53 ns                     |

An instance costs about what a record of the same fields costs: 130 ns
against 122 ns in the array of 1,000. The sender and the receiver each
do more for an instance than for a record: they give it a number and
keep it in a list, and they write and fill an array of instances after
the instances exist ([What a copy preserves](#what-a-copy-preserves)).

About 5 ns of the difference is one compare. An instance holds the
number it had in the last message it was in, and the sender asks with
`===` whether its list has this instance at that number. In this
workload the answer is always no, because no instance is in a message
twice. The two operands are `anyref`s, and `===` on two `anyref`s that differ goes
on to test whether either is an interface value
([interface-type-tests.md](interface-type-tests.md), "Identity"), which
these never are.

These times give no reason to add what [decision 3](#decisions) keeps
open, a class whose instances are written without a number.

`echo.zena` also sends values whose class the receiver learns from the
message ([Types with several classes](#types-with-several-classes)).
The tree is the same tree, declared as a sealed class with a case for
a leaf and a case for a node. The array holds instances of one case of
a sealed class that has sixteen cases, each with one `i32` field, and
the workload sends such an array for each of the sixteen cases:

| Measured                                                      | Time    | For an instance, each way |
| ------------------------------------------------------------- | ------- | ------------------------- |
| A tree of 1,023 instances of the sealed class, there and back | 0.13 ms | 65 ns                     |
| A tree of 65,535 such instances                               | 6.5 ms  | 49 ns                     |
| An array of 1,000 instances of the case that is fastest       | 0.14 ms | 68 ns                     |
| An array of 1,000 instances of the case that is slowest       | 0.15 ms | 77 ns                     |

The sealed tree takes the same time as the tree of `final` classes:
the large trees take between 6.4 and 8.4 ms from run to run, whichever
of the two they are. The sender finds an instance's case by testing for
one case after another. It tests an instance of one of the sixteen
cases once and an instance of another sixteen times. The fastest and
the slowest case differ by 9 ns for an instance, so fifteen tests cost
9 ns or less, and one test about half a nanosecond.

A `String` or a `FixedArray<u8>` inside a message is still copied by a
loop on each side, because its bytes are in the GC heap.

`mandelbrot.zena` renders a picture of 1024 by 1024 pixels a row at a
time. The parent puts the row numbers on one channel that every worker
reads, 4 bytes each. Each worker puts a row's pixels, 1024 bytes, on one
channel that the parent reads. A row takes about 190 µs to compute.

| Workers                     | Time   | Times as fast |
| --------------------------- | ------ | ------------- |
| None: the parent renders it | 193 ms | 1             |
| 1                           | 205 ms | 0.94          |
| 2                           | 103 ms | 1.87          |
| 4                           | 54 ms  | 3.6           |
| 8                           | 31 ms  | 6.2           |

One worker takes 12 ms longer than none, which is 12 µs for each row's
request and reply. That is less than the 36 µs of an echo because the
parent keeps two requests waiting for each worker. A worker that
finishes a row finds the next request in the channel, so it does not
sleep and nothing has to wake it.

### Stage 2: Sendable values and typed channels

The compiler learns which types can be put in a message and writes their
encoders. Channels get a type parameter, and an entry's parameters say
what the worker receives and sends:

```zena
import {spawn, Receiver, Sender} from 'zena:worker';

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
  using worker = spawn(hashFiles); // Own<Worker<String, FileHash>>
  await worker.send('README.md');
  worker.close(); // no more paths: the worker's loop ends
  for await (let hash in worker) {
    console.log(hash.path);
  }
  await worker.join(); // waits for hashFiles to return
  return 0;
}
```

`spawn` takes a function id, as stage 1's `spawnWorker` does, so
`hashFiles` becomes its id at the call. The function's two parameters
say what the worker receives and what it sends: here a receiver of
`String` and a sender of `FileHash`. `FileHash` is a class the program
wrote, and a value of it arrives in the parent as a `FileHash`, with its
methods.

`spawn` is built, and so is `Worker<In, Out>` with the methods `send`,
`receive`, `close`, `wait` and `join`. `await worker.join()` throws
when the worker failed ([stage 3](#stage-3-lifetime)).
`await worker.wait()` gives how the worker ended as a value.

A `for await` over a `Receiver<T>` takes values until the channel is
empty and every sender is gone. A `for await` over a `Worker<In, Out>`
does the same with the worker's output, so it ends when the worker has
ended and everything it sent is read. The loop uses the receiver or the
worker and does not take it. It does not close it either: a loop that
`break`s leaves the rest of the values in the channel, and a later loop
or `receive` takes them. Each step of the loop is a `receive`, because
the host has no way to ask whether a message is there without waiting
for one.

`spawnWorker` keeps its name and its byte channels, and what it returns
is now called a `ByteWorker`. `spawn` is a second function, and not
`spawnWorker` with a second signature. The two signatures would differ
only in the type of the id they take, and the compiler cannot yet
generate code for two such signatures of one function
([#1816](https://github.com/elematic/zena/issues/1816)).

##### How a typed worker starts

The worker has to wrap its two byte channel ends as a `Receiver<String>`
and a `Sender<FileHash>` before it calls `hashFiles`. `zena-worker`
serves every worker of the program, so it does not know those types.
A generic function of `zena:worker` does the wrapping:

```zena
async function runTyped<scoped In extends Sendable, scoped Out extends Sendable>(
  entry: FunctionId<(input: Own<Receiver<In>>, output: Own<Sender<Out>>) => Future<void>>,
  input: Own<ByteReceiver>,
  output: Own<ByteSender>,
): Future<void> {
  await functionOf(entry)(new Receiver<In>(input), new Sender<Out>(output));
}
```

A generic function has an id for each of its specializations, and the
type of the id says which one
([How a function reference reaches the worker](#how-a-function-reference-reaches-the-worker)).
`spawn<In, Out>` asks for the id of `runTyped` at a type that has its
own `In` and `Out` in it, so `spawn<String, FileHash>(hashFiles)` gets
the id of `runTyped<String, FileHash>`. Two numbers then go to the
worker. `spawn` passes the number of `runTyped<String, FileHash>` to the
host as `entry`, and the number of `hashFiles` as the start message, in
four bytes.

In the worker, `zena-worker` sees a start message that is not empty. It
looks up the function that has the number `entry`, and calls it with
the number from the start message and the two byte ends. `zena-worker`
is one function for every worker of the program, so it has no `In` and
`Out` to write the type of `runTyped<String, FileHash>` with. It does
not need that type. `In` and `Out` appear in the type of `runTyped`
only inside the type of an id, and an id is a number when the program
runs. So every specialization of `runTyped` takes a number and two byte
ends, and `zena-worker` calls whichever one it finds as a function that
takes those.

The lookup is `functionHeldAs`, a function of `zena:worker` that a
program cannot import. It does not let a program call a function by a
number of its choice. Like `functionOf`, it finds a function only if
code that the program can reach takes the function's id. And the only
number it is ever given is the `entry` of a worker that `spawn` started.

The number of `hashFiles` is a start message and not the first message
on the worker's input channel, for two reasons. `spawn` is not an async
function, so it could not wait for a `send` to finish. And `runTyped`
would have to read one message that is not an `In` from the byte
receiver before wrapping it as a `Receiver<In>`. With a start message,
the channel holds only values of `In`.

A `FunctionId<F>` is itself a Sendable value (the list is below): its
number is what crosses, so a message can name a function for the
instance that gets the message to call.

#### Channel ends in a message

A sender or a receiver is an **end** of its channel, and an end can
travel in a message.

A request often has to say where its answer goes. A parent that sends
requests to a worker can make a channel for each answer and send that
channel's sender along with the request:

```zena
type Request = (String, Own<Sender<FileHash>>);

using worker = spawn(hashFiles);
let (reply, replies) = channel<FileHash>();
await worker.send(('README.md', reply));
// The answer arrives on `replies`.
```

The worker reads each request from the receiver its entry function was
given, and answers on the sender that came with it. Its second
parameter, `answered`, sends to the parent, which reads it with
`worker.receive()`. The worker says there, at the end, how many
requests it served:

```zena
async function hashFiles(
  requests: Own<Receiver<Request>>,
  answered: Own<Sender<i32>>
): Future<void> {
  var count = 0;
  while (let (true, (path, reply)) = await requests.receive()) {
    await reply.send(new FileHash(path, sha256(await readFile(path))));
    count += 1;
  }
  await answered.send(count);
}
```

`worker.send` takes `reply` from the parent, as passing an `Own` value
to any function does, so the compiler rejects a use of `reply` after the
call. The `reply` that the worker's `receive` returns is the worker's.
The worker drops it at the end of each turn of the loop. It was the only
sender of the channel that the parent made for the answer, so that
channel is closed then: the parent's `replies.receive()` gives the
answer, and the call after that returns `(false, _)`.

Four classes can be in a message this way, each as an `Own`:
`Sender<T>`, `Receiver<T>`, `ByteSender` and `ByteReceiver`. A
`Borrow` of one cannot, because a borrow does not own the end it would
give away.

##### Ends in a message written field by field

A program that writes its messages with a `MessageWriter` moves an end
in with `moveInto`:

```zena
let (reply, replies) = byteChannel(1);
using request = new MessageWriter();
request.writeString('README.md');
reply.moveInto(request);
await worker.sendMessage(request);
// The answer arrives on `replies`.
```

The worker reads each request from `input`, the receiver its entry
function was given. It takes the sender out of the request with
`takeFrom` and answers on it:

```zena
using request = new MessageReader();
while (await input.receiveMessage(request)) {
  let path = request.readString();
  let reply = ByteSender.takeFrom(request);
  await reply.send(sha256(await readFile(path)));
}
```

`moveInto` is a method of `ByteSender`, `ByteReceiver`, `Sender<T>` and
`Receiver<T>`. It takes the end it is called on, so after
`reply.moveInto(request)` the compiler rejects a use of `reply`, as it
does after any move. `takeFrom` is a static method that the receiving
instance calls with the message it received. The end it returns is that
instance's from then on. For a `Sender<T>` or a `Receiver<T>` the
caller names the type, `Sender.takeFrom<FileHash>(request)`, because a
message does not say what a sender in it sends. Nothing checks the type
the caller names, as nothing checks it in `new Sender<T>(bytes)`.

A message keeps its ends in a list beside its bytes, in the order they
were moved in, senders and receivers together. `takeFrom` takes the
next end of that list. It throws when the list has no end left, and
when the next end is a receiver where a sender was asked for, or the
other way round. The bytes do not mark where an end was moved in. So
the program that reads a message calls `takeFrom` in the order the
program that wrote it called `moveInto`, just as it reads the fields in
the order they were written. Where a call of `takeFrom` falls between
the reads of fields makes no difference.

##### When a message is given up

`sendMessage` calls the host's `send`, which takes the bytes and the
list of ends in one call. The ends leave the sending instance at that
call, even when the call then returns false because the channel has no
receiver left. From the call until an instance receives the message,
the host holds the ends, and no instance can use them.

**When a message is given up, the ends still in it are dropped**, as a
variable that goes out of scope drops the end it holds. A sender that
is dropped no longer keeps its channel open, and a receiver that is
dropped no longer counts as someone who can read. A message is given up
in each of these cases:

- The writer is cleared or disposed before the message is sent.
- `sendMessage` returns false, because the channel has no receiver
  left.
- The message waits in a channel, and the channel's last receiver is
  dropped. A channel can have several receivers, since `clone` gives
  another. The host drops the waiting messages when the last one goes.
- The message is received with `ByteReceiver.receive()`, which gives
  the bytes alone, and not with `receiveMessage`.
- The reader receives the next message, or is disposed, before the end
  is taken out.

The host drops the waiting messages so that their ends are dropped, and
whoever waits at the other end of one of those channels stops waiting.
The design that was turned down keeps a channel, and what waits in it,
until the channel's last sender is dropped too. A request that nobody
will read would then keep its reply sender until the last sender of
requests is gone, and the instance that waits for the reply would wait
that long. And a message that holds a sender of the channel it waits in
would keep that channel for good, because that sender is never dropped.

One case is not handled. A program can move the only receiver of a
channel into a message and send that message on the same channel.
Nobody can read the channel then, and the receiver in the message is
never dropped, so the channel never closes: a `send` to it succeeds
until it is full and waits forever after that. The host does not look
for this.

The alternative was a number in the bytes. An instance would hand an
end to the host for a number, write the number into the message, and
the receiving instance would hand the number back for the end. The
host's `send` and `receive` would take and give bytes alone. But the
host would not know which numbers a message holds, so it could not drop
the ends of a message that is given up, and any instance could ask for
an end by a number it made up.

##### What the compiler writes for an end

`Sender<T>.send` writes its value with the encoder that the compiler
makes for `T`, and `Receiver<T>.receive` reads it with the decoder
([How encoders are built](#how-encoders-are-built)). Where `T` has an
owned end in it, the encoder calls `moveInto` on the end, with the
writer that the value is written to, and the decoder calls `takeFrom`
with the reader. Both visit the elements of a tuple in the order the
type lists them. So the two ends of
`(Own<Receiver<i32>>, i32, Own<Sender<i32>>)` are moved in and taken
out in the same order, and each arrives in its place. The encoder
writes no bytes for an end.

An end in a typed message is the value itself or an element of a tuple,
at any depth. The ownership rules allow an `Own` value in neither a
record nor a class that is not a resource class, so a request with a
sender for its answer is a tuple today, and not a case class.

For `Own<Sender<i32>> | null` the encoder writes one byte that says
whether there is a sender, as it does for any `T | null`, and moves the
sender in only when there is one. The decoder reads the byte and takes
an end out only then.

Only `Sender<T>`, `Receiver<T>`, `ByteSender` and `ByteReceiver` can be
in a message as an `Own`. The compiler finds the four by their
declarations in `zena:worker`. A class that a program names `Sender` is
not one of them, and neither is any other resource class: the checker
reports `'Own<File>' is a handle to a resource` where a type that holds
an `Own<File>` is given for a `Sendable` type parameter.

A type parameter takes a type with an `Own` value in it only when it is
declared `scoped` ([ownership.md](./ownership.md)). So the type
parameters of `Sender`, `Receiver`, `Worker`, `channel`, `spawn`,
`encode` and `decode` are `scoped T extends Sendable`. The same code
serves a `T` with no `Own` value in it, which is most of them.

Inside a function or class with a `scoped T`, a value of type `T` has
to be passed on or dropped on every path, and the compiler reports a
path that does neither. `send` has one such path. A program can close a
sender with `close()` and still hold it. `send` on it returns false
without encoding the value, and it drops the value there, which drops
each end in it. A value that was encoded and then not delivered, because the
channel has no receiver left, is a message that is given up, and its
ends are dropped as
[When a message is given up](#when-a-message-is-given-up) says. Either
way, a channel whose only sender was in the value is closed, and a
`receive` that waits on it returns `(false, _)`.

One case leaves an end open longer than it should be. A decoder takes
the ends out of the message as it goes. If it then throws, because the
bytes that follow are not a value of the type, the ends it has taken
are in objects that no variable holds. Nothing drops them, so they stay
open until the instance ends. A message that a `Sender<T>` wrote is
always a value of `T`. So this happens only where a program names the
type itself, with `new Receiver<T>(byteReceiver)` or
`Receiver.takeFrom<T>(message)`, and the channel's senders write
something that is not a `T`.

#### Sendable types

`Sendable` is an interface the compiler knows, like `Hashable`. It has
no members, and a program uses it as the bound of a type parameter:
`function send<T extends Sendable>(value: T)`. It is declared in
`zena:core`, so that the standard library's classes can declare it, and
programs import it from `zena:worker`. These types are Sendable:

- Primitives, enums, `String` and `BigInt`.
- Records, tuples, arrays and unions whose parts are Sendable.
- A class whose declaration says so: `class Job implements Sendable`.
  The compiler then checks that the class's fields are Sendable, private
  fields, the fields of its superclasses and the fields that a mixin
  adds included. A `final` class declares it as any other class does.
- A class under a class that declares it, and a class that implements
  an interface whose declaration says so:
  `interface Shape extends Sendable`. The compiler checks the fields of
  each such class as well.
- A generic class, for the type arguments its declaration names in a
  `when` block:
  `when (K extends Sendable, V extends Sendable) implements Sendable {}`.
  `HashMap`, `MapEntry` and `Box` declare it this way, so
  `HashMap<String, FileHash>` is Sendable and
  `HashMap<String, () => void>` is not. The compiler checks the class's
  fields under the block's bounds. A subclass's own fields are checked
  with no bounds, because the block's bounds are on the superclass's
  type parameters: a subclass with a field of its own type parameter's
  type writes a `when` block of its own.
- A case class whose fields are all Sendable and none of whose fields
  is a `var`, such as
  `class FileHash(path: String, digest: FixedArray<u8>)`. It declares
  nothing. A generic case class is Sendable for the type
  arguments that make its fields Sendable. A case class with a `var`
  field declares `Sendable`, as an ordinary class does.
- A sealed class each of whose variants is Sendable.
- `Own<R>` for a resource class the host can move. Today these are the
  ends of a channel: `Own<Sender<T>>`, `Own<Receiver<T>>`,
  `Own<ByteSender>` and `Own<ByteReceiver>`
  ([Channel ends in a message](#channel-ends-in-a-message)). Remote
  objects and byte buffers come later. The value moves.
- A `FunctionId<F>`. It crosses as its number.
- A function of a `sendable` type, such as `sendable () => Hash`. It
  crosses as two function ids, from which the receiver finds its
  code, and a copy of the values it captured
  ([Closures that cross](#closures-that-cross)).
- `Error`, and a class that extends it, directly or through other
  classes, whose fields are all Sendable, whether or not other classes
  can extend it. A value of the type `Error` can be an instance of a
  class with a field that is not Sendable, such as a function. The copy
  is then an instance of the nearest class that the original's class
  extends and that a message can hold, without the fields declared below
  that class. `Error` itself is always such a class. The stack trace
  crosses as text ([Errors](#errors)).

These are not: `Borrow<T>`, `Future<T>`, `Stream<T>`, a host
reference such as a JavaScript object, a resource class the host
cannot move, such as an open file, and a function of an ordinary
function type, such as `() => Hash`. Stage 4 says where a closure gets
a `sendable` type and what the compiler then checks in it.

A class is not Sendable because its fields happen to be. By writing
`implements Sendable`, the author of a class says that the receiver can
use a copy of an object in place of the object. A class whose author
did not write it cannot be in a message. Two things follow from that.
A class is never copied only because another class has a field of it.
And a package that adds a field holding a function to one of its
classes breaks no program, unless the package had declared the class
Sendable. [sendable-survey.md](./sendable-survey.md) compares the rule
with what other languages do and gives the reasons in full. These are
[decisions 2 and 14](#decisions).

A case class without a `var` field is the exception because a program
already treats two of them with equal fields as the same value: `==`
compares them by their fields, and none of the fields can be assigned.
An error has a rule of its own because a worker has to be able to
report any failure.

A case class, an error class and a record that are Sendable do not
implement the interface, so a test when the program runs,
`value is Sendable`, would answer no for one of their values. The
compiler therefore refuses `is Sendable`, `as Sendable` and
`case Sendable`, unless it can already tell from the value's type that
the value is Sendable. Swift treats its `Sendable` the same way.

#### What a copy preserves

A copy has the same class as the original and equal fields. The one
exception is an error of a class that a message cannot hold
([Errors](#errors)). Within one
message, a class instance that is reached twice arrives as one object.
Suppose a message holds a `Symbol` and the `Node` that declares it, and
the `Symbol` has a field that points to that `Node`. After decoding, the
field of the received `Symbol` points to the received `Node`. Cycles
arrive as cycles.

Records, tuples and strings have no identity that a program relies on,
so the encoder writes them where they occur.

Two messages are two copies. Sending the same object twice gives the
receiver two objects.

##### How the encoder knows an instance

To recognize a class instance it has already written, the encoder needs
to look the object up, and Wasm GC gives an object no address. So each
instance holds a number: every class has one more field than its
declaration, an `i32` that programs cannot name, and a subclass inherits
its superclass's. A `MessageWriter` keeps a list of the instances it has
written to the current message. When the encoder reaches an instance,
it reads the field and asks the writer whether the list holds this
instance at that position. If the list does not, the encoder has reached
the instance for the first time: the writer adds it to the list, and the
encoder stores its position in the field and writes its fields. That
position is the instance's number in the message. If the list does hold
the instance there, the encoder writes the number in place of the
fields.

The field can hold a number from an earlier message, or from another
writer. The check against the list covers that: a number counts only
when the list of this writer holds this instance there. So nothing has
to reset the fields after a message.

Which classes end up in messages is known only after the compiler has
laid out every class. So in a program that imports `zena:worker`, every
class gets the field. `String` does not: a string is written as its
text wherever it occurs. The optimizer then removes the field from each class
whose field no encoder reads, as it removes any field that is never
read. That pass runs at `-O1`, the default level, and above. At `-O0`
every object of such a program is four bytes larger,
which on wasmtime adds 16 bytes to an object whose size was a multiple
of 16. A program that does not import `zena:worker` has no such field at
any level.

The other mechanism considered was a map from an object to its number,
keyed by the identity hash that
[weak-references.md](./weak-references.md) describes. The hash is
itself a hidden field, and the map adds a lookup and an entry for every
object.

Both cost something for every object, including the objects of a plain
tree. If the tree workload in [Example workloads](#example-workloads)
shows the cost is high, a class could opt out and be written where it
occurs, like a record. This is [decision 3](#decisions).

##### Arrays

An array that a message reaches twice arrives as two arrays. A
`FixedArray<T>` is a WebAssembly array with nothing around it, and a
WebAssembly array has no place for the number. An instance of a class
that has a `FixedArray<T>` field arrives as one object, with one array
inside. Whether a bare array should keep its identity too is
[decision 11](#decisions).

##### Cycles

Suppose a `Folder` has a field `var parent: Folder | null` and an array
of its children, and each child's `parent` is the folder whose array
holds the child. If the encoder wrote each child inside its parent, it
could write a child's `parent` as the parent's number. The decoder
could not read that. A decoder makes an instance with all of its fields
at once, so it would read the child before it makes the parent, and the
child's `parent` would be the number of an object that does not exist
yet.

So two parts of a value are left out where they occur and written
later. They are called its late parts:

- A field that can be assigned and can be `null`, when its value can
  hold a class instance: `var parent: Folder | null`. The decoder makes
  the instance with `null` in that field.
- The elements of an array, when an element can hold a class instance.
  The decoder makes the array at its length with `null` in every place.
  No program sees those: `decode` returns after the elements are in.

The encoder writes an instance without its late fields, and such an
array as its length alone. Each instance and array that has late parts
goes into a queue that the writer keeps. When `encode` has written the
value, it takes the queue's first entry, writes that entry's late
parts, and goes on until the queue is empty. Writing late parts can
reach more instances and arrays, which join the end of the queue.

`decode` does the same. It reads the value, and each instance and array
it makes with late parts goes into the reader's queue. Then it takes
the entries in turn, reads the late parts of each and assigns them.
Both queues give their entries back in the order they got them, so
`decode` reads the late parts in the order `encode` wrote them. When
`decode` reads a late part, every instance that `encode` wrote before
that part already exists.

A late field is not written inside its instance. So a linked list whose
links are late fields is written one node after the other, however long
it is: a test sends one of 50,000 nodes with links both ways. A linked
list whose links cannot be assigned is still written with each node
inside the one before. The encoder calls itself once for each node of
such a list, so a very long one can run out of stack.

That covers nearly every cycle a program can build. A constructor
cannot hand out the object it is making before the object's fields have
their values, so in every cycle some field or array element was
assigned after the object that holds it was made. Only one kind of
field can be assigned and is still written with its instance: a `var`
field whose type cannot be `null`, such as a tuple with an instance in
it. Such a field cannot be late, because `null` is not a value of its
type and the decoder would have nothing to put in it until then. A cycle
that closes only through such fields is an error in the sender. To find it,
the writer keeps a flag for each instance in its list, which is set
while the encoder writes the fields that go with the instance. When the
encoder reaches an instance whose flag is set, `encode` throws "a
worker message cannot hold an object that leads back to itself only
through fields that cannot be null".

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

For the same reason a decoder does not check that a value it reads
belongs to its type. It does not evaluate the `where` condition of a
refinement type, it does not compare a text with the literals of a type
such as `'read' | 'write'`, and it runs no `invariant` of a class.

The checks a decoder does make keep it from reading outside the
message, from making an array larger than the message could fill, and
from handing out an object as a class it is not:

- The bytes it is about to read are in the message.
- An array's length fits in the bytes that are left.
- A message writes a number for the class of an instance of a type with
  several classes
  ([Types with several classes](#types-with-several-classes)), and a
  number for the member of a union that a value is. The decoder checks
  that the type has a class or a member with that number.
- A message writes an instance once, and a number where the instance is
  reached again
  ([How the encoder knows an instance](#how-the-encoder-knows-an-instance)).
  The decoder checks that the object it read under that number is an
  instance of the class it is reading now.

A message that is read as another type than it was written as can fail
one of these. A program can cause that by calling `decode` on a message
it received as bytes, or by making a `Receiver<T>` from a `ByteReceiver`
whose senders write another type. Such a message can also pass all
four, and then the program gets wrong values of the right types.

So the rule is: the decoder of a type trusts its encoder, because one
run of the compiler wrote both. Today the two are functions of one
module. With the worker modules of
[stage 8](#stage-8-worker-modules-and-parallel-loops) they can be in two
modules, which one run of the compiler still emits from one program. The
rule would stop holding if two modules that were compiled separately
exchanged these messages. The module that reads would then have to check
each value against its own declaration of the type, the conditions,
literals and invariants included, and the two would have to agree on the
layout of a message, which today is whatever one run of the compiler
chose. Nothing in this design sends a message between separately
compiled modules. Where a program works with code that was compiled
separately, that code is an extension (`zena:extensions`), and the two
exchange values through a WIT interface. The host copies those values
and checks them against the interface's types as they cross.

A copy cannot carry what only means something in its own instance. An
index into a module-level table is an example: the receiver's table is a
different table. For those cases a class declares a pair of functions,
`[Sendable.encode]` and a static `[Sendable.decode]`, and the compiler
calls them in place of the field-by-field ones. A class of interned
names sends the name's text and interns it again in `decode`. A class
that holds a cache sends everything but the cache, and the receiver
computes the cache again. The pair is not built. It waits until some
class in a real program needs it, and what the two functions take and
return, [decision 12](#decisions), stays open until then.

Under the first option of that decision, `encode` returns a value of
another Sendable type and `decode` takes one. The type that `encode`
returns has to be the type that `decode` takes. The interface does not
have to become `Sendable<W>`, with `W` for that type, to make sure of
it. Both functions are declared on one class, so the compiler compares
the two types where it checks the class. `Sendable<W>` would be needed
only if a generic function called `encode` on a value of its own type
parameter `T extends Sendable<W>`. No program has a reason to call the
pair: the compiler's encoders and decoders call it.

When `decode` runs is open too, whatever the pair looks like. A decoder
fills in two kinds of parts only after every class instance in the
message exists ([Cycles](#cycles)): the elements of an array that can
hold instances, and a field that can be assigned and can be `null`. If
the decoder called a class's `decode` at the place in the message where
it first reaches the object, `decode` would find such arrays and fields
still empty in what it reads.

#### How encoders are built

The compiler already writes members for a class from its fields: `==`
and `hashCode` for a case class, and the code that drops the fields of a
resource class. Encoders are a third case.

A class gets an encoder when one of its values can appear in a message:
it is the type of a channel, or of a field of such a type, and so on
down; or it implements a Sendable interface that appears there. A
program that starts no worker has no encoders.

##### Types with several classes

A value of some types can be an instance of more than one class:

```zena
sealed class Shape {
  case Circle(radius: f64)
  case Square(side: f64)
}

class Drawing(shapes: FixedArray<Shape>)
```

The decoder of a `Drawing` has to learn from the message whether an
element is a `Circle` or a `Square`. The same holds for a field whose
type is a class that others extend, an abstract class, or an interface.
This document calls such a type an open type.

For each open type in a message, the compiler lists the classes whose
instances a value of the type can be: the type itself when it is a
class that can have instances, and the classes that extend or implement
it. A class that the program never makes an instance of is not in the
list, and neither is an abstract class. A class's place in the list is
its number. The sender and the receiver have the same list, because
both run the same module.

The encoder of an open type writes the number of the instance's class
as an `i32`, and then calls the encoder of that class, which writes
the instance as it would for a `final` class. To find the class, the
encoder tests the instance against each class of the list with
WebAssembly's `ref.test`. That test also passes for an instance of a
subclass, so a class is tested after the classes that extend it. The
list has every class the program can make, so one test passes. The
decoder reads the number and calls the decoder of that class. It
throws when the list has no such number, which a message that was
written as another type can cause.

So the classes of a hierarchy need no method for this, and an instance
is no larger for it. The cost is the tests: about half a nanosecond for
each class tested before the instance's own
([What a worker and a message cost](#what-a-worker-and-a-message-cost)).

The alternative is to give each class with an encoder a number in its
type information. Every instance points to the type information of its
class, and a test for an interface already reads it
([interface-type-tests.md](interface-type-tests.md)). The encoder
would read the number and branch on it, in the same time for a
hierarchy of any size. It costs a word for each class with an encoder.
It is worth building when a program with a large hierarchy measures
slow, and an AST of a few hundred node classes is the first candidate.

A case without fields, such as `case Empty` in a sealed class, has one
instance in each worker. The encoder writes nothing for it after its
number, and the decoder returns the receiver's own instance of the
case. So `===` on two such values still holds after a message.

An encoder writes into a `MessageWriter`, which holds the message in
linear memory, and a decoder reads from a `MessageReader`
([What a worker and a message cost](#what-a-worker-and-a-message-cost)).
The measurements there say what an encoder should not do: call the
writer once for each field. The writer has an operation for the
compiler's encoders, which programs cannot call: it makes room for a
number of bytes and returns the address of the room. For a value whose
size is known when the program is compiled, such as a record of numbers,
the encoder makes room once and stores each field at a fixed offset from
that address. For an array of such values it makes room once for all of
them and stores the elements in a loop, so the writer's fields are read
before the loop and written after it, and not for each element. A
decoder checks once that the bytes are there and loads the same way.

##### What is built

A program reaches the encoders through two functions of `zena:worker`
(`packages/stdlib/zena/worker/message.zena`):

```zena
using writer = new MessageWriter();
encode(writer, {name: 'origin', at: (0.0, 0.0)});
// ... the message crosses ...
let place = decode<{name: String, at: (f64, f64)}>(reader);
```

`encode<T>` and `decode<T>` have no body. Where a program calls one, the
compiler emits the code for `T`, as it does for `==` on a record. The
code for a number is emitted at the call: to encode, it asks the writer
for room and stores the number there; to decode, it asks the reader for
the next bytes and loads the number. A tuple, record, array or class
type gets one function to encode it and one to decode it, whatever the
number of calls, and the call site calls that function. A generic class
gets a pair for each of its specializations that is in a message.
`Sender<T>.send` and `Receiver<T>.receive` call `encode<T>` and
`decode<T>` with their own type parameter, so each specialization of a
channel gets the code for its type. The rules for each type are in
`packages/compiler/src/lib/codegen/message-codec.zena`, and the code
that emits the encoders and decoders is in `ir/message-codec.zena`
beside it.

A message does not describe itself. It holds, for each type:

| Type                                           | Bytes                                                                                                               |
| ---------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| A number                                       | Its bytes, little-endian, with no padding before it                                                                 |
| `boolean`                                      | One byte                                                                                                            |
| An enum                                        | The number or string that its member stands for                                                                     |
| `String`                                       | A byte for its encoding, the count of its bytes as an `i32`, bytes                                                  |
| A tuple                                        | Its elements, in order                                                                                              |
| A union of tuples                              | The slots of the union's layout, in order ([Unions of tuples](#unions-of-tuples))                                   |
| A union of classes or interfaces               | The number of the value's member as an `i32`, then the value ([Unions of classes](#unions-of-classes))              |
| A record                                       | Its fields, sorted by name                                                                                          |
| A record with optional fields                  | Its presence words, eight bytes each, then its fields ([Optional fields of a record](#optional-fields-of-a-record)) |
| An array                                       | Its length as an `i32`, then its elements, or its length alone when the elements are late                           |
| `T \| null`                                    | A byte that says whether a value follows, then the value                                                            |
| A `final` class                                | An `i32`: -1, then its fields that are not late; or the number of an earlier instance                               |
| An open type                                   | The number of the instance's class as an `i32`, then the instance as its class writes it                            |
| A case without fields                          | Nothing; in an open type, the number of its class alone                                                             |
| A `GrowableArray`                              | As a `final` class, but its array of elements is written without the room it keeps for more elements                |
| The type `null`                                | Nothing                                                                                                             |
| An alias, a distinct type or a refinement type | The bytes of the type it is declared over                                                                           |

The fields of a class instance are written in the order the object has
them: a superclass's fields first, then the class's own, private fields
included. The class instances of a message are numbered from 0 in the
order the encoder first reaches them, and the decoder counts the same
way, so the number of an instance is not written with it.

The late parts of a value ([Cycles](#cycles)) follow it: for each
instance with late fields, those fields in the same order, and for each
array whose elements can hold instances, its elements. Nothing is
written between them, and nothing says which instance or array a part
belongs to: the decoder takes them in the order it made the instances
and arrays. A class or an array type with late parts gets a second pair
of functions, which write and read those parts. An entry of the queue is
an instance or an array and the number of its type's function. One more
function for each direction, made once for a program, takes the entries
in turn and calls the function that has an entry's number.

The decoder of a class makes the instance with one allocation, from the
fields it has read, and runs no constructor
([What a copy skips](#what-a-copy-skips)). When the message names an
earlier instance, the decoder checks that the instance is of the class
being read, and throws when it is not.

An [open type](#types-with-several-classes) gets a second pair of
functions when it is a class that can have instances of its own. One
pair writes and reads an instance whose own class it is. The other
writes and reads the number of the instance's class first, and is the
one that a field of the type calls. Each is made only when a message
needs it.

A field can have the interface `Sendable` itself as its type:

```zena
final class Envelope implements Sendable {
  to: String;
  payload: Sendable;
  new(this.to, this.payload);
}
```

`Sendable` is then an [open type](#types-with-several-classes) like any
interface. Its list of classes is every class that declares `Sendable`
and that the program makes an instance of. A class declares `Sendable`
in one of these ways:

- in its `implements` clause;
- by extending a class that declares it;
- by implementing an interface that extends `Sendable`;
- in a `when` block. `GrowableArray<T>` has the block
  `when (T extends Sendable) implements Sendable {}`, so
  `GrowableArray<i32>` declares `Sendable`, and a `GrowableArray` of
  functions does not.

The classes of the standard library that declare `Sendable` are in the
list with the program's. A generic class is in the list once for each
set of type arguments that the program makes an instance with:
`GrowableArray<i32>` and `GrowableArray<String>` are two classes of the
list.

A `payload` cannot hold a number, a `String`, a tuple or a record. It
also cannot hold an instance of a case class that does not declare
`Sendable`, although the checker takes such a class to be Sendable when
its fields are and none is a `var`
([Sendable types](#sendable-types)). All of these can be
the `T` of a `T extends Sendable`. None of them can be assigned to a
variable of the type `Sendable`: the checker reports an error, as it
does for any value whose class does not implement the variable's
interface.

A program pays for a field of this type in the size of its module. The
compiler cannot tell which classes of the list a `payload` will hold.
So it generates an encoder and a decoder for every class of the list,
including the classes whose instances the program never puts in a
message.

For the same reason, one class of the list can stop the program from
compiling. Some Sendable types have no encoder yet: a union with an
array among its members is one. A class that declares
`Sendable` and has a field of such a type passes the checker. When the
class is in the list, the compiler reports the missing encoder, also
when the program never puts an instance of the class in a message.

Any other interface can be the type of a value in a message only when
it extends `Sendable`, which the checker tests. No interface of the
standard library extends it today.

The decoder of `T` reads what the encoder of `T` wrote, and a message
read as another type gives other values or throws when it ends early. A
`Receiver<T>` also throws when a message has bytes left after its value,
which catches most pairs of ends that were wrapped with different types.
An array's length is checked against the bytes left in the message
before the array is made, so a wrong length cannot ask for a huge array.

A decoder does not run the check of a refinement type, for the reason in
[What a copy skips](#what-a-copy-skips).

##### The standard library's collections

```zena
final class Index implements Sendable {
  words: HashMap<String, GrowableArray<i32>> = new HashMap<String, GrowableArray<i32>>();
  seen: HashSet<String> = new HashSet<String>();
}
```

A program can send an `Index` as it is declared here. `GrowableArray`,
`HashMap`, `OrderedHashMap`, `HashSet`, `OrderedHashSet` and `Box` each
declare `Sendable` in a `when` block that holds when their type
arguments are Sendable. For a class of the standard library that
declares `Sendable`, the encoder writes an instance's fields and the
decoder makes an instance from them, as they do for a class that a
program declares. So a message keeps the identity of a collection, as
it does of any class instance: a map that two fields point to arrives
as one map.

An ordinary class of the standard library that does not declare
`Sendable` is not Sendable, as with a class of a program, and the
checker reports a message type that holds one. The rule matters most in
the library. A
`BumpAllocator` of `zena:memory` has fields that are all numbers. They
are addresses in the sender's linear memory, which mean nothing in the
receiver.

The library has more classes that would arrive wrong if their fields
were copied. Most of them hold an address or a handle of the host, as
an `Extension` does. A `Regex` holds neither, and would still arrive
wrong. Each state of its compiled
pattern has a number that says when the matcher last visited the state,
and the numbers come from a counter in a library variable. The
receiver's counter starts at 0, so in time it reaches a number that a
copied state already has. The matcher then takes that state for
visited and skips it, and nothing reports the wrong match.

A library class that should have declared `Sendable` and did not is a
compile error in the program that sends one. A rule that copied every
class with Sendable fields, unless the class said that it cannot be
sent, would copy a class wrongly, with no error, whenever its author
forgot to say so.

The standard library has one rule more than a program has. In a
program, a case class with no `var` field is Sendable without a
declaration. In the standard library such a class has to declare
`Sendable` too. The checker does not apply this rule. The compiler
applies it later, when it generates the code that copies a message: a
program that sends a library case class without the declaration fails
to build, with an error that names the class. That later check has a
hole. A variant that is declared inside a sealed class, such as
`case Single(value: String)` of `zena:args`, gets through it and is
copied ([#1982](https://github.com/elematic/zena/issues/1982)).

A `GrowableArray<T>` is the one class whose fields are not all copied
as they are. It keeps its elements in an array that is longer than the
number of elements it holds, so that it can grow. A copy of that array
would write the unused room too. For a number type that is zeros
nobody reads. For a class type the unused room holds `null`, also when
`T` does not allow `null`, and the encoder of an element would trap
there. The encoder therefore writes that array as an array of the
elements held: their number, then that many elements. The received
`GrowableArray` has no unused room until it grows. The compiler finds
the array and the count by the names of the two fields, which it
already does to loop over a `GrowableArray`.

A `HashMap` is copied as it is, and that puts a condition on its keys.
The map is an array of buckets, and a bucket is a chain of entries.
Every entry arrives in the bucket it was in, and the receiver hashes
nothing while it reads the message. A lookup in the received map hashes
the key it is given, so it finds an entry only when the entry's key has
the same hash in the receiver as it had in the sender. That holds for
numbers, strings and enums, for a case class whose fields are of those
types, and for a class whose `hashCode` computes from the instance's
own fields. A class that hashes by a number its constructor gave it is
one of those: the number is a field, and it is copied with the
instance. It does not hold for a `hashCode` that reads something
outside the instance, such as a module variable. A lookup in a received
map with such keys misses entries that are in the map, and nothing
reports it. Hashing every key again in the receiver would remove the
condition at the cost of a call to `hashCode` for each entry; it is not
built. The condition is the same for an `OrderedHashMap`, and for the
members of a `HashSet` or an `OrderedHashSet`, which are the keys of a
map.

Maps and sets needed nothing else built for them. A cycle through a
map arrives as a cycle, for example a scope whose map of names holds
names that point back at the scope: the buckets are an array whose
elements can be class instances, and the elements of such an array are
filled in after every class instance in the message exists
([Cycles](#cycles)). An `OrderedHashMap`
links its entries in insertion order, the links are fields, and the
received map iterates in the same order. A `HashSet<T>` holds a
`HashMap<T, null>`, and a value of the type `null` takes no bytes.

`examples/workers/echo.zena` measures a `GrowableArray` and a
`HashMap`, on the machine of
[What a worker and a message cost](#what-a-worker-and-a-message-cost).
A time is for one round trip:

| Measured                                                        | Time    | Rate                         |
| --------------------------------------------------------------- | ------- | ---------------------------- |
| A `GrowableArray<f64>` of 131,072 numbers, to a worker and back | 0.73 ms | 2,880 MB/s, both directions  |
| A `HashMap<String, i32>` of 1,000 entries, to a worker and back | 0.39 ms | 190 ns for an entry each way |
| A `HashMap<String, i32>` of 100,000 entries, the same way       | 48 ms   | 240 ns for an entry each way |

The `GrowableArray` takes the time of a `FixedArray<f64>` of the same
numbers. For the map, the nearest row of the earlier tables is the
array of 1,000 instances of a class with a number, a tuple and a
string, which takes 130 ns for an instance in each direction. An entry
of the map takes 60 to 110 ns more. One difference is the entry's field
that points to the next entry of its bucket. It can be assigned and can
be `null`, so it is written after every class instance in the message
exists, and the encoder and the decoder come back to each entry for it. How much of the 60 to 110 ns that is
has not been measured.

Not built: the library's other classes.

##### Unions of tuples

```zena
type Reading = (0, i32, _) | (1, String, _) | (2, f64, f64);

let (sender, receiver) = channel<Result<Reading, String>>();
await sender.send((true, (1, 'north', _)));
await sender.send((false, 'the sensor is off'));
```

`Option<T>` is the union `(true, T) | (false, _)`, `Result<T, E>` is
`(true, T) | (false, E)`, and a program can declare a union of tuples
of its own, as `Reading` is. A message can hold any of them, and
`| null` of one. The union gets one function to encode it and one to
decode it, as a tuple does.

A value of such a union is one of the union's tuples. The constants at
the front of the tuples say which one: `true` and `false` in a
`Result`, and 0, 1 and 2 in `Reading`.

A variable or a field holds such a value as a reference to one tuple.
The compiler has a second form for the value, and a message is written
from that form. A function that returns an `inline Result<T, E>`
allocates no tuple. It returns several WebAssembly values, and each of
them is called a slot here. The list of a union's slots is its layout
(`InlineLayout` in
`packages/compiler/src/lib/codegen/type-mapping.zena`).

The compiler makes the layout from the elements of the tuples. Elements
at the same place in two tuples share a slot when they have the same
WebAssembly type, and otherwise each gets a slot of its own.
`Result<i32, String>` has three slots: one for the `true` or `false`,
one for the `i32` of `(true, i32)` and one for the `String` of
`(false, String)`. A value fills the slots of its own tuple, and its
other slots hold zero or null. An element that is itself a tuple or a
union of tuples is one slot, a reference: in `Result<Reading, String>`
the `Reading` is one slot, and its own encoder writes it.

A program can write a union with its tuples in either order, and the
order is not part of the type: `(true, i32) | (false, String)` is
`(false, String) | (true, i32)`. So a program can write a message with
`encode` of one of them and read it with `decode` of the other. The
slots of a layout therefore do not follow the order the union was
written in. The compiler prints the type of each tuple as text and
sorts the tuples by that text, which puts `(false, String)` before
`(true, i32)`, and the layout is of the sorted union. Every tuple of a
union starts with a different constant, so the constants decide the
order. In a `Result<i32, String>` the slot of the `String` is then
before the slot of the `i32`.

A message holds the value of each slot, in the order of that layout's
list. The encoder takes the value apart into those slots and writes
each slot. The decoder reads each slot, and then makes the tuple that
the constants say the value is. So `(false, 'the sensor is off')` as a
`Result<i32, String>` is written in three steps: the byte 0 for
`false`; the `String` slot, which is written as a `String | null`
because a `(true, i32)` leaves it empty, so here a byte that says a
string follows and then the string; and four bytes of zero for the
`i32` slot, which this value does not use.

What a slot is written as depends on what the tuples put in it:

| What the tuples put in the slot                                                                        | The slot is written as |
| ------------------------------------------------------------------------------------------------------ | ---------------------- |
| Numbers of one type, or `true` and `false`. A tuple that puts nothing in it leaves a zero              | That type              |
| A reference of one type `T`, from every tuple: the two `String`s of `Result<String, String>`           | `T`                    |
| A reference of one type `T`, such as a `String`, and some tuple puts nothing in it, or has `T \| null` | `T \| null`            |
| Numbers of different types that are one type in WebAssembly: an `i8` and an `i32` are both an `i32`    | An `i32`               |
| Nothing: the third place of `(0, i32, _) \| (1, String, _)`. The layout keeps a slot for such a place  | Nothing                |

An `Option<i32>` takes five bytes whether or not it has a value: one
for the boolean and four for the number. So the encoder of an array of
them asks the writer for room once, for all the elements, as the
encoder of an array of numbers does.

One alternative was not built. A message could hold the number of the
value's tuple and then only that tuple's elements, which leaves out the
bytes of the slots that the value does not use. That needs code for
each tuple in the encoder and in the decoder. The slots were chosen
because the compiler already had code that takes a value apart into its
slots, which pattern matching and `==` use, and code that makes a value
from its slots, which runs when an `inline` result is stored in a
field.

Two limits:

- The compiler reports an error for a message of the union
  `(0, (i32, i32)) | (1, (u32, u32))`. The tuple types `(i32, i32)` and
  `(u32, u32)` are one struct in WebAssembly, so they share a slot.
  Each of the two types has an encoder of its own, and the compiler
  does not yet compare the two encoders to see that one would do for
  both. Numbers that share a slot need no such comparison, because the
  slot holds every one of them as an `i32`. The checker accepts the
  union as Sendable. The error comes when the compiler generates code,
  as it does for every Sendable type that has no encoder yet, and it
  names the union.
- A union of tuples that has itself as an element,
  `type Chain = (true, i32, Chain) | (false, _, _)`, does not compile,
  in a message or out of one
  ([#1915](https://github.com/elematic/zena/issues/1915)). With the
  element in a `Box<Chain>` it compiles and can be sent.

##### Unions of classes

```zena
final class Start implements Sendable {
  name: String;
  new(this.name);
}

final class Stop implements Sendable {
  code: i32;
  new(this.code);
}

final class Resize implements Sendable {
  width: i32;
  height: i32;
  new(this.width, this.height);
}

type Command = Start | Stop | Resize;

let (sender, receiver) = channel<Command>();
await sender.send(new Stop(3));
```

A message can hold a union of classes, as `Command` is. The union can
also have text among its members, `Stop | String` or `'none' | Stop`,
and interfaces, `Shape | String`.
The union gets one function to encode it and one to decode it.
`Command | null` is written as any `T | null` is: a byte that says
whether a value follows, and then the `Command`.

The members of the union are numbered from 0, in an order given below
that makes `Stop` the number 2. A message holds the number of the
value's member as an `i32`, and then the value, written as it is in a
message whose type is that member. The `Stop` above is the number 2 and
then what a message of the type `Stop` holds: the `i32` -1, which says
that the message has not held this instance before, and its `code`.
The encoder of `Stop` writes that part, as it does for a `Stop`
anywhere in a message. So when the message holds the same instance in
two places, it arrives as one object, whether or not both places are
unions.

The numbers do not depend on the order the program wrote the members
in, for the reason given for [unions of tuples](#unions-of-tuples):
every value of `Start | Stop` is a value of `Stop | Start`, and a
program can write a message with `encode` of one and read it with
`decode` of the other. The compiler puts the members in this order:

1. Text, when the union has any. Every `String`, text literal and
   template literal type among the members is this one member, and it
   is written as a `String`.
2. The classes and interfaces, sorted by name. A generic class's name
   has its type arguments, so `Box<i32>` and `Box<String>` are two
   members. Two members of one name are sorted by the paths of the
   source files that declare them.

So in `Command`, `Resize` is 0, `Start` is 1 and `Stop` is 2, and they
are in `Stop | Resize | Start` too. All the ways to write one union
share one encoder and one decoder.

The encoder finds the value's member with WebAssembly's `ref.test`:
one test for `String`, and one for each class and interface. A test
for a class passes for the classes that extend it, so a class is
tested after every class that extends it. The decoder goes by the
number, and throws when the message has a number that the union has no
member for.

A member can be a class that other classes extend. With
`class Note` and `final class Reminder extends Note`, a value of
`Note | Stop` can be a `Reminder`. Every value of the member `Note`, a
plain `Note` too, is written as a value of an
[open type](#types-with-several-classes) is: after the number of the
member comes the number of the instance's class, and then the
instance. So a `Reminder` arrives as a `Reminder`.

A member can be an interface as well:

```zena
interface Shape extends Sendable {
  area(): i32;
}

final class Square implements Shape {
  side: i32;
  new(this.side);
  area(): i32 {
    return this.side * this.side;
  }
}

let (sender, receiver) = channel<Shape | String>();
await sender.send(new Square(3));
await sender.send('no shape');
```

An interface is a member as a class is: it is sorted among the classes
by its name and has a number, and a union can have several interfaces.
In `Shape | String` the text is the member 0 and `Shape` is the
member 1. `Shape` is an open type, so a value of the member `Shape` is
written as a value of the member `Note` is. The `Square` above is the
number 1, then the number of `Square` among the classes that implement
`Shape`, and then what the encoder of `Square` writes.

A value of the type `Shape` is not the instance itself. It is a
wrapper that holds the instance and the methods of `Shape` for it. The
compiler makes one where the program uses an instance as a `Shape`:
where it assigns a `Square` to a variable of the type `Shape`, or to a
union that has `Shape` and not `Square` among its members, as
`send(new Square(3))` does above. The encoder's test for the member
`Shape` is a test for that wrapper. It does not pass for a `Square`
that has no wrapper.

Some instances are values of two members: a `Square` in
`Shape | Square`, and in `Shape | Named` an instance of a class `Tile`
that implements both interfaces. Which member's number the message
gets depends on the wrapper. A value from a variable of the type
`Shape` has the wrapper of `Shape`, and is written as the member
`Shape`. A `Square` assigned to a `Shape | Square` has none, and is
written as the member `Square`. A new `Tile` assigned to a
`Shape | Named` gets the wrapper of `Shape`, and assigned to a
`Named | Shape` the wrapper of `Named`: the compiler takes the first
interface that `Tile` implements, in the order the program wrote the
members.

The decoder makes a wrapper again for the member `Shape`, and none for
the member `Square`. The program that receives the value gets the same
result from it either way. The instance is written by the encoder of
its own class under every member's number, so it arrives as a `Square`
with the same fields, and `is` and `match` go by the instance's class.
For the same reason, an instance that one message holds in two places,
as two different members, arrives as one object.

A union whose members are all text, `'read' | 'write'`, is written as a
`String`, with no number. The decoder does not check that the text it
reads is one of the union's literals. The sender had a value of the
type, and the encoder for that type wrote the message. A decoder leaves
out the condition of a refinement type for the same reason
([What a copy skips](#what-a-copy-skips)).

Two alternatives were not built. One was to number the members in the
order the program wrote them, which needs no sorting. Then a `Stop`
would have one number in `Start | Stop` and another in `Stop | Start`,
and a message written as one and read as the other would give a wrong
value. The checker reports no error for such a program, because a
value of one union is a value of the other.

The other was to treat the union as an open type: to write no number
for the member, and in its place the number of the instance's class in
a list of all the classes that a value of the union can be. A class is
in such a list only when the program makes an instance of it, so the
compiler can finish the list only after it has seen the whole program.
An open type needs that, because the classes under it are not named
where the type is written. A union names its members, so the compiler
numbers them where it meets the union. A member that other classes
extend, as `Note` is, still has the list of its own classes.

Not built: a union with an array or a record among its members, such
as `FixedArray<i32> | Stop`, and a union of tuples and classes
together. The compiler reports an error that names the union.

##### Optional fields of a record

```zena
type Server = {host: String, port?: i32};

await sender.send({host: 'example.org'});
```

The receiver gets a `Server` that has no `port`. A field that is absent
is different from a field that is present and holds zero or `null`, and
a message keeps the difference: `{low: 0}` and `{}` of the type
`{low?: i32}` arrive as two records that are not equal.

In the heap, a record with optional fields is an object that has a field
for every field of the record type, the optional ones too, whether they
are present or not. It also has one bit for each optional field, which
says whether that field is present
([record-presence.md](record-presence.md)). The bits are in `i64`
fields of the object, the presence words: one word for up to 64
optional fields, two for up to 128. The object's field for an absent
optional field holds zero when the type is a number, a boolean or an
enum of numbers, and `null` for every other type.

A message has the same parts. The encoder writes the presence words
first, eight bytes each. Then it writes every field of the record,
required and optional together, sorted by name. An optional field is
written whether it is present or not:

- An optional field of a number type, a boolean or an enum of numbers
  is written as a required field of that type is. When the field is
  absent, the bytes are zeros.
- An optional field of any other type `T` is written as a required
  field of the type `T | null` is. When the field is absent, that is
  the one byte that says no value follows.

The decoder reads the presence words and the fields and makes the
object from them. It puts the presence words in the object as it read
them, and does not look at the bits.

So for the record `{host: String, port?: i32, owner?: String}` the
compiler generates what it generates for a record
`{host: String, port: i32, owner: String | null}` with one more field,
an `i64`, in front.

A `{low?: i32, high?: i32}` takes 16 bytes whichever of its fields are
present: one presence word and two numbers. So the encoder of an array
of them asks the writer for room once, for the whole array, as it does
for an array of `{low: i32, high: i32}`.

Not built: writing only the fields that are present. A message would be
shorter by the absent fields. But a `{low?: i32, high?: i32}` would then
take 8, 12 or 16 bytes, and the encoder of an array of them would have
to ask for room for each record.

##### The standard library's value classes

```zena
final class Job implements Sendable {
  name: String;
  due: Instant;
  every: Duration;
  budget: Decimal;
  new(this.name, this.due, this.every, this.budget);
}
```

A program can send a `Job`: the class declares `Sendable`, and the
types of its fields are Sendable. Three of them are classes of the
standard library, and a
class of the library is Sendable only when it declares it, as a class
of a program is
([The standard library's collections](#the-standard-librarys-collections)
says why that matters most in the library). These classes declare it.
This document calls them value classes: an instance stands for one
date, time or number, and never changes.

- in `zena:time`: `Instant`, `Duration`, `Date`, `Time`, `DateTime`,
  `YearMonth`, `MonthDay` and `UtcOffset`;
- `BigInt` in `zena:bigint`, and `Decimal` in `zena:decimal`.

The fields of each are integers, such as an `i32` or an `i64`, and a
`BigInt` has an array of `u64` for its digits as well. None of the
integers is an address or a handle, which would mean something only in
the sender. So the fields, copied, are the same value in the receiver.
The compiler writes the encoder and the decoder of such a class as it
does for a class that a program declares: the encoder writes the
fields, and the decoder makes an instance from them without calling a
constructor. Each of these classes defines `==`, and the instance that
arrives is equal to the one sent. It is not the same instance.

A `Date` takes 8 bytes the first time the encoder comes to it in a
message: four bytes that say the instance is new to the message, and
the four bytes of its one field. An `Instant` takes 16 bytes that way,
and a `Decimal` 20. When the encoder comes to the same instance again
in that message, the instance takes four bytes
([How the encoder knows an instance](#how-the-encoder-knows-an-instance)).

A `ZonedDateTime` does not declare `Sendable`, and the checker reports
a message type that holds one. It has an `Instant` and a `TimeZone`,
and `TimeZone` is an interface that does not extend `Sendable`. The
interface could extend it, and does not for this reason: the class
behind a zone such as `America/New_York` holds the table of the times
at which the zone's offset changes. Every message with a
`ZonedDateTime` in it would carry that table, and every such message
received would leave the receiver with one more copy of the zone. A
program sends the `instant` and the `timeZoneId` of the `ZonedDateTime`
in its place, which are an `Instant` and a `String`. The receiver looks
the zone up by that name, with `loadTimeZone`, and calls
`ZonedDateTime.fromInstant`.

##### Errors

```zena
class LineError extends Error {
  line: i32;
  new(message: String, this.line) : super(message);
}

final class ParseFailure extends LineError {
  found: String;
  new(message: String, line: i32, this.found) : super(message, line);
}

final class Rejected extends LineError {
  retry: () => void;
  new(message: String, line: i32, this.retry) : super(message, line);
}

async function parseAll(
  sources: Own<Receiver<String>>,
  results: Own<Sender<Result<i32, Error>>>,
): Future<void> {
  // ...
}
```

A message can hold an `Error`, so the worker above can answer each
source with a number or with what went wrong. `Error` is a class that
others extend, and neither it nor `LineError` declares `Sendable`. Any
other class that others extend has to declare it before a message can
hold it. Errors are the exception because a program throws errors of
classes from every library it uses, and those classes were written
without workers in mind.

In this section a class under `Error` is a class that extends it,
directly or through other classes, and an error class is `Error` or a
class under it. There is a rule for types and a rule for values.

The rule for types is the checker's. An error class is Sendable when
its fields are, whether or not other classes can extend it. So `Error`,
`LineError` and `ParseFailure` can each be the type of a message.
`Rejected` cannot: the checker reports its field `retry`, which is a
function.

An abstract class under `Error` is not Sendable by its fields. Under the
rule for values below, an instance can arrive as an instance of the
class that the message's type names, when a message can hold none of the
classes between. An abstract class has no instances, so with one as the
type there would be nothing for such an instance to arrive as. An
abstract class under `Error` therefore declares `Sendable` before it can
be the type of a message, as a class that is not an error class does,
and the checker then checks the fields of every class under it.

The rule for values is the encoder's. A value of the type `Error` can
be an instance of any class under it, `Rejected` included, and the
checker cannot know which. The encoder of `Error` is the encoder of an
[open type](#types-with-several-classes), with one difference. When a
message cannot hold an instance's class, the encoder goes up from that
class through the classes it extends, and writes the instance as an
instance of the first one that a message can hold. It passes over a
class that has no instances of its own, which is an abstract class or a
sealed one. The copy has the fields of the class it was written as,
and none of the fields declared below that class. A `Rejected` arrives
as a `LineError` with its `message` and its `line`, and without `retry`.
An instance of a class right under `Error` with a function in a field
arrives as an instance of `Error` itself, with its `message`. The copy
does not say which class the original had.

That rule counts a class as one that a message cannot hold in two
cases. In the first, one of the class's fields is not Sendable. In the
second, every field is Sendable by the checker's rule, and the compiler
has no encoder or no decoder for the type of one of them. There are two
such types. One is a case class of the standard library that does not
declare `Sendable`: the checker takes it to be Sendable by its fields,
and the compiler writes an encoder only for a library class that
declares it
([The standard library's collections](#the-standard-librarys-collections)).
The other is an `ImmutableArray`, which
[a decoder cannot make](#an-array-whose-elements-cannot-be-assigned).
For a class that is not an error class, the second case is an error when
the program is compiled. For an error class it is not. If it were, a
program that sends an `Error` would stop compiling when a library it
uses adds such a field to one of its error classes.

The rule for values is the same when the type of the message is a class
under `Error` and not `Error` itself. A `Rejected` in a message of the
type `LineError` arrives as a `LineError`. The encoder goes up no
further than the type of the message. So when the class that the type
names is itself in the second case, there is nothing to write its
instances as, and the compiler reports the error of the second case, as
it does for a class that is not an error class.

To build this, the compiler changes the list of classes of the open
type. By the ordinary rule the list has each class that the program
makes an instance of, so it would have `Rejected`. It has `LineError` in
its place, also in a program that has no `new LineError(...)`: the
decoder makes the instances of `LineError` that arrive. The encoder
tests an instance against the classes of the list, and the test for
`LineError` passes for a `Rejected`.

An `Error` records the calls that were running when it was constructed,
and `getStackTrace()` gives them as text. The copy keeps the original's
stack trace: the encoder writes the text, and `getStackTrace()` of the
copy returns that text. An error that a worker constructed and its
parent logs then shows where in the worker's code that was. The text
does not say which worker it was, and it has nothing about where the
copy was read. On a host that gives no stack traces, neither the
original nor the copy has one.

The stack trace is most of the bytes of such a message. In a program
compiled without `-g`, where a stack trace names each function by its
number, a stack trace of 15 calls is 710 bytes, and the rest of an
`Error` with a short `message` is 24. With `-g` the text has the
functions' names and is longer. In a program that the `zena` command
runs, an `Error` already holds its stack trace as text, so the encoder
formats nothing. On a JavaScript host an `Error` holds a JavaScript
object for its stack, which the host turns into text when the program
asks, and Zena's runtime there has no function that makes such an
object from a text. When
workers run there ([stage 6](#stage-6-javascript-hosts)), a copy has no
stack trace until the runtime gets that function.

What a copy should have for a stack trace is
[decision 13](#decisions). The other options are to send no stack
trace, which makes an error in a message small and leaves a failure in
a worker without the place it happened; to give the copy the stack of
the place where it was read, which the code that reads it already
knows; and to give it both, the original's text and then the stack of
the place where it was read. Java's RMI gives both, and Python's
`multiprocessing` sends the worker's traceback as text, as this design
does. Giving both fits [stage 3](#stage-3-lifetime), where `join()`
throws a copy of a worker's error in the parent: the copy's stack trace
could have the worker's text and then the place of the `join`.

##### An array whose elements cannot be assigned

An `ImmutableArray<T>`, which is what an array literal is, can be
written to a message and cannot be read from one. WebAssembly makes such
an array with all of its elements, by an instruction that has the number
of elements in it, so no decoder can make one of a length it reads from
a message. `decode<ImmutableArray<i32>>` is an error when the program
is compiled, and so is a `Receiver` of a type that holds one. The same
bytes read as a `FixedArray<i32>`. Whether such an array should be
Sendable at all is [decision 10](#decisions).

The error is thrown while the compiler generates code, as is the error
for a type that has no encoder yet, so it is printed without the place
in the source that asked for the type.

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

Cancellation is delivered at an `await`, and at a call of
`checkCancellation()`, which a long loop calls so that it can be
cancelled. A worker in a loop that does neither does not notice. Zena
cancels nothing at any other place, in a worker or outside one. What is
left for such a worker is to end it by force, without running any of
its code: to kill it. A program asks for that when it starts the
worker, with the option `killAfter`:

```zena
let worker = spawn(solve, {killAfter: seconds(2)});
// …
worker.stop();
await worker.join(); // `solve` has unwound, or was killed after two seconds
```

`killAfter` is a length of time. When a worker that was started with it
has not ended that long after it was asked to stop, the host kills it:
the worker stops wherever it is, and the host discards the instance. Nothing is left
half-done in memory that another instance can see, because no other
instance can see the worker's heap. A byte buffer the worker was
writing (stage 7) is dropped with the worker's other handles, since the
worker owned it. A file the worker was writing stays as far as it got,
as when a process is killed.

Not every host can kill running code. On a host that cannot, starting a
worker with `killAfter` throws, so a program that depends on the kill
finds out when it starts the worker and not when the worker fails to
stop. A program can ask first, with `canKillWorkers()`.

The host's part of this stage is small. The `worker` resource gets
`stop`, `start` gets the time to wait, and one more function says
whether the host can kill. In the worker, a future from the host
settles when `stop` is called. The `outcome` enum gets one more case,
for a worker that was killed.

On wasmtime, the kill is epoch interruption: the worker traps at its
next loop iteration or call. It needs machine code that checks a
counter in every loop, which is slower. `zena` compiles a program that
way otherwise only for a run with a time limit. So the first worker
started with `killAfter` makes the host compile the program a second
time, and workers started with `killAfter` run that slower code. The 14 Are
We Fast Yet benchmarks take 12.5% longer with the checks (the geometric
mean; from nothing for Mandelbrot and Sieve to 41% for List), measured
with
[run-with-limit.zena](../../benchmarks/are-we-fast-yet/compare/run-with-limit.zena).
A pool takes the option too, for all of its workers. The option is off
by default, which is [decision 6](#decisions).

#### What is built of stage 3

`join()` is built: it waits for a worker to end, and if the worker
failed it throws the failure in the parent. Stopping a worker at its
next `await` or `checkCancellation()` is built too: `worker.stop()`
asks for it, and so do dropping the worker and cancelling the task
group it was started in. Killing is built as well: the host ends a
worker that was started with `killAfter` when the worker has not ended
that long after it was asked to stop.

```zena
let worker = spawn(parseFiles);
await worker.send('main.zena');
worker.close();
try {
  await worker.join();
} catch (e) {
  // A copy of what parseFiles threw. If that was a ParseError, a class
  // of this program, then `e is ParseError` here too.
  console.error(e.message);
}
```

`join()` gives no value. It returns or throws by how the worker ended.
The middle column is the worker's `WorkerOutcome`, the enum that says
how a worker ended:

| How the worker ended                                       | `WorkerOutcome` | What `join()` does                                                                   |
| :--------------------------------------------------------- | :-------------- | :----------------------------------------------------------------------------------- |
| Its entry function returned                                | `Returned`      | Returns                                                                              |
| Its entry function threw an error                          | `Threw`         | Throws a copy of the error                                                           |
| It trapped                                                 | `Trapped`       | Throws a `WorkerError` with the trap's text                                          |
| It called `exit` of `zena:cli`, which ends only the worker | `Exited`        | Returns for code 0. For another code, throws a `WorkerError` whose text has the code |
| The host could not start it                                | `Failed`        | Throws a `WorkerError` with the host's reason                                        |
| It was asked to stop, and its entry function unwound       | `Stopped`       | Returns                                                                              |
| It was asked to stop, did not, and the host killed it      | `Killed`        | Returns                                                                              |

A `WorkerError` has a field `outcome` with the `WorkerOutcome`. A
second `join()` of a worker throws again if the first one threw.

`spawn` does not throw for a worker that the host could not start. It
gives a worker whose input and output are closed, and `join()` reports
the reason.

`Worker` has `wait()` as well as `join()`. `wait()` never throws,
however the worker ended. It gives a `Finished`: a record with the
`WorkerOutcome`, the exit code of a worker that called `exit`, and a
field `message`: the trap's text, the host's reason, or the `message`
and stack trace of the error that the entry function threw. A supervisor
that restarts workers reads the outcome from it without a `try`. The
method is named `wait` because `zena:process` has that name for
waiting for a child process, and `zena:wasm` for waiting for a running
module. `wait()` and `join()` both call the host's function `wait`,
which stage 1 has.

**How the error crosses.** The function of `zena:worker` that calls a
worker's entry function catches what the entry function throws. It
encodes the error as it would for a channel, with the encoder of
`Error` ([Errors](#errors)). It then calls `fail`, a new function of
the host interface `zena:host/workers`, with the encoded bytes and with
a text: the error's `message` and its stack trace. After that it
returns, and the worker ends.

The host's `wait` gives the parent the bytes and the text. Its answer
has a new outcome, `threw`, which is `WorkerOutcome.Threw` in Zena. It
has the text, and a new field `error` for the bytes. `join()` decodes
the error from the bytes. `wait()` gives a `Finished` with `Threw` and
the text.

So `join()` throws the same copy that the parent would have received
had the worker sent the error on a channel, and the rules of
[Errors](#errors) apply. An error of a class that a message cannot
hold, such as one with a function in a field, arrives as an instance of
the nearest superclass that a message can hold. If encoding the error
itself throws, the worker calls `fail` with the text and no bytes, and
`join()` throws a `WorkerError` with that text and the outcome `Threw`.

A worker whose entry function throws prints nothing itself. Its parent
has the error.

**A failure that nobody read.** A program may drop a worker without
calling `wait()` or `join()`, and the worker may have thrown, trapped,
or not started. The host then writes the failure to the program's
standard error: a line such as
`a worker threw: the file has no header`, and after it the stack trace
when there is one. The host writes it when the program drops the
worker, if the worker has ended by then, and otherwise when the worker
ends. The host writes it, and not the program, because in the second
case no code of the program is left that holds the worker.

A failure that `wait()` or `join()` gave to the program is not written.
The program has it, and what to do with it is the program's choice.
Nothing is written for a worker that called `exit`, whatever the code.

A program has no way to wait for a worker that it dropped. If such a
worker fails just as `main` returns, the program can end before the
host has written the failure.

**Stopping.** `worker.stop()` asks a worker to stop and returns at
once. Dropping the worker asks too, and closes the worker's input.

```zena
let worker = spawn(indexFiles);
await worker.send('src');
// The user closed the window: the index is not needed.
worker.stop();
await worker.join(); // returns when indexFiles has unwound
```

In the worker, the request cancels the entry function, as
`TaskGroup.cancel()` cancels a member of a group. The entry function
unwinds from the `await` it is waiting at, or from the next one it
reaches. Its `try … cancel { }` and `finally` blocks run, and the
resources it owns are released, its ends of the channels among them. A
`shielded { }` block finishes first. The worker then ends with the
outcome `Stopped`. `join()` returns for it without throwing, because
the program asked for that ending. `TaskGroup.join()` likewise does not
throw for a member that was cancelled.

A `cancel` block of the entry function may wait, inside
`shielded { }`, for a message or for a send to finish. The worker ends
when the block has finished. That is not yet true of an async function
that the entry function awaits (#2015): when a `cancel` block of such a
function waits, the worker ends without running the rest of the block.

A request to stop that comes before the entry function has started is
not lost: the entry function is cancelled at its first `await`. A
request does nothing to a worker that has ended, and a second request
does nothing.

The parts, from the parent to the entry function:

1. `stop` on the host's `worker` resource records the request. A
   handle that is dropped drops that resource, and the host records
   the request then too. `zena:worker` therefore has no method of its
   own that runs on a drop.
2. In the worker, a new async function of the host, `stopped`, returns
   once the request is recorded.
3. `runWorkerEntry`, the function of `zena:worker` that the host calls
   in a worker, starts two tasks. One is the call of the entry
   function, which is the only member of a `TaskGroup`. The other
   awaits `stopped` and then cancels that group.
4. When the entry function has ended, `runWorkerEntry` cancels the
   second task, which ends its call of `stopped`. If the entry function
   ended because it was cancelled, `runWorkerEntry` calls one more new
   function of the host, `cancelled`, and the host gives the parent the
   outcome `Stopped`.

**A loop that does not await.** The second task of step 3 runs only
when the entry function awaits, so a loop that never awaits would never
hear of the request. The author of such a loop puts a call of
`checkCancellation()`, from `zena:async`, in it. That is what the author
of a long loop does in any Zena program that can be cancelled:

```zena
async function solve(formulas: Own<Receiver<Formula>>, answers: Own<Sender<Answer>>): Future<void> {
  for await (let formula in formulas) {
    let solver = new Solver(formula);
    while (!solver.isDone) {
      solver.step();
      checkCancellation(); // the worker stops here when asked to
    }
    await answers.send(solver.answer);
  }
}
```

In an instance that is not a worker, `checkCancellation()` tests
whether the task group it was called in has been cancelled, and if so
it unwinds its caller as a cancelled `await` does. In a worker one
thing happens before that test. `zena:async` has a function
`pollAtCancellationCheck(poll)`, which keeps the function `poll` it is
given, and every `checkCancellation()` after that calls `poll` first.
`runWorkerEntry` of `zena:worker` registers a `poll` that way before it
starts the entry function. Its `poll` calls `stop-requested`, a
function of the host that answers whether the parent has asked this
worker to stop. If the answer is yes, `poll` cancels the entry
function's `TaskGroup` of step 3. The test that follows in
`checkCancellation()` then finds that group cancelled, and
`checkCancellation()` unwinds the loop.

Only `checkCancellation()` calls `poll`. A loop that has no `await` and
no `checkCancellation()` is therefore not stopped by either of these:

- `currentScope().isCancelled` is true once the entry function's
  `TaskGroup` has been cancelled. Reading it does not call `poll`, so
  in such a loop it stays false after a request to stop.
- In an async function, the compiler puts a test for cancellation
  before the call of a `tail return`. That test is a call of
  `$tailCheckpoint`, a function of `zena:async` that does not call
  `poll` either. An async function that loops by `tail return` without
  ever awaiting needs a `checkCancellation()` like any other loop.

A `checkCancellation()` in a worker takes about 40 times as long as one
in an instance that is not a worker: about 80 ns against 2 ns on the
machine of
[What a worker and a message cost](#what-a-worker-and-a-message-cost),
of which 66 ns is the call of `stop-requested`
([checkpoint.zena](../../examples/workers/checkpoint.zena)). A loop
whose rounds are shorter than a microsecond should call it once in many
rounds. `zena:worker` could count the calls itself and call
`stop-requested` at every 64th, for example. It does not, because a
loop that calls `checkCancellation()` once a second would then take up
to a minute to stop, and the author of that loop did not choose that
delay.

**Killing.** When a worker is asked to stop, the host records the
request and, for a worker started without `killAfter`, does nothing
more. Such a worker that neither awaits nor calls `checkCancellation()`
runs on, and so does one that waits inside a `shielded` block. Unless
it ends by itself, it runs until the program's `main` returns, and a
`main` that awaits the worker's `join()` does not return.

A worker started with `killAfter` is killed when it has not ended that
long after the request:

```zena
// `search` loops without awaiting and without checkCancellation().
let worker = spawn(search, {killAfter: milliseconds(500)});
await worker.send(position);
// The player took the move back: this search is not needed.
worker.stop();
await worker.join(); // returns when the host has killed the worker
```

`killAfter` is a `TimeSpan` of `zena:time`, and it is a field of the
options record that `spawn`, `spawnWorker` and `startWorker` take as
their last parameter. `spawn` and `spawnWorker` make the worker's
channels, and the `capacity` of those channels is a field of the same
record. The time starts when the worker is asked to stop, whether by
`stop()`, by the program dropping the worker or by the cancellation of
the task group that the worker was started in. A worker that is never asked to stop is
never killed, however long it runs, and `killAfter: milliseconds(0)`
kills at the request. A worker that stops within the time ends as
`Stopped`, as it would without the option.

A killed worker ends with the outcome `Killed`. None of its code runs
after the kill: no `cancel` block, no `finally` block, and no `dispose`
of a `using` variable. The host discards the worker's instance, and
with it the worker's ends of its channels, so whoever reads from the
worker sees the end of the channel. `join()` returns for `Killed`
without throwing, because the program asked for that ending when it
gave the option. For the same reason the host writes nothing to
standard error for a killed worker that the program dropped without
calling `wait()` or `join()`, as it would for one that trapped.

`canKillWorkers()` says whether the host can kill. On a host that
cannot, starting a worker with `killAfter` throws a `WorkerError` whose
outcome is `Failed`, before any channel is made. `zena run`,
`zena test` and `zena-run` can.

In the host's interface `zena:host/workers`, `start` has a parameter
`kill-after`, which is the program's `killAfter` as a number of
nanoseconds, or nothing. `canKillWorkers()` calls `can-kill` of that
interface.

A worker started with `kill-after` does not run the machine code that
the rest of the program runs. Wasmtime can compile a program so that
its machine code tests a counter at every loop and at every call, and
calls a function of the host when the counter has moved. Wasmtime names
this epoch interruption. A thread of the host moves the counter every
10 ms. The host compiles the program that way when the first worker
with `kill-after` starts. It does so on that worker's thread, so
`spawn` returns without waiting for the compiler, and that first worker
starts later by the time the compiler takes. The host caches on disk
the machine code of a program that it runs from a file, and it caches
this second machine code the same way, so a later run of the program
compiles nothing. A program that starts no worker with `killAfter` is
never compiled a second time, and its workers run the code the program
itself runs.

How the host kills depends on what the worker is doing when
`kill-after` has passed since the request to stop:

- The worker is running Wasm code. Its code calls the host's function
  within 10 ms, at the next move of the counter. The function finds
  that the time has passed and tells Wasmtime to trap. The host gives
  the worker the outcome `killed`, which is `Killed` in Zena, where any
  other trap gives `trapped`.
- The worker is waiting, for a message or a timer, as it can in a
  `shielded` block. No Wasm code runs, so nothing calls that function.
  For this the host starts a timer of its own at the request to stop,
  which ends `kill-after` later. If the worker is waiting then, the
  host discards the instance, and the entry function, which was
  suspended at an `await`, never runs again.
- The worker is inside a synchronous function of the host, one that
  keeps the worker's thread until it returns. The host cannot end that
  call. When the call returns, the worker runs Wasm code again and is
  killed as in the first case.

The process ends when `main` returns, without waiting for workers,
whatever their options. A worker that is still unwinding at that moment
is cut off: its `cancel` and `finally` blocks do not finish.

Stopping is cancellation, and cancellation has a bug that is not fixed
(#1996). When a function throws an error while it is being cancelled,
the error is kept only if that function is the one its task was started
with. If another function called it, the error is lost and the task
ends as cancelled. The entry function is the one its task was started
with, so an error that it throws while the worker is being stopped
reaches `join()`, and the worker ends as `Threw`. An error that an
async function awaited by the entry function throws at that time is
lost, and the worker ends as `Stopped`.

**Stopping with a task group.** A worker belongs to the task group of
the task that started it. Cancelling that group asks the worker to
stop, as `stop()` does, wherever the worker's handle is by then.

```zena
let group = new TaskGroup();
let (handed, started) = Completer.create<Own<Worker<String, Index>>>();
group.spawn(async () => {
  // Started in a task of `group`, then handed to the code outside it.
  handed.complete(spawn(indexFiles));
});
let worker = await started;
group.cancel(); // asks the worker to stop
await worker.join();
```

A worker that is started outside every group, in `main` for example,
belongs to none, and only `stop()` or a drop stops it. A group that a
task of another group makes with `new TaskGroup()` is cancelled with
that other group, so cancelling the outer group also stops the workers
of the inner one.

This needs nothing new in the host or in `zena:async`. The class
`WorkerHandle` holds the host's worker, and `ByteWorker` and `Worker`
each hold a `WorkerHandle`. The constructor of `WorkerHandle` calls an
async function, `stopWithGroup`, and does not await it. An async
function belongs to the group of the task that calls it, so cancelling
the group cancels `stopWithGroup` where it waits, and its `cancel`
block calls `stop` on the host's worker. `stopWithGroup` waits for the
`WorkerHandle` to be dropped and returns then, so it does not outlive
the worker's handle.

The `WorkerHandle` and `stopWithGroup` both need the host's worker, so
it is in a `ResourceCell` that both hold. When the `WorkerHandle` is
dropped, it takes the host's worker out of the cell and drops it. If
the group is cancelled after that, `stopWithGroup` finds the cell empty
and does nothing.

### Stage 4: calls and pools

A channel is the right tool for a stream of values. Much parallel work
has a simpler shape: call a function somewhere else and await its result.

```zena
using pool = WorkerPool.create(parallelism()); // one worker per core

// A closure. `path` and `limit` are copied to the worker that runs it.
let limit = 4096;
let size = await pool.run(() => countLinesOver(path, limit));

// A top-level function, called once for each path.
let hashes = await pool.map(paths, hashFile);
```

Both lines work today
([What is built of stage 4](#what-is-built-of-stage-4)). The function
that `run` or `map` is given is sent to a worker.
[Closures that cross](#closures-that-cross) says which functions can be
passed to them.

A task group, which runs work in the same instance, is handed the work
as a closure: `group.spawn(() => hashFile(path))`. A pool is handed
work the same way. `run` takes one function of no parameters:
`pool.run(() => hashFile(path))`. A value that the function needs, here
`path`, is a variable that the closure captures. `map` takes the items
and a function of one item ([decision 17](#decisions)).

`pool.run` returns a `Future`. If the function throws, awaiting the
future throws a copy of the error, made by the rules of stage 2. If the
awaiting task is cancelled, the call in the worker will be cancelled
too, which is not built.

#### Where a call waits

In the rest of stage 4, a **call** is one request to a pool: a function
to run, which is what `run` is given, or one item of a `map` with the
function to call for it.

The pool is an object in the instance that made it, which this section
calls the pool's instance. A call that no worker has taken yet waits in
a queue in that instance's heap. For each worker of the pool, the pool's
instance runs a task, the worker's **driver**. A driver takes the oldest
call from the queue, sends it to its worker as one message, and awaits
the worker's answer, which is one message too. Then it takes the next
call. A worker runs a loop that receives a call, runs it and sends the
answer.

So a call goes to whichever worker is free first. The pool's instance
holds every call that waits, and knows which worker has each call that
runs. Two things that are built rest on that, and a third will:

- A worker traps. The channels between the worker and its driver close,
  so the driver's wait for an answer ends with no answer. The driver
  asks the host how the worker ended, as `join()` does, and fails that
  one call with a `WorkerError` that has what the host said. Then the
  driver starts a new worker and goes on with it.
- The pool is dropped. Every driver is cancelled where it waits. The
  future of each call that a worker was running fails, and so does the
  future of each call still in the queue, which no worker ever
  receives. The workers are asked to stop, as a worker is when it is
  dropped (stage 3): a call that a worker is in the middle of stops at
  its next `await` or `checkCancellation()`. A call that has neither
  runs to its end, unless the pool was made with `killAfter`.
- Cancelling one call, which is not built. A call still in the queue
  will be taken out of it. For a call that a worker has, the worker's
  driver will pass the cancellation on to that worker.

A worker has one call at a time. That suits a call that computes. A
call that awaits, such as one that reads a file, leaves its worker idle
until the file arrives. The plan is that a driver takes another call
from the queue while its worker has fewer than a fixed number of
unanswered calls, and that the worker starts each call it receives as a
task. Tasks take turns only at an `await`, so a worker in the middle of
a computation starts nothing new, and a worker whose calls all wait for
files starts the next one. Each call and each answer then carries a
number, because answers can arrive in another order than the calls were
sent. The fixed number has to be small: a call that was sent to a
worker which then computes for a long time waits there, even when
another worker becomes free.

A call will also be able to start more calls. The plan is that
`pool.handle()` gives a `PoolHandle`, which is Sendable, so a closure
can capture one and call `run` on it from inside a worker. A call made
through a handle is sent to the pool's instance and joins the same
queue. While a call awaits the results of the calls it made, its worker
runs other calls, which needs the plan of the paragraph above. That
gives fork and join: split a problem, run the parts on the pool, combine
the results, at any depth. One part of this is not designed yet. A call
that waits for calls it made is unanswered, so it counts toward its
worker's fixed number. When every worker is full of such calls, the
calls they wait for stay in the queue, and nothing moves. Two ways out
are known: a worker tells its driver when a call starts to wait for the
pool, so that the call stops counting; or a call made through a handle
runs in the worker that made it when no other worker is free.

How finely to split is bounded by the cost of a message. Hashing one file
per call is worthwhile. Adding two numbers per call is not, and never
will be while each call copies its result and what its function
captured.
[What a worker and a message cost](#what-a-worker-and-a-message-cost)
has the measurements to judge a case in between by. Thread pools in
other languages often give each thread a queue of its own and let an
idle thread steal work from another's queue. That helps when calls are
many and small. For calls as large as hashing one file, one queue is
enough, and the pool can change how it queues calls later without
changing its API.

**The alternative: one channel that every worker receives from.** The
pool would send each call into one channel, and the host would hand it
to whichever worker receives next. The pool's instance would run no
drivers. Two things are lost that way:

- The pool's instance does not know which worker took a call. When a
  worker traps, the pool cannot tell which future to fail, unless every
  worker first reports each call it takes, which is a second message
  for each call.
- A call in the channel has left the pool's instance. When the pool is
  dropped, a worker can still receive the call and run it. The same
  goes for a call whose awaiting task is cancelled, once cancelling one
  call is built, unless the pool also sends every worker the calls that
  were cancelled.

The channel has one advantage. Workers go on taking calls from it
while the pool's instance computes without awaiting. A driver is a task
of the pool's instance, so a worker that finishes a call gets its next
one only when that instance next awaits. A program that hands out its
calls and then awaits their results does not notice the difference.

#### What is built of stage 4

`WorkerPool` is built in
[pool.zena](../../packages/stdlib/zena/worker/pool.zena), with tests in
[pool_test.zena](../../packages/stdlib/tests/worker/pool_test.zena).

```zena
using pool = WorkerPool.create(parallelism());
let hash = await pool.run(() => hashFile('main.zena'));
let hashes = await pool.map(paths, hashFile);
let page = await pool.run(() => fetchPage(url)); // fetchPage is async
```

- `WorkerPool.create(size, options)` starts `size` workers.
  `parallelism()` asks the host how many workers can run at the same
  moment. With the option `killAfter`, every worker of the pool is
  started with it, so the host ends a worker that has not stopped that
  long after the pool was dropped (stage 3).
- `run(function)` takes a function of no parameters: a closure written
  as the argument, or the name of a top-level function. The parameter
  has a `sendable` function type, so the function gets that type where
  `run` is called, and `run` can write it to a message
  ([Closures that cross](#closures-that-cross)). The type of the result
  has to be Sendable, and so has the type of each variable the closure
  captured. The worker gets copies of the captured values. `run`
  returns a future, which gives a copy of the result.
- `map(items, function)` takes a function of one parameter, written as
  a closure or a name as well. The pool makes one call for each item,
  so several workers can run them at the same moment. `map` returns a
  future of an array, which has the results in the order of the items.
  If calls fail, the future fails with the failure of the call that
  fails first in time, and the other calls still run.
- `run` and `map` also take a function that gives a future, such as an
  `async` function: the worker awaits the result before it answers.
  Each is two overloads, one for a function that gives an `R` and one
  for a function that gives a `Future<R>`. `R` has to be Sendable and a
  `Future` is not, so an `async` function fits only the second.
- If the function throws, the future fails with a copy of the error,
  made by the rules that copy the error `join()` throws (stage 3). The
  worker goes on to its next call.
- If the worker traps, the future of the call it was running fails
  with a `WorkerError`. The worker that takes its place is a new
  instance, so what the earlier worker kept in module variables is
  gone.
- Dropping the pool fails the future of every call that has no answer
  yet, with an error that says the pool was dropped. A pool's drivers
  belong to the task that made the pool. So cancelling that task's
  group cancels the drivers, which fails those futures with the same
  error, and every later `run` on the pool fails with it too.

Not built:

- Cancelling one call. When the task that awaits a call's future is
  cancelled, the call still runs, and its answer is discarded.
- Several calls in a worker at a time. A call of an `async` function
  that waits for a file keeps its worker until it answers.
- `PoolHandle`, for calls made from inside a worker.
- An owned end of a channel in a captured value, an item or a result. A
  closure that captures an `Own` value is an error
  ([Closures that cross](#closures-that-cross)). A type parameter
  accepts a type with an `Own` value in it only when it is declared
  `scoped`
  ([What the compiler writes for an end](#what-the-compiler-writes-for-an-end)).
  The pool keeps an item in a field of its queue until a worker is
  free, and the compiler's rules for a value of a `scoped` type
  parameter ([ownership.md](./ownership.md)) do not allow that. So the
  type parameter of `map` for the item is not `scoped`. The type
  parameter for the result is not `scoped` either, so a result with an
  end in it is an error too. Whether the pool's code would compile with
  a `scoped` type parameter for the result has not been tried. A program that has to hand a
  worker a channel end starts that worker itself, with `spawn`.
- The kinds of closure listed at the end of
  [Closures that cross](#closures-that-cross).

**How a call crosses.** A call is one message. It starts with the
function id of a runner, which the next paragraph explains. A function
id is a number
([How a function reference reaches the worker](#how-a-function-reference-reaches-the-worker)).
Then comes the function to run, written as "How a closure crosses"
below describes. The message of a call that `map` made ends with the
item, written by the encoder for the item's type.

A worker's loop is one function that answers every call, whatever type
the call's function and result have, and it is not generic. A call of
`encode<T>` or `decode<T>` is compiled for one `T`, so the loop cannot
itself read a function or encode a result. `zena:worker` has generic functions for that, named
runners in [pool.zena](../../packages/stdlib/zena/worker/pool.zena).
`runCall<R>` reads a function that gives an `R`, calls it and encodes
the result. `run<R>` puts the id of `runCall<R>` first in the call's
message, and the worker's loop turns that id into a function and calls
it with the rest of the message. The loop can call a runner without
knowing `R`, because every runner is called the same way: with the
call's message and a writer for the answer. There are
four runners: one for `run`,
one for `map`, which also decodes the item, and for each of the two a
second one for a function that gives a future, which awaits the result
before it encodes it. `spawn` starts a typed worker with the id of a
generic function for the same reason
([How a typed worker starts](#how-a-typed-worker-starts)). The answer
is one byte that says how the call ended, and then the result or the
error.

**How much faster.**
[examples/workers/pool.zena](../../examples/workers/pool.zena) makes 32
calls, first on a pool of one worker and then on a pool of
`parallelism()` workers. Each call counts the primes below a limit of
its own, and the largest limit is about twice the smallest. On a
virtual machine with 16 threads, the pool of 16 workers is 8 to 9.5
times as fast as the pool of one, with the time to start the workers
counted for both. Why it is not closer to 16 times as fast has not been
measured. That a call with a larger limit takes longer may be part of
it.

#### Closures that cross

A closure can run on a worker when the compiler can send what it
captured. What crosses is a function id and the captured values ("How
a closure crosses", below, says which function). The rules, checked
where the closure is written:

- Every captured variable is a `let`, and its type is Sendable. A
  captured `var` is an error, because the two sides would each have their
  own.
- A captured value is copied, by the rules of stage 2.

Two more rules are planned and not built. A captured `Own<T>` will
move, as it does when passed to a function. `this` will be captured
only if its class is Sendable, and the worker will get a copy. Today a
closure that captures either is an error (the list at the end of this
section).

The checker finds what a closure captured with
[capture.zena](../../packages/compiler/src/lib/analysis/capture.zena),
and the rules are in
[sendable-function.zena](../../packages/compiler/src/lib/checker/sendable-function.zena).

`run` and `map` take the function as a parameter of a `sendable`
function type, such as `sendable () => R`, and so will stage 5's
`serve`. [sendable-functions.md](./sendable-functions.md#the-sendable-function-type)
describes the type. A closure written where such a type is expected is
checked against the rules above and gets the type there. So does a
closure with `sendable` before it, which can be kept in a variable
before it is passed to `run`.

A function gets a `sendable` type only where it is written: as a
closure, or as the name of a top-level function. A top-level function
captures nothing, so `pool.map(paths, hashFile)` sends no captured
values. A closure that was first stored in a variable of an ordinary
function type is an ordinary closure value, whose captures the compiler
can no longer see, so `let f = () => …; pool.run(f)` is an error. A
value that already has a `sendable` type can be passed on, stored and
called, so a function with such a parameter can hand its argument to
`run`.

The function has to fit the `sendable` type that is expected, and what
fits differs for a name and a closure. Below, `F` is that type without
`sendable`:

- A name has to have the type `F` exactly. The instance that receives
  the function looks it up by its id and its type
  ([How a function reference reaches the worker](#how-a-function-reference-reaches-the-worker)).
  The name of a generic function stands for one of the function's
  specializations, the one whose type is `F`: where a
  `sendable (value: i32) => i32` is expected, the name of a
  `same<T>(value: T): T` stands for `same<i32>`. That needs an `F`
  that the expected type writes out. `map` is generic, so its `F` has
  type parameters in it, and a generic function's name is an error
  there (the list at the end of this section).
- A closure's parameters take their types from `F`, as they do wherever
  a function type is expected. Its result can be of the result type of
  `F` or of a refinement of that type: `() => text.utf8.length` is
  accepted for a `sendable () => i32`, though a length has the type
  `NonNegative`. The closure is then compiled as a `() => i32`, the
  way `var n = text.utf8.length` makes `n` an `i32`.

A function of a `sendable` type is a Sendable value, and a function
of an ordinary type never is one. So `encode` writes a `sendable`
function, a channel carries one, a class that declares `Sendable` can
have one in a field, and a closure that crosses can capture one.
`run` and `map` write their function to the call's message with
`encode`, as described below.
[sendable-functions.md](./sendable-functions.md#how-a-value-of-the-type-is-used)
has an example with a channel and the rules for a function that
captured a class instance.

Two more questions about what a function that crosses may do are
decided ([decision 4](#decisions)). Both rules are built:

- **A write through a captured value is an error.** Suppose the
  closure captures `let results = new HashMap<String, Hash>()` and sets
  `results[path]`. The worker changes its copy, and the parent's map
  stays empty. The rule covers any write to an object that a captured
  variable leads to, in the closure's body or in a function the body
  calls. The compiler reports the writes it can trace back to the
  captured variable, and a few kinds of write still compile and are
  lost
  ([sendable-functions.md](./sendable-functions.md#what-the-compiler-checks)
  lists them).
- **A use of a module variable is an error**, unless the variable's
  declaration says that each instance has its own, with the word
  `local`. Suppose `hashFile` adds one to a module variable `hashed`,
  and the program calls `pool.map(paths, hashFile)`. Each worker would
  add to its own `hashed`, and the parent's would stay 0. The rule
  covers a read or an assignment in the function's body and in
  everything the body leads to, for a closure and for a top-level
  function passed by name. A parser that keeps a string table for each
  worker declares the table `local`.
  [sendable-functions.md](./sendable-functions.md) has the rule, the
  declaration, how the compiler follows the calls, and
  [what is built](./sendable-functions.md#what-is-built).

**How a closure crosses.** Take the closure of stage 4's first example:

```zena
let limit = 4096;
let size = await pool.run(() => countLinesOver(path, limit));
```

It captures `path` and `limit`. For this closure the compiler makes a
function, the closure's **maker**, which takes the captured values as
one tuple and builds the closure again. Written by hand it would be:

```zena
function make(captured: (String, i32)): () => i32 {
  let (path, limit) = captured;
  return () => countLinesOver(path, limit);
}
```

A closure that captured one variable has a maker that takes the value
itself, without a tuple.

The compiler makes a second function for the closure, its **writer**,
which writes to a message what another instance needs to build the
closure again. A value of a
`sendable` type holds a reference to its writer, beside the function
and the captured values that every closure holds
([sendable-functions.md](./sendable-functions.md#representation)). A
program cannot name a maker or a writer, so it cannot ask for a maker's
id with `functionId`. The compiler gives the maker a number as it gives
one to a top-level function whose id a program asks for.

`run` writes the function to the call's message with
`encode<F>(message, target)`, where `F` is the `sendable` type, and
the worker reads it with `decode<F>(message)`, which gives an `F` to
call. For a function, `encode` calls the writer that the value holds,
and `decode` calls `$messageReadFunction<F>` of
[message.zena](../../packages/stdlib/zena/worker/message.zena). The
writer writes two function ids and then the captured values:

- The first id names a generic function of `zena:worker`,
  `rebuildClosure<E, F>`, where `E` is the type of the captured values,
  here `(String, i32)`. `$messageReadFunction` knows the function only
  as an `F`, so it cannot decode the captured values itself. It turns
  the first id into a function and calls that with the second id and
  the rest of the message.
- The second id is the id of `make`. `rebuildClosure<E, F>` decodes an
  `E`, turns the second id into `make`, and calls `make` with what it
  decoded.

A pool's runner is found the same way
([What is built of stage 4](#what-is-built-of-stage-4), "How a call
crosses").

A function that captured nothing has a maker that takes nothing. That
is a top-level function passed by name, and also a closure that uses no
variable from around it. Its writer writes two ids and no values. The
first id names `rebuildFunction<F>` in place of `rebuildClosure<E, F>`.
`rebuildFunction<F>` decodes nothing: it turns the second id into the
maker and calls it.

A program that has no `zena:worker` in it can still give a function a
`sendable` type. Nothing in such a program can send the function, so
the compiler makes no maker and no writer for it, and the value holds
no writer.

The writer copies the captured values when it is called. The pool
calls it when it writes a call's message, which is when a worker is
free. So a captured object is copied then, and not when `run` is
called: a change made to the object between the two moments reaches the
worker.

`map` takes a function of one parameter, such as
`(path) => countLinesOver(path, limit)`. Each item is a call of its
own, whose message holds the function and then the item. So the
captured values are written once for each item.

The captured values cross as one tuple, which an encoder can write
when every element's type is Sendable. The check of the capture rules
reports a captured variable of another type, at the closure. Two
captures of the same object arrive as one object, as two elements of
any tuple do. The tuple is a part of the message that holds the
function, so an object that the function captured and that the
message holds in another place also arrives as one object
([sendable-functions.md](./sendable-functions.md#representation)).

The body of the closure is compiled as it is for any closure, since the
maker only builds the closure again. So the body can hold another
closure or a `try` with no more work in the compiler. A closure that
awaits has the type `() => Future<R>`, and `run` takes it as it takes
an `async` top-level function.

The tests are
[sendable_function_test.zena](../../packages/stdlib/tests/worker/sendable_function_test.zena)
and
[pool_test.zena](../../packages/stdlib/tests/worker/pool_test.zena),
which send functions to workers, and
[message_function_test.zena](../../packages/stdlib/tests/worker/message_function_test.zena),
which has functions inside other values and on channels.

These cases are not built yet, and each is reported as an error where
the function is written:

- A closure that captures `this`. Until the planned rule is built, the
  author copies what the closure needs to `let` variables, and the
  closure captures those. That also sends less: the planned rule copies
  the whole object for a closure that reads one field.
- A closure written in a generic function, or in a method of a generic
  class. The compiler would have to make one maker for each
  specialization of the function around it. That is more work, with
  the same design.
- A captured `Own<T>`. A closure keeps the captured values until it is
  written to a message, and a call keeps the closure in the pool's
  queue until a worker is free. The queue cannot hold an owned value as
  it is written today, for the reason an item of `map` cannot
  ([What is built of stage 4](#what-is-built-of-stage-4)).
- The name of a generic function passed to a function that is generic
  too, as in `pool.map(numbers, same)` for a `same<T>(value: T): T`.
  `map` gets its own type arguments from its arguments, and the
  compiler does not choose a specialization of `same` while it works
  them out. The author writes `(number) => same(number)`, or writes
  the type arguments of `map`: `pool.map<i32, i32>(numbers, same)`.

One error is reported late and without a place in the source. An array
literal is an `ImmutableArray`. A message can hold the elements of one,
and no decoder can make one
([An array whose elements cannot be assigned](#an-array-whose-elements-cannot-be-assigned)).
A closure that captures `let names = ['a', 'b']` passes the check and
fails when the compiler generates the code that reads the captured
values. The author captures `fixed(['a', 'b'])` instead.
[Decision 10](#decisions) is whether the checker should reject the type.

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
using index = await serve<Index>(() => new TrigramIndex());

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
[sendable-survey.md](./sendable-survey.md#remote-objects-and-handles)
lists what other systems have in the place of `Remote`.

#### What a handle offers

A `TrigramIndex` has fields, such as its table of trigrams and a count
of its documents. None of them is on the handle, and the program wrote
nothing to keep them off. The handle's type is `Own<Index>`, and
`Index` lists three methods. A class's fields are not members of an
interface that the class implements, so a handle offers what its
interface lists and nothing else. Nothing in the type system has to
remove a member.

The price is that the author writes the interface next to the class,
and each method's signature twice. The rest of this section is about
three things a program could want beyond that: a field whose value a
handle holds a copy of, a handle type that the compiler works out from
the class, and a field whose value a handle fetches from the object at
each read, without `await`. They are [decision 16](#decisions). The
first is decided and not built, the second waits, and the third is
decided against.

##### A field that a handle holds a copy of

An interface can declare a getter. On `Index` it could be the name of
the index:

```zena
interface Index extends Remote {
  name: String { get; }
  // add, search and watch as before
}

using index = await serve<Index>(() => new TrigramIndex('docs'));
console.log(index.name); // no await
```

In an interface that extends `Remote`, a getter would mean a value that
is set when the object is made and never assigned again. The handle is
given a copy of the value when the handle is made, and `index.name`
reads the copy. A handle that is cloned, or sent on in a message, takes
its copy along. Two rules make that sound, and the compiler can check
both where a class implements the interface, which is where it checks
the methods already:

- The class implements the member as a field without `var`. A getter
  with a body could give another value at each call, and a `var` field
  could be assigned after the handle was made.
- The field's type is Sendable, since the value is copied.

A class that breaks a rule gets an error at its declaration, such as
"`name` is a member of the `Remote` interface `Index`, so
`TrigramIndex` has to declare it as a field without `var`". Swift has
this rule for actors: code outside an actor, in the actor's module,
reads a `let` property of the actor without `await` when the
property's type is `Sendable`
([SE-0306](https://github.com/swiftlang/swift-evolution/blob/main/proposals/0306-actors.md)).

The copy is made as a message's copy is. If the field holds a
`GrowableArray`, the handle has the elements the array had when the
handle was made, and does not see elements that are added later. A
field of a type that cannot change, such as a `String`, a number or a
record of those, has no such surprise.

##### A handle type that the compiler works out

Comlink, a JavaScript library for calling objects in a worker, needs
no interface. A program writes `wrap<TrigramIndex>(worker)` and gets a
value of the type `Remote<TrigramIndex>`. TypeScript computes that type
from the class: each method stays and returns a promise, and each
property becomes a promise of its value. The rule is written in
TypeScript's own type language, with a mapped type and conditional
types.

Zena could have the same thing: `Handle<TrigramIndex>`, with no `Index`
interface. The compiler would decide for each member of the class
whether the handle has it:

- A public method is on the handle when its parameters are Sendable and
  its result is Sendable or a `Future` of a Sendable type. A result of
  type `R` becomes `Future<R>`, and a `Future<R>` stays as it is.
- A public field with no `var` and a Sendable type is copied into the
  handle, as in the section above. Any other field is left off.
- A decorator can keep a member off that would otherwise be on:
  `@local` on a method or a field.
- A member that is left off, such as a method that takes a function, is
  not a member of the handle type. A call of it through a handle is an
  error that says why the member is not there.

A type cannot do this alone. In JavaScript the object behind a
`Remote<T>` is a `Proxy`, which turns any member that is asked for into
a message when the program runs, so TypeScript only has to describe it.
Zena has no such object. The class behind a handle is written by the
compiler, one method for each member, and so is the dispatcher in the
worker. The compiler therefore has to know itself which members a
handle has.

That is why `Handle<T>` would be a builtin type operator, as
`Awaited<T>` is ([type-operators.md](./type-operators.md)): a type with
a name and an import, whose meaning is fixed in the compiler. The
alternative
is a general mapped type in the language, which takes the members of a
class that pass a test, for example a test for a decorator, and gives
each a new type. A program could then write `Handle<T>` itself. It
would still describe a type that only the compiler can make a value
of, so the compiler's rule and the program's mapped type would have to
agree. Mapped types also have no other use in Zena so far, and
type-operators.md asks for a general form only when several builtin
operators turn out to have the same shape.

A handle type that is worked out has one cost that the interface does
not have. What a handle offers changes when the class changes: a
method added to `TrigramIndex` for its own module's use is on every
handle unless its author marks it. With an interface, the author chose
the three methods.

##### A field that is read from the object each time

The third possibility is to allow every field, and to have
`index.count` ask the object for its value at that moment, without
`await`. The instance that reads would send a request and wait for the
answer, with its thread stopped.

On wasmtime the host can do that: workers are threads of one process,
and a host function can block the calling thread until another
instance answers. Four things come with it.

- **Two instances can wait for each other for good.** While an
  instance is stopped in such a read, it runs no task, and so it does
  not run the dispatcher that answers calls to its own objects. If the
  worker, before it answers, calls back into the reading instance, both
  wait and neither can go on. A worker can call back as soon as the
  reading instance has given it a handle to one of its own objects,
  with `remote(listener)`. With `await` the reading instance's
  dispatcher keeps running, and the call back is answered.
- **The read waits for the worker's code.** Another thread cannot read
  a field out of a running instance's heap, so the request is answered
  by the worker's dispatcher, when the worker next reaches an `await`. A
  field read then takes as long as the longest stretch the worker
  computes without one.
- **Nothing can cancel it.** Cancellation reaches a task at an
  `await`, and a stopped thread is at none.
- **A browser does not allow it on the main thread.** The page's own
  thread may not block: `Atomics.wait` throws there. That thread is
  where a program most often holds a handle to a worker. In a browser's
  worker a blocking wait is allowed, and needs memory that is shared
  with the other thread, which a page gets only when its server sends
  the headers for cross-origin isolation. JavaScript Promise
  Integration, with which a browser suspends a WebAssembly function
  until a promise settles, could suspend the reading function instead
  of the thread. Other events would then run in the instance while the
  function is in the middle of a statement, so the program's state
  could change at a place where it wrote no `await`.

The read would also cost a round trip, 36 µs on the machine of
[What a worker and a message cost](#what-a-worker-and-a-message-cost),
at a place in the program that looks like a field access.

##### What is decided

A handle's type stays the interface that the author writes, and a
`Remote` interface gets the copied getter. Together they cover what a
program usually reads from a remote object without wanting to wait: its
name, its id, the options it was made with. The getter is built with
the rest of this stage.

`Handle<T>` waits until programs show that writing the interface is a
burden. It would then be a builtin type operator.

A handle has no field that is read without `await`. Such a read works
on wasmtime and not on a browser's main thread, and it can stop two
instances for good.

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

| Workload                                                           | Stage | What it exercises                                                                           |
| ------------------------------------------------------------------ | ----- | ------------------------------------------------------------------------------------------- |
| Echo: send a buffer, get it back                                   | 1     | Start time, round-trip time, bytes per second                                               |
| Mandelbrot rows: the parent sends row numbers, workers send pixels | 1     | Many small requests, large replies, scaling with cores                                      |
| Hash every file in a directory                                     | 2     | A user class in a message, file I/O inside a worker                                         |
| A tree of case classes, sent and compared                          | 2     | Encoder speed per object, with and without identity tracking                                |
| `zena fmt --check` and `zena lint` over a workspace                | 4     | A pool, `map`, errors and diagnostics crossing; a real tool                                 |
| SAT portfolio: one formula, several solver settings, first wins    | 4     | A pool with `killAfter`: the losers never await; a formula is integer arrays, cheap to send |
| Parallel parse of the compiler's own sources                       | 4     | 110 node classes, tens of megabytes of tree                                                 |
| Check and lower the compiler's libraries, one library per worker   | 1     | `.zir` bytes back to the parent; needs open ZIR lowered before reachability                 |
| A search index served by one worker                                | 5     | A remote object, results over a channel, release on drop                                    |

## Implementation order

1. Built. In the compiler, function ids for top-level functions, the
   table of function numbers, and the export every worker starts at. The
   `channels` and `workers` host interfaces on wasmtime, and
   `zena:worker` over them, with byte messages. The echo and Mandelbrot
   workloads, with their measurements recorded in this document.
2. Built in part: `Sendable` in the checker; encoders and decoders for
   numbers, strings, tuples, records, arrays, and the classes and
   interfaces of a program, with identity within a message and cycles;
   the standard library's collections; `Sender<T>` and `Receiver<T>`;
   `spawn` with an entry that takes typed ends; `for await` over a
   receiver or a worker; channel ends in messages; unions of tuples;
   unions of classes and interfaces; records with optional fields; a
   field of the
   type `Sendable`; an `Error` in a message.
   Left: an encoder that a class writes for itself
   ([decision 12](#decisions)), when a program needs one.
3. `join()`, errors across, `stop()`, stop on drop, stop with the
   spawner's task group, a stop that arrives at a
   `checkCancellation()`, and `killAfter`, which ends by force a worker
   that does not stop: built.
4. Built in part: `WorkerPool`, with `run` and `map` for closures and
   top-level functions, `async` ones included. Left: cancelling one
   call, several calls in a worker at a time, and `PoolHandle`.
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

Each row is a choice. The first option is the decision where a row is
decided, and the recommendation where it is not. Rows 2, 3, 4, 6, 14,
15, 16 and 17 are decided. Row 14 changed what row 2 was first decided
as, and row 2 now says the same as row 14. Row 12 waits until some
class needs an encoder of its own. The others are still open. Rows 11
and 13 are not decided, and their first option is what is built. The
reasons for rows 14 to 16 are in
[sendable-survey.md](./sendable-survey.md). Rows 14 and 17 are built.
Row 4 is built ([Closures that cross](#closures-that-cross)). The lint rule of row 15
is not written yet
([#1980](https://github.com/elematic/zena/issues/1980)), and the getter
of row 16 is built with stage 5.

| #   | Question                                             | Options                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | What code a worker runs                              | **A second instance of the program.** One build, and types agree by construction. / A module emitted per entry from the start: smaller, which matters in browsers, and nothing works until the compiler can do it (stage 8 adds it later). / A separately compiled program: that is an extension.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 2   | How a type becomes Sendable                          | **Declared by classes and interfaces; inferred for records, tuples, arrays, enums, sealed classes and case classes without a `var` field.** Row 14 has the reason. / Inferred for `final` classes too, which was built first: a class is then copied because another class has a field of it. / Always inferred from the whole program: errors appear far from their cause.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 3   | Whether a message keeps object identity              | **Yes, for every class instance, with a per-class opt-out if it measures slow.** Needed for a symbol that points at a node. / Trees only: simpler and faster, and a cycle is an error.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 4   | What the compiler rejects in a function that crosses | **A captured `var`, a write through a captured value, and a use of a module variable that is not declared as one per instance** ([sendable-functions.md](./sendable-functions.md)). / Module variables are allowed: a write to one is lost and a read gives the worker's own value. / Only non-Sendable captures: lost writes compile.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 5   | Which interfaces get handles                         | **Interfaces that extend `Remote`.** The declaration says the object stays where it is. / Any interface whose methods all return futures: less to write, and whether a value is copied or referenced follows from a rule the reader has to know.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 6   | Ending a worker that neither awaits nor checks       | **An option at spawn and on a pool, off by default, and an error at spawn on a host that cannot kill.** The host ends such a worker by force, and none of the worker's code runs after that. On wasmtime, code that can be ended that way checks a counter in every loop, which makes it 12.5% slower on the Are We Fast Yet benchmarks, and the program is compiled a second time with those checks. / Every worker can be ended by force, and every worker runs the slower code. / Never: such a worker runs until `main` returns.                                                                                                                                                                                                                                                                                                                          |
| 7   | What compiler workers exchange first                 | **A library's `.zir` bytes: a worker checks and lowers a library and sends back its open ZIR and outline.** One format for the cache and for workers, and byte messages are enough; it waits for open ZIR that is lowered before reachability. / Each worker runs today's compiler through reachability and takes a range of functions to lower and emit: possible now, shows how the per-function work scales, and is thrown away afterwards. / The parent runs reachability and sends what it decided to every worker as a frozen value: needs stages 2 and 7.                                                                                                                                                                                                                                                                                              |
| 8   | Names                                                | **`zena:worker`, `Sendable`, `Remote`, `Frozen<T>`.** [isolated-functions.md](./isolated-functions.md) already uses `Sendable` and `Frozen<T>`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 9   | What a channel is at the host boundary               | **A queue the host holds, with async `send` and `receive` on its ends.** Many senders, many receivers, and ends that move inside messages. / The same queue, with a receiver's messages read as a `stream<list<u8>>`: one read can take several messages; not measured yet. / A WIT stream as the channel: one writer and one reader, no buffer, and only the readable end can be passed on.                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 10  | Whether an `ImmutableArray` can be in a message      | **It is not Sendable.** The checker reports it where the type is named, with its place in the source, and a program sends `fixed([1, 2, 3])`. A class with an `ImmutableArray` field is then not Sendable either. / It is Sendable, a message can be written from one, and reading one is an error when the compiler generates code. This is what is built: [An array whose elements cannot be assigned](#an-array-whose-elements-cannot-be-assigned). / `ImmutableArray` is built over a Wasm array that can be assigned, so a decoder can fill it: an `ImmutableArray<Dog>` is then no longer an `ImmutableArray<Animal>` without a copy.                                                                                                                                                                                                                   |
| 11  | Whether a bare array keeps its identity in a message | **No: a `FixedArray` that a message reaches twice arrives as two arrays, and a class around an array arrives as one object.** A WebAssembly array has no field for a number, and this costs nothing per array ([Arrays](#arrays)). / Yes, with a list of the arrays written to the message, which the encoder searches for each array it reaches: a message of a thousand arrays makes half a million comparisons. / Yes, by making `FixedArray` a class around the WebAssembly array: every array is then two objects, and every element is read through one more field.                                                                                                                                                                                                                                                                                     |
| 12  | How a class writes its own encoder                   | **It gives a value that stands for it: `[Sendable.encode](): W` returns a value of a Sendable type `W` that the class picks, and a static `[Sendable.decode](wire: W)` makes the object from one.** The compiler's encoder for `W` writes that value and its decoder reads it, so a class of interned names gives its text and a class with a cache gives a record of its other fields. The class never touches the bytes of a message. / `[Sendable.encode](writer)` and a static `[Sendable.decode](reader)`, which take the `MessageWriter` and `MessageReader` of `zena:worker`: the class chooses its bytes. `Sendable` is declared in `zena:core`, which would then have to declare the writer and the reader too, and the class calls the writer once for each field, where the compiler's encoders reserve the bytes of a whole record with one call. |
| 13  | What a copy of an `Error` has for a stack trace      | **The sender's, as text.** `getStackTrace()` of the copy gives where in the sender's code the error was made. The text is most of the message, about 700 bytes for 15 calls ([Errors](#errors)). / None: an error in a message is small, and a failure in a worker arrives without the place it happened. / The stack of the place where the copy was read: the reader's code already knows that place. / Both, the sender's text and then the reader's stack, as Java's RMI does: fits the `join()` of stage 3, and is not built.                                                                                                                                                                                                                                                                                                                            |
| 14  | Whether a `final` class has to declare `Sendable`    | **Yes: a class is Sendable only when it, or a class or an interface above it, declares it.** Records, tuples, arrays, enums, sealed classes and case classes without a `var` field need no declaration, and an error class is Sendable by its fields. A class is then copied only when its author said that a copy works, which is the rule the standard library's classes already follow. / No, as row 2 first had it: nothing to write, and a class can be copied because another class has a field of it. / Only a class that its package exports has to declare it, as in Swift: what a library promises is written down, and inside a package nothing changes.                                                                                                                                                                                           |
| 15  | Whether a `var` field in a Sendable class warns      | **Only in a lint rule that is off by default** ([#1980](https://github.com/elematic/zena/issues/1980)). Under row 14 the author has said that a copy works, and a tree whose nodes point to their parent has such a field, so most reports would be for code that is right. A program that wants them turns the rule on. / No report at all. / A lint rule that is on by default. / An error for using a value after it was sent, as in Rust and Swift: it reports the mistake itself, and the compiler would have to know that nothing else refers to the value.                                                                                                                                                                                                                                                                                             |
| 16  | Whether a handle to a remote object has fields       | **Only fields that are set once: a getter of a `Remote` interface is a field without `var`, of a Sendable type, in each class that implements it, and a handle holds a copy.** A handle offers what its interface lists, so nothing else has to be kept off it. / None: every member is a method that returns a `Future`. / A handle type that the compiler works out from a class, `Handle<T>`, as a builtin type operator: no interface to write, and what a handle offers changes with the class. / The same as a mapped type that a program writes: more language, and the compiler still writes the class behind a handle. / Every field, read without `await`: two instances can wait for each other for good, and a browser forbids the wait on its main thread. ([What a handle offers](#what-a-handle-offers))                                       |
| 17  | Whether `run` takes an argument beside the function  | **No: `run` takes only a function of no parameters, `pool.run(() => hashFile(path))`.** A call is then written as it is for a task group, and the argument is a captured value like any other. `map(items, function)` keeps its two parameters, since each item is the function's argument. / Both forms: `pool.run(hashFile, path)` beside the closure. A call can then be written in two ways.                                                                                                                                                                                                                                                                                                                                                                                                                                                              |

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

**A call around every function that crosses.**
`spawnWorker(functionId(shout))`, and `pool.run(sendable(() => …))`
for a closure, with no conversion at the argument. A function's name
would then mean the function value in every place. Each call that
starts a worker would be longer by a wrapper that tells a reader nothing
the parameter's type does not. So the conversion is at the argument, and
`functionId` is kept for an id that a variable holds.

**The id found when the program runs.** `spawnWorker` would be an
ordinary function that takes the function value, `entry: WorkerEntry`,
and reads the number out of it. Every value made from a top-level
function would have to hold its number, which no function value does
today. A variable could then be passed. So could a closure, which has
no number, and that mistake would show when the program runs and not
when it is compiled. And what a closure captures can only be checked
where the closure is written, so stage 4 would need the rule at the
argument anyway.

**An export for each function a worker starts at**, which the host
calls by name.
[How a function reference reaches the worker](#how-a-function-reference-reaches-the-worker)
says why a number in a table is used for a worker of the same program.

**A conversion wherever the type is expected, with a target in the
type.** [isolated-functions.md](./isolated-functions.md) proposes a
type `Isolated<Target, F>`, to which a function or a closure converts
in any place that expects one, an annotated `let` included.
`Target` says where the function runs: in a worker, in a shader, in the
style engine of a window. Here only an argument is
converted, so that a function's name keeps its meaning everywhere else,
and no part of this design uses `Target`.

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
- [sendable-survey.md](./sendable-survey.md): what fourteen languages
  and systems let a program send, with their sources.
