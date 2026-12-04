## compiler

### Added

- In the verifier's compile (`compileForVerification`), each method without a body that has clauses, of a non-generic interface or class, is handed over as a body made only of its clauses (`WasmFunction.isClauseOnly`, with the declaration as its node): the receiver and the parameters, the `requires` checks, and a return block that no edge reaches, whose parameters are the results, with the `ensures` checks.

## verifier

### Changed

- A body made only of a declaration's clauses is kept for the calls that name the declaration, and is not verified: nothing it holds is a proof of the clauses.
