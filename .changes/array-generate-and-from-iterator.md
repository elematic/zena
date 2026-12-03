## compiler

### Added

- `FixedArray.generate(length, f)`, `GrowableArray.generate(length, f)`, and
  `new Array.generate(length, f)` factories for building arrays from an index
  callback without aliasing a single fill value or requiring default/null fills.
- `Array.from`, `FixedArray.from`, and `GrowableArray.from` now accept
  `Iterator<T>` (including `gen` functions) in addition to `Iterable<T>`.

### Fixed

- Infer unannotated closure parameter types from contextual constructor
  signatures during generic class and interface `new` type-argument inference
  (e.g. `new Array.generate(3, (i) => i * 2)`).
