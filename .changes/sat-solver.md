## sat

### Added

- The package: a conflict-driven clause-learning SAT solver (`Solver`,
  `Literal`, `Answer`) whose search matches MiniSat 2.2's, a DIMACS CNF
  reader and writer (`parseDimacs`, `parseDimacsBytes`, `toDimacs`), and
  `Formula`, which checks a satisfying assignment against the clauses as
  given.
- Solving under assumptions, with the assumptions that failed
  (`Solver.failedAssumptions`), and a conflict budget after which `solve`
  answers `Answer.Unknown`.
- `Proof`, the log of learned and deleted clauses a solver writes, in the
  DRAT format (`toDrat`, `parseDrat`), and `ProofChecker`, which replays
  one to confirm an "unsatisfiable" answer.
- `Solver.simplify`, which removes the clauses that known literals
  satisfy.
