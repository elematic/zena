## verifier

### Added

- A module `let` given an integer or boolean literal is known by the literal: `ensures (result == 10)` is proved for `return limit;` after `let limit = 10;`, also after a call that may write anything.

## compiler

### Added

- `WasmGlobal.isLetBinding` marks a module `let`, and `constantOf` in `codegen/verification` gives the value such a global holds for the whole of a run when its initializer is a literal.
