## compiler

### Added

- `zena:worker`: a program can run one of its top-level functions in
  another instance of itself, on another thread, and exchange byte
  messages with it over bounded channels: `spawnWorker(echo)`,
  `startWorker` and `byteChannel`. For programs that `zena run`,
  `zena test` or `zena-run` runs.
- A program that can start a worker exports `zena-worker`, an async
  function that the host calls in each worker.

## runtime-wasmtime

### Added

- The `zena:host/channels` and `zena:host/workers` interfaces, which
  `zena:worker` is built on. An embedder lets a program start workers by
  giving its store a `WorkerSeed` (`ComponentState::with_worker_seed`).

## zena-run

### Added

- A program can start workers of itself (`zena:worker`).
