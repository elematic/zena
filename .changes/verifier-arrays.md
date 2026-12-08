## verifier

### Added

- The verifier knows the lengths and elements of `FixedArray` and `ImmutableArray`, for elements that are `i32`, `i64` or references. An element holds what was last assigned to it, a length never changes, an array literal holds the values written, and an `ImmutableArray`'s elements are kept across any call. A call or a loop forgets the elements of the array types it may write. After an element is read or assigned the index is known to be in bounds.

## cli

### Changed

- `zena verify` proves clauses about arrays' lengths and elements.
