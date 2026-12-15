## verifier

### Changed

- `zena verify` prints the result about a cast to a refinement type at the cast. It printed the result at the type's `where` clause, so two casts in one function gave the same line twice.

### Fixed

- The values that break a clause no longer list `self` after a cast to a refinement type or a test for one. `self` belongs to the type's `where` clause and is no variable of the function.
