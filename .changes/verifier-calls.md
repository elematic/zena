## verifier

### Added

- A direct call is verified against its callee's clauses. Each `requires` of the callee is asked about at the call, with the call's arguments: a call that can break an unmarked one is a fault, and a `static` one has to be proved. What the callee ensures, by an unmarked or `static` clause, is supposed after the call.
- `ClauseResult.callee` and `callSite`, and `Stage.AtCall`, for a result about a call. Its `path`, `line` and `column` are the call's.
- `translate` takes the bodies of the functions a body may call.

### Changed

- `Verifier` keeps every body it is handed and verifies when `results` or `skipped` is first read, since a callee's body can arrive after its caller's. Read them after the compile has returned.

## cli

### Added

- `zena verify` reports a callee's `requires` at each call of it, as `path:line:column: caller: the call of 'callee': 'requires (…)' …`.
