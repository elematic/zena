## compiler

### Added

- Added `Array.filterMap(f)` on `Array<T>`, `ImmutableArray<T>`, `FixedArray<T>`,
  and `GrowableArray<T>` to map and filter elements in a single pass using
  `inline (true, U) | inline (false, _)` results.

### Fixed

- Infer generic type arguments through `InlineTupleType` in `inferTypeArg`,
  preserve resolved contextual inline return types on expression-body arrows,
  and support multi-value inline returns in closure adaptation and reachability.
