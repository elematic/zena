## smt

### Added

- Arrays of bit-vectors: `Sort.array(index, element)`, and `Terms.select` and `Terms.store`. An array is a variable, a `store` into an array, or an `ifThenElse` of two arrays, and a formula reads its elements with `select`. The solver decides such formulas, and knows of an unknown array that two reads at equal indexes give equal elements.
- `SmtSolver.element(array, index)` and `Evaluation.element`, which read an element of an array term, and `Evaluation.setElement`, which gives an array variable one.
- `SmtLibWriter` writes `select` and `store`, and sets the logic `QF_ABV` for a script with an array in it.

### Changed

- `Terms.equal` and `Terms.distinct` do not take arrays, and `SmtSolver.value` and `Evaluation.value` do not take an array term.
