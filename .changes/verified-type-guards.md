## compiler

### Added

- Verified type guards via `ensures` and `spec ensures` postconditions on
  `boolean`-returning functions and methods (one-way `!result || P`, inverse
  `result || P`, and bidirectional `result == P` / `result != P`), supporting
  `is` type narrowing, union subtraction, `this` receivers, immutable member
  paths, cross-module `distinct`/`opaque` guards, and predicate-fact expansion
  for cast-free structural `where` refinements. `debug ensures` clauses are
  excluded from narrowing.

### Changed

- `isAbsolute(path)` in `zena:path` now declares
  `spec ensures (result == (path is AbsolutePathString))` so `if (isAbsolute(p))`
  narrows `p` to `AbsolutePathString` on the true branch and supplies
  `RelativePathString` on the false branch without casts.

## verifier

### Added

- Canonicalized string literal references (`IrBody.stringConstants`) across
  bodies and callee views, and tracked packed mutable arrays (`ByteArray`) in
  the verifier heap so pure string predicates (`startsWith`, `endsWith`,
  `contains`) prove verified type guard postconditions such as
  `spec ensures (result == (path is AbsolutePathString))`.
