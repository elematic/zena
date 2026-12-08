## verifier

### Added

- The verifier knows what `new FixedArray<T>(length, value)` makes: a new array of that length that holds the value at every index, until an element is assigned. `ensures (result == 7)` is proved for `return values[i];` after `let values = new FixedArray<i32>(n, 7);`, for an index known to be in bounds.

## cli

### Changed

- `zena verify` proves clauses about an array made with `new FixedArray<T>(length, value)`.
