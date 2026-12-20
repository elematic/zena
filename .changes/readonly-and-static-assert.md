## compiler

### Added

- Intermediate assertion statements: `assert (c);`, `debug assert (c);`, and `static assert (c);` (with contextual keyword disambiguation preserving `assert` as an identifier, member name, and 0- or multi-argument call). Unmarked `assert` checks at run time (throwing `ContractError`) and narrows types for subsequent code; `debug assert` checks in test/debug builds only; `static assert` requires a read-only condition, emits no run-time check, and records a `static` clause in verification compiles.
- `ValueAnalysis` accepts proved clause IDs (`provedClauses`) so proved `static assert` (and proved `debug assert`) conditions are assumed as facts for subsequent code alongside checked `assert` statements.

### Changed

- Cross-package purity checking in `PurityAnalysis` now requires public functions and methods in other packages called from `static` clauses, `old(...)`, or `readonly` bodies to declare `readonly` in their signature rather than peeking into dependency bodies (preserving intra-package body inference and built-in read-only rules for non-`mutating` getters, `operator ==`, `hashCode`, `@intrinsic` declarations, and `String`/primitive methods).
- Marked pure public functions in `zena:math` and `slice` on `FixedArray`, `GrowableArray`, and `ImmutableArray` as `readonly`.

## formatter

### Added

- Formatting support for `assert (c);`, `debug assert (c);`, and `static assert (c);` statements.

## verifier

### Added

- Verification support for `assert (c);`, `debug assert (c);`, and `static assert (c);` statements: `static assert` proves its condition at that point and assumes it afterward (splitting multi-step obligations such as `midpoint`).
- `Verifier.provedClauseIds()` exposes proved clause node IDs for bridging proved `static assert` facts into `ValueAnalysis`.
