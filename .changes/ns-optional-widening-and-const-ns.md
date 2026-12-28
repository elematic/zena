## compiler

### Added

- Supported widening live namespace imports (`import * as ns`) to record types
  with optional fields by generating constant `$present` bitmask getters and
  zero-placeholder getters in forwarding vtables (`getForwardDispatch`).
- Promoted namespace imports whose non-live fields are top-level functions or
  immutable Wasm-const globals directly to immutable Wasm-const fat-pointer
  globals, eliminating their lazy getters and init flags.
