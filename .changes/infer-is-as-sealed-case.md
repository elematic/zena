## compiler

### Added

- `is` and `as` now infer type arguments for bare generic classes (such as
  `result is Ok`, `result as Ok`, and `opt is Some`) from the scrutinee's
  static type, matching class pattern inference.
