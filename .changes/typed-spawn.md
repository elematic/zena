## compiler

### Added

- `zena:worker`: `spawn(entry)` starts a worker at a top-level function that takes a `Receiver<In>` and a `Sender<Out>`, and gives a `Worker<In, Out>` with `send(value: In)`, `receive()`, which gives the next `Out` or nothing once the worker has ended, `close()` and `wait()`. The entry's parameters say the two types: `spawn(total)` for `total(lines: Own<Receiver<Line>>, totals: Own<Sender<i32>>)` is an `Own<Worker<Line, i32>>`.

### Changed

- `zena:worker`: the worker that `spawnWorker` gives, with byte channels, is now the class `ByteWorker`. `Worker` is the class of a worker that `spawn` started.

## runtime-wasmtime

### Changed

- `zena:host/workers`: `worker.start` takes a start message, `start(entry, message, input, output)`, and `connection` gives it to the worker with the other three. The host passes the bytes on and does not read them.
