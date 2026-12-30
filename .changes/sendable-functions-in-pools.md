## compiler

### Changed

- **Breaking:** `zena:worker`: `run` and `map` of a `WorkerPool` take a
  function of a `sendable` type, `sendable () => R` and
  `sendable (item: A) => R`. A closure or a top-level function's name
  written as the argument is sent as before. A function can now also be
  made earlier and passed later: `let work = sendable () => hashFile(path);`
  and then `pool.run(work)`. The values a closure captured are copied
  when the pool hands the call to a worker.
- A value of a `sendable` function type records that it is one. In a
  generic function, `value is T` with a `sendable` type for `T` is
  false for a function of an ordinary type.

### Removed

- **Breaking:** `zena:worker`: `SendableFunction<F>`, its `writeTo`
  method, and `readSendableFunction<F>`. A parameter that takes a
  function to send has a `sendable` function type instead. Only
  `run` and `map` send a function.
