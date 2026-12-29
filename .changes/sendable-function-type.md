## compiler

### Added

- `sendable (item: String) => i32`, the type of a function that can run
  in another instance of the program. A closure written where the type
  is expected, a closure with `sendable` before it
  (`sendable () => total + 1`) and the name of a top-level function get
  the type. Every variable such a closure captures has to be a `let` of
  a `Sendable` type, and the function may not read or assign a module
  variable that can change unless the variable is `local`. A `sendable`
  function is also a value of the ordinary function type; an ordinary
  function value never becomes `sendable`. `zena:worker` still takes
  `SendableFunction<F>`.

## formatter

### Added

- `sendable` before a function type and before an arrow function.
