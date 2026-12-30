## compiler

### Fixed

- An `if`, `match`, `try` or `??` expression whose value becomes an interface
  value no longer traps with a cast failure, or on `null` in one of its arms.
- `a ?? b` compiles where the use wraps a function or converts a tuple.
