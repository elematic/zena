## compiler

### Added

- `zena:worker`: a worker that computes in a loop without awaiting
  stops at its next `checkCancellation()`. Before, `worker.stop()`,
  dropping the worker and cancelling its spawner's task group reached a
  worker only at an `await`. In a worker each `checkCancellation()`
  calls the host to learn whether a stop was requested, which costs far
  more than the boolean check it is outside a worker.
- `zena:async`: `pollAtCancellationCheck(poll)` registers a function
  that `checkCancellation()` calls before it reads the current scope,
  for a library that learns of a request to cancel from outside the
  program. A program has one such function.

## runtime-wasmtime

### Added

- `zena:host/workers`: `stop-requested`, with which a worker asks
  whether its parent has asked it to stop, without waiting as `stopped`
  does.
