## verifier

### Added

- The package: a first static verifier. `Verifier` takes the ZIR the
  compiler lowers for each function, and for every `ensures` clause
  reports that it is proved, or the arguments that break it. It knows
  `i32` and `i64` arithmetic, comparisons, branches and early returns,
  and assumes a function's unmarked `requires` clauses. What a loop
  leaves in its variables and what a call returns are unknown to it.

## compiler

### Added

- The libraries `codegen/ir/ir`, `codegen/ir/printer`,
  `codegen/verification`, `codegen/wasm` and `codegen/wasm-module` are
  exported, for the verifier.
