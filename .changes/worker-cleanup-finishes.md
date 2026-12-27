## compiler

### Fixed

- `zena:worker`: a worker that is asked to stop ends when its entry
  function's `cancel` blocks have finished. Before, a `cancel` block
  that waited inside `shielded { }`, for a message or a send, was cut
  off at its first wait.
- `zena:worker`: an error that a worker's entry function throws while
  the worker is being stopped reaches `join()`, and the worker ends as
  `WorkerOutcome.Threw`. Before, the error was lost and the worker
  ended as `WorkerOutcome.Stopped`.
