## cli

### Changed

- `zena verify <paths>` compiles the named files together and verifies every function and class member written in them, called or not. It verified only what each file's exports reach.
- A clause of a function with no body in that compile (a generic function, a method of a mixin nothing applies, an interface's constructor) is reported as not verified. A `static` one is a fault.

## verifier

### Added

- `clausesWithoutBody` lists the `ensures` and `invariant` clauses of a set of files that were in no body handed to a `Verifier`, and `Verifier.clausesSeen` is what it reads.
