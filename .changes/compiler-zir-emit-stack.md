## compiler

### Fixed

- Converted `ZirFunctionEmitter` structured control-flow emission (`#doTree`,
  `#loopWithExits`, `#nodeWithin`, `#wrapMerges`, `#emitTerminator`,
  `#doBranch`) from O(N) recursion to an explicit LIFO continuation stack so
  emitting functions and module initializers with hundreds of sequential merge
  blocks uses O(1) WebAssembly call stack instead of overflowing Wasmtime's
  call stack on large programs and `aarch64` hosts.

## cli

### Fixed

- Raised Wasmtime stack limits in `zena-runtime` (`DEFAULT_MAX_WASM_STACK` to
  4 MiB, `DEFAULT_ASYNC_STACK_SIZE` to 8 MiB, and spawned child component and
  extension worker thread stacks to 8 MiB) so deep recursive passes do not
  exhaust Wasmtime's default 512 KiB stack on Apple Silicon (`aarch64`).
