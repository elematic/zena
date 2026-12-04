## verifier

### Added

- A record's fields are known: one is what the record was made with, two reads of it are one value whatever was called in between, and a `requires` clause says what a record the function was handed holds. `ensures (result == n + 2)` is proved for `let entry = {amount: n, count: 2}; return entry.amount + entry.count;`.
- A call through an interface of a method declared `readonly`, or of a getter that is not `mutating`, forgets nothing: every field is what it was after the call. Any other call through an interface still may write any field.
- A report names a record's field the failure read, as it does a class's: `entry.amount = -2147483647`.
