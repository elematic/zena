## verifier

### Added

- A loop's `invariant` clause is proved by induction: that it holds when the loop is entered, and that a turn of the loop that begins with it true ends with it true. A failure says which of the two it is, with the arguments, and for a turn the loop's variables at its start.
- `ClauseResult.stage` and `turnStart`, and `Stage`, `Question` and `ClauseCheck.questions` for a caller that asks the solver itself.

### Changed

- **Breaking:** `ClauseCheck` holds a list of `questions`, each one formula, where it held `reached` and `holds`. `Translation.unknownCount` is replaced by `Translation.arguments`: a formula is exact when it mentions no other variable.
- A failure's example is called real (`ClauseResult.isExact`) when the question it answers mentions only the function's arguments. A function with an unknown elsewhere in its body no longer makes every one of its reports uncertain.

## smt

### Added

- `Terms.substitute` replaces variables of a term by terms, and `Terms.variablesIn` lists the variables a term is made of.

## cli

### Changed

- `zena verify` reports loops' `invariant` clauses as well as `ensures` clauses.
