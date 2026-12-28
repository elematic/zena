## compiler

### Added

- `zena:worker`: `WorkerPool`, a set of workers that run calls of the
  program's top-level functions. `WorkerPool.create(parallelism())`
  starts a worker for each thread of the machine.
  `await pool.run(hashFile, path)` calls `hashFile(path)` in the first
  worker that is free and gives a copy of its result, and
  `await pool.map(paths, hashFile)` calls it once for each path and
  gives the results in the order of the paths. Both take an `async`
  function too, and then give what it resolves to. A call whose function
  throws fails with a copy of the error. A call whose worker traps fails
  with a `WorkerError`, and the pool starts another worker in its
  place. Dropping the pool stops its workers and fails the calls that
  have no answer yet.
- `zena:worker`: `parallelism()`, how many workers can run at the same
  moment on this machine.

## runtime-wasmtime

### Added

- `zena:host/workers`: `parallelism`, the number of threads the host
  can run workers on.
