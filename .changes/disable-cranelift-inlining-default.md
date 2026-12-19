## runtime-wasmtime

### Fixed

- Disabled Wasmtime's Cranelift module-level inliner (`Inlining::No`) by
  default in `engine::config`, with `ZENA_CRANELIFT_INLINING=1` available as
  an opt-in switch. This eliminates the ~9 GiB peak RSS spike during `.cwasm`
  precompilation of `zena.wasm` (reducing peak RSS to ~490 MiB and compile
  time from ~5 s to ~1 s) caused by Wasmtime's inlining pipeline holding one
  `CompilerContext` and CLIF IR per function in memory simultaneously.
