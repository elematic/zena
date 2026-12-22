## runtime-wasmtime

### Changed

- Wasmtime 52, from 50. Its subtype checks and its collector are faster,
  which the compiler gains most from, since it runs on the same host.
- An uncaught error ends a run with
  `wasm trap: uncaught exception propagated out of component`, where it
  printed `thrown Wasm exception`.

## zenafx

### Changed

- `zfx app.wasm` opens a window on a ZenaFX application, as
  `zfx --app app.wasm` does.

### Removed

- **Breaking:** `zfx` no longer serves `wasi:webgpu` and
  `wasi-gfx:surface`, and has no `--invoke`. The `wasi-gfx-runtime` crates
  that served them hold their host to an older Wasmtime.
