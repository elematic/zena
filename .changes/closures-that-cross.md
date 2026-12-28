## compiler

### Added

- `zena:worker`: `SendableFunction<F>`, the type of a parameter that
  takes a function to run in another instance of the program. A closure
  written as the argument for such a parameter is sent with copies of
  the values it captured, and the name of a top-level function is sent
  as the function. Every captured variable has to be a `let` of a
  `Sendable` type. A closure that uses `this`, one that captures an
  `Own` value, and one written in a generic function or class are
  errors for now. `SendableFunction.writeTo(message)` writes the
  function to a `MessageWriter`, and `readSendableFunction<F>(message)`
  reads it back as an `F` in the instance that receives the message.

### Fixed

- `functionId(f)`, and `f` passed for a `FunctionId` parameter, is an
  error when `f` is a `let` inside a function that holds an arrow
  function. The compiler used to crash on it.
