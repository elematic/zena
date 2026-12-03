## cli

### Added

- `zena verify` with no paths verifies the package it is run in. The compile starts from the package's public API, and the report covers the package's own files. A function nothing public reaches is not compiled, and its clauses are no fault. The last line says that the proofs are of the package compiled on its own, and do not yet cover a subclass or a type argument a client supplies.

## verifier

### Changed

- **Breaking:** `clausesWithoutBody` returns `MissingClause` values, each with whether its function has a body only where something uses it (`waitsForUse`), in place of the clauses alone.
