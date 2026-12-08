## cli

### Changed

- `zena verify` says why a generic function's clause is not verified when the function's body depends on the class passed for a type parameter: "its function's body tests `value` against the class `Shape`". It gave one sentence for every function with no body.

## verifier

### Added

- `MissingClause.leftOut`: the record of the function lowering left out (`Verifier.leftOutBodies`) that a clause with no body is written in.
