## compiler

### Changed

- **Breaking:** `return` with a value in a function or method that returns
  `void` is an error. The value was dropped without a message: an owned
  resource was never released, and `return save();` in an `async` function of
  type `Future<void>` did not wait for the future or see it fail.
