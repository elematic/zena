## compiler

### Fixed

- `for (let _ in xs)`, a loop that binds no variable, no longer fails to
  compile with `zir unsupported: for-in pattern`.
