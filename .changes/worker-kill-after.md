## compiler

### Added

- `zena:worker`: the option `killAfter` of `spawn`, `spawnWorker` and
  `startWorker`, as in `spawn(search, {killAfter: seconds(1)})`. The
  host ends such a worker by force when it is still running that long
  after it was asked to stop, so a worker that neither awaits nor calls
  `checkCancellation()` can be ended. None of the worker's code runs
  after that, it ends as `WorkerOutcome.Killed`, and `join()` returns
  for it. A worker started with the option runs code that tests a
  counter in every loop, which is slower. `canKillWorkers()` says
  whether the host can do this, and starting a worker with `killAfter`
  on a host that cannot throws a `WorkerError`.

### Changed

- **Breaking:** `zena:worker`: the second parameter of `spawn` and
  `spawnWorker` is an options record, `{capacity?, killAfter?}`. The
  capacity of the worker's channels was that parameter before:
  `spawn(entry, 4)` is now `spawn(entry, {capacity: 4})`.

## runtime-wasmtime

### Added

- `zena:host/workers`: `start` takes `kill-after`, a time after which
  the host ends a worker that was asked to stop and has not; the
  outcome `killed`; and `can-kill`. A worker started with `kill-after`
  runs on the engine with epoch interruption, for which the host
  compiles the program a second time when the first such worker
  starts.
- `WorkerSeed::with_program`, which tells the runtime where the program
  is, so that it can compile it for workers started with `kill-after`.

### Changed

- **Breaking:** `zena:host/workers`: `start` has a fifth parameter,
  `kill-after: option<u64>`.
