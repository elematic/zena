## verifier

### Added

- `static` clauses are verified. A `static ensures` or `static invariant` is a fault unless it is proved, and is relied on past its check once it is. A `static requires` is supposed in its function's body.

### Changed

- The verifier reads the clause checks that lowering records (`IrSources.clauses`). It found them by the shape of the lowered code before.

## cli

### Added

- `zena verify` reports `static` clauses, and exits 1 for one that is not proved.
