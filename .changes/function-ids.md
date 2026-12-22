## compiler

### Added

- Added function ids, in the new library `zena:worker`: a number that
  names a top-level function in every instance of a program. The name
  of a top-level function, written as the argument for a parameter of
  type `FunctionId<F>`, becomes the function's id, and `functionId(f)`
  gives the same id for a variable to hold. `functionOf` gives the
  function back. `FunctionId<F>` is an opaque type over `i32`.
