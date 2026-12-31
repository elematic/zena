---
title: 'Parallelism and Workers'
description: 'Multi-core parallelism in Zena: WorkerPool, typed channels, Sendable types, structured concurrency, and instance isolation.'
status: In progress
statusType: warning
---

::: warning In Progress Feature

Typed workers, `Sendable` encoding, `WorkerPool`, and structured lifecycle
management (`TaskGroup` cancellation, `using` cleanup, `killAfter`) work on
the `zena` / Wasmtime host. Typed remote-object worker APIs, browser and
Node.js host support, and zero-copy buffer sharing are in progress or planned.

:::

Zena separates **concurrency** from **parallelism**:

- [`async` and `await`](/guide/async/) run concurrently on a single thread,
  cooperatively switching at `await` points with no shared-memory data races.
- **Workers** (`zena:worker`) run on separate OS threads for CPU-bound parallel
  work, each in its own isolated WebAssembly instance of the same compiled
  program.

Because every worker runs an instance of the same `.wasm` program, there is no
separate worker bundle to build and no manual serialization protocol to keep in
sync. The parent and its workers share the exact same types and functions, and
the compiler generates encoders and decoders for every `Sendable` type.

## Running parallel work with `WorkerPool`

For most parallel workloads, `WorkerPool` is the simplest entry point. Create a
pool with `WorkerPool.create`, bind it with `using` so its workers shut down
when the block exits, and dispatch closures or top-level functions with `run`
or `map`:

```zena
import {WorkerPool, parallelism} from 'zena:worker';

function square(n: i32): i32 {
  return n * n;
}

export async function main(): Future<void> {
  using pool = WorkerPool.create(parallelism());

  // Run a closure on a worker; captured values are copied automatically.
  let factor = 3;
  let single = await pool.run(() => square(7) * factor);
  console.log(`single: ${single}`);

  // Map a collection across the pool, preserving input order.
  let results = await pool.map([1, 2, 3, 4, 5], (n) => square(n) * factor);
  for (let r in results) {
    console.log(`${r}`);
  }
}
```

Closures passed to `pool.run` or `pool.map` must be **sendable**: everything
they capture must satisfy `Sendable`, and they cannot mutate variables from the
enclosing scope. The compiler checks this statically before the closure ever
crosses a thread boundary.

## Typed workers and channels

When you need a long-lived worker that maintains its own state and exchanges a
stream of messages, use `spawn` with typed channels (`Sender<T>` and
`Receiver<T>`):

```zena
import {Own} from 'zena:core';
import {Receiver, Sender, spawn} from 'zena:worker';

type Order = {id: i32, lines: FixedArray<(String, i32)>};
type Reply = {id: i32, total: i32};

async function totals(
  orders: Own<Receiver<Order>>,
  replies: Own<Sender<Reply>>,
): Future<void> {
  for await (let order in orders) {
    var total = 0;
    for (let (_, count) in order.lines) {
      total += count;
    }
    await replies.send({id: order.id, total});
  }
}

export async function main(): Future<void> {
  using worker = spawn(totals);
  await worker.send({id: 1, lines: fixed([('bolt', 40), ('nut', 2)])});

  if (let (true, reply) = await worker.receive()) {
    console.log(`order ${reply.id}: ${reply.total}`);
  }

  worker.close();
  await worker.join();
}
```

Key properties of typed channels:

- **Compiler-generated codecs.** Primitives, strings, enums, tuples, records,
  arrays, standard library collections (`GrowableArray`, `HashMap`, `HashSet`,
  `Box`), `Option`, `Result`, `Error` subclasses, sealed hierarchies, and
  classes implementing `Sendable` encode and decode directly through linear
  memory, preserving object identity and cycles.
- **Channel ends can move.** `Sender<T>` and `Receiver<T>` are affine
  `resource class` handles. You can include an `Own<Sender<Reply>>` inside a
  message to send a reply channel to another worker; ownership moves to the
  receiver and the sender can no longer use that handle.
- **Async iteration.** Both `Receiver<T>` and `Worker<In, Out>` work directly
  with `for await`.

### Making a class `Sendable`

Records, tuples, primitives, strings, error classes, and immutable case classes
are `Sendable` automatically. Custom classes opt in explicitly so mutable
non-transferable state is never copied by accident:

```zena
import {Sendable} from 'zena:worker';

class Range(first: i32, last: i32) implements Sendable {}
```

## Structured concurrency and lifecycle

Zena extends its structured concurrency model from async tasks to OS-thread
workers:

- **Lexical ownership.** `Worker` and `WorkerPool` are `resource class`es.
  Binding them with `using` guarantees they stop and clean up when leaving a
  scope, even on early return, thrown exceptions, or cancellation.
- **Cancellation propagation.** Stopping a worker (`worker.stop()`), dropping
  it, or cancelling the enclosing `TaskGroup` delivers cancellation to the
  worker's entry function at its next `await` or `checkCancellation()`.
- **Error propagation.** `await worker.join()` waits for the worker to finish.
  If the worker threw an `Error`, `join()` rethrows a copy of that error
  (preserving its class and stack trace) in the parent. If a worker fails and
  is dropped without being joined, the runtime logs the failure to stderr so
  errors are never silently lost.
- **Hard timeouts (`killAfter`).** A worker started with a `killAfter` duration
  is terminated by the host if it does not stop within that grace period after
  being cancelled, guarding against runaway synchronous loops.

## Instance isolation and `local var`

Each worker has its own Wasm GC heap and its own copy of every module variable.
To make per-instance state explicit, mutable library variables accessed from
worker code are declared with `local var`:

```zena
local var processedCount = 0;
```

Two workers never share mutable GC objects, so data races on heap state are
impossible by construction.

## What is coming next

Workers are built in stages, and later phases extend the same model:

- **Typed remote worker object APIs.** Expose a class instance running inside a
  worker as a typed async proxy to other workers or the parent, turning method
  calls into typed message exchanges without writing manual message loops.
- **Browser and Node.js hosts.** Run `zena:worker` over Web Workers and
  `worker_threads` on JavaScript targets.
- **Zero-copy sharing.** Share immutable data and byte buffers across workers
  without copying on every send.
- **Parallel compiler.** Use Zena's worker pools inside the self-hosted
  compiler to parse, check, and lower libraries in parallel.

## Next

- [Async Programming](/guide/async/) — `async`/`await`, `Future<T>`, and `TaskGroup` cancellation
- [Resources and Ownership](/guide/resources/) — `using`, `Own<T>`, and `Borrow<T>`
- [Concurrency Design](https://github.com/elematic/zena/blob/main/docs/design/concurrency.md) — full architecture and staged roadmap
