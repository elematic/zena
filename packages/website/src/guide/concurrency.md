---
title: 'Concurrency Overview'
description: 'How Zena combines single-threaded async/await, scoped cancellation, and multi-core workers into one structured concurrency model.'
---

Zena separates **concurrency** (interleaving I/O and asynchronous work on one
thread) from **parallelism** (running CPU-bound work across multiple threads),
while uniting both under one structured concurrency model.

## Single-threaded async and multi-core workers

| Mechanism                                  | Runs on          | Best for                                                  | State sharing                                          |
| :----------------------------------------- | :--------------- | :-------------------------------------------------------- | :----------------------------------------------------- |
| [`async` / `await`](/guide/async/)         | Single thread    | I/O, HTTP servers, timers, UI events, orchestrating tasks | Shared heap; no data races between `await` points      |
| [Workers (`zena:worker`)](/guide/workers/) | Multiple threads | CPU-bound computation, parallel builds, batch processing  | Isolated heaps; worker pools and typed message passing |

Between `await` points, synchronous Zena code runs to completion with no
preemption and no shared-memory data races. When a program needs multiple CPU
cores, it runs work in isolated workers and communicates with them through
worker pools or typed channels.

## How they integrate

Async programming and workers share the same primitives:

- **Workers are `async`-native.** Calling `pool.run(...)`, `pool.map(...)`,
  `worker.send(...)`, `worker.receive()`, or `worker.join()` returns a
  `Future<T>`, and channels and workers iterate directly with `for await`.
- **Scoped cancellation crosses thread boundaries.** Cancelling a task group
  unwinds its async tasks through `cancel` and `finally` blocks—and propagates
  cancellation into any workers started inside that group, stopping them at
  their next `await` or `checkCancellation()`.
- **Automatic cleanup.** Workers and worker pools shut down and release their
  resources automatically when leaving their enclosing scope, even on early
  return, exceptions, or cancellation.

## Next

- [Async Programming](/guide/async/) — `async`/`await`, `Future<T>`, combinators, and scoped cancellation
- [Workers](/guide/workers/) — `WorkerPool`, typed channels, `Sendable` types, and multi-core execution
