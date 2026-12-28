## compiler

### Added

- Promoted additional Wasm-compatible constant global initializers to eager Wasm
  globals without lazy getters or init flags: folded scalar arithmetic, bitwise,
  comparison, and cast expressions; immutable global and static field aliases;
  numeric enum members; constant case-class and fieldless default-constructor
  struct allocations; constant tuples, records, and small immutable arrays; and
  top-level non-generic function references (#1708).
- Made namespace import property reads (`import * as ns`) dispatch live through
  getters for exported `var`s, top-level accessors, and lazy `let`s, including
  when `ns` is destructured or passed as a record value.

## runtime-js

### Added

- Exported `wrapExports()` and updated `instantiate()` to define JS
  getter/setter properties on module exports for `get:<name>` and `set:<name>`
  core Wasm exports while preserving the raw functions.
