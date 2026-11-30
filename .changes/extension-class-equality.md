## compiler

### Fixed

- Comparing values of an `extension class` without `operator ==` using `==` or
  `!=` now uses the underlying `on` type's equality instead of crashing on
  primitives and `v128` or falling back to reference identity on `String`,
  classes, records, tuples, and interfaces (#252).
- Comparing an `extension class` over a value primitive to `null` now reports
  a type error during checking.
