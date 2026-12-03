## verifier

### Added

- Fields of objects. A clause may be about an `i32`, `i64` or reference field: a write is seen by a later read through the same reference, and through another reference when the two may be one object. A call forgets the mutable fields and keeps the immutable ones, and what the callee ensures of a field is known after the call. A loop forgets the fields it may write, and an invariant about a field is proved by induction.
- `===` and `!==` of references, and tests for `null`, in a clause and in the code it is about.

### Changed

- A report of a clause that is not proved for want of knowing something names what a field holds when the function is called among the things not known.

## cli

### Added

- `zena verify` proves clauses about the fields of objects.
