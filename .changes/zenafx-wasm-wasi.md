## runtime-wasmtime

### Added

- `ComponentData`, `add_wasm_to_linker`, `add_stack_trace_to_linker`, and
  `add_fs_read_to_linker` helpers in `zena_runtime::component` so embedders with
  their own store data (such as `zenafx`) can link `zena:wasm/*`,
  `zena:host/wasm`, `zena:host/stack-trace`, and the 256 KiB WASI filesystem
  stream reader against an embedded `ComponentState`.

## zenafx

### Added

- Capability-gated WASI 0.3 (`cli`, `clocks`, `filesystem`, `random`) and
  `zena:wasm` / `zena:host/{wasm,stack-trace}` linking in `zfx`, with
  `Capabilities` on `GuestScene` and `--allow-wasm` (alias `--allow-spawn`) and
  repeatable `--dir <HOST[::GUEST]>` flags on the `zfx` CLI. Ordinary ZenaFX
  apps remain sandboxed by default.
