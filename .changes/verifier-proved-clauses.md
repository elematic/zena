## verifier

### Added

- A clause the program does not check, such as a `debug` invariant, is relied on past its check once it is proved. The postcondition after a loop with a proved `debug` invariant can now be proved from it.
- `ClauseCheck.established`: the boolean that makes the formulas past a check suppose the clause.

## cli

### Changed

- The last line of `zena verify` counts the clauses that are neither faults nor proved as "not proved". It called them "checked when the program runs", which is not so for a `debug` clause in a release build.
