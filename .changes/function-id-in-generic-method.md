## compiler

### Fixed

- `functionId<F>(f)` of `zena:worker` in a generic method. The compiler
  failed with "functionId of a function without a number" where the
  method was called.
