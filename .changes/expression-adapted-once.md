## compiler

### Fixed

- An `if`, `match` or `try` expression whose value becomes an interface value
  no longer traps with a cast failure, or on `null` in one of its arms.
