## compiler

### Changed

- **Breaking:** A bare `return f()` (or expression body `=> f()`) in an `async`
  function returning `Future<T>` now checks strictly against `T` and reports a
  type error for `Future<T>`, rather than passing the checker and bailing in
  lowering. Write `return await f()` to wait in the current frame or
  `tail return f()` to forward in tail position.
