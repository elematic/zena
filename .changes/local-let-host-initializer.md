## compiler

### Changed

- **Breaking:** Code that runs in a worker may read a library `let` or
  an immutable `static` field whose initializer calls a host function,
  itself or in a function it calls, only when the declaration is
  `local`. Each instance initializes such a constant for itself, so
  `let started = now()` has another value in each worker. The error
  names the host function and the calls that lead to it. Creating an
  `Error` and the string operations of a JavaScript host do not count
  as host calls.
