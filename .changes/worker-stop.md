## compiler

### Added

- `zena:worker`: `worker.stop()` asks a worker to stop. It cancels the
  worker's entry function at the `await` it is waiting at, or at the
  next one it reaches, as `TaskGroup.cancel()` cancels a member of a
  group: its `try … cancel { }` and `finally` blocks run, and a
  `shielded { }` block finishes first. `stop()` returns at once, and
  `await worker.join()` waits for the worker to have ended.
- `WorkerOutcome.Stopped`, for a worker that ended because it was asked
  to stop. `join()` returns for it without throwing.

### Changed

- Dropping a worker asks it to stop, as `stop()` does. Before, a
  dropped worker ran on until its entry function returned. A program
  that wants a worker to finish its work closes the worker's input and
  awaits `join()` before it drops the worker.

## runtime-wasmtime

### Added

- `zena:host/workers`: a method `stop` on the `worker` resource, and two
  functions for a worker: `stopped`, an async function that returns once
  the worker's parent has asked it to stop, and `cancelled`, with which
  the worker says that its entry function ended for that reason. The
  parent then gets the outcome `stopped`.

### Changed

- Dropping a `worker` resource asks the worker to stop, as `stop` does.
