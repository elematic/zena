## compiler

### Added

- `zena:worker`: `await worker.join()` waits for a worker to end and
  throws if it failed. When the worker's entry threw an error, `join()`
  throws a copy of that error, with the worker's stack trace. When the
  worker trapped, could not start, or ended itself with an exit code
  that is not 0, `join()` throws a `WorkerError`, whose `outcome` says
  which. `wait()` still gives how the worker ended as a value.
- `WorkerOutcome.Threw`, for a worker whose entry threw an error.
  `Finished.message` has the error's message and stack trace.
- `MessageWriter.toBytes()` copies what a writer holds to a byte array,
  and `MessageReader.load(bytes)` reads a message from one.

### Changed

- A worker whose entry throws ends as `WorkerOutcome.Threw`. It was
  reported as `Returned`, and printed its error to standard error
  itself.
- The failure of a worker is written to the program's standard error
  only when the program dropped the worker without getting the failure
  from `wait()` or `join()`.

## runtime-wasmtime

### Added

- `zena:host/workers`: a function `fail`, with which a worker says that
  its entry threw, and the outcome `threw`, which gives its parent what
  the worker passed. `finished` has a field `error` for the bytes.
- `WorkerSeed::with_report`, for an embedder whose programs do not write
  to the process's standard error: the host writes there the failure of
  a worker that the program did not wait for.
