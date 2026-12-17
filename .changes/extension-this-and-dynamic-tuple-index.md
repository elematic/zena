## compiler

### Added

- Boxed tuples can be indexed dynamically with an `i32` expression when their
  element types form a valid union (for example, `(f64, f64, f64)[i]` has type
  `f64` and `(Dog, Cat)[i]` has type `Dog | Cat`). Out-of-bounds indices throw
  `IndexOutOfBoundsError`. Incompatible element unions and non-`i32` indices
  report type errors during checking.

### Changed

- **Breaking:** Inside an `extension class`, `this` now has the extension
  class's own type so own getters, methods, and operators resolve directly on
  `this`. Cast `this as T` to reach the underlying `on` type.
