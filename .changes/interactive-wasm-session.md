## runtime-wasmtime

### Added

- `zena:wasm@0.1.0` WIT package with `zena:wasm/types`, `zena:wasm/run`
  (`from-path`, `from-bytes`, `wait`, `precompile`), and
  `zena:wasm/run-interactive` (`session` with `from-path`, `from-bytes`,
  streaming `stdout` and `stderr`, writable `write-stdin`/`close-stdin`,
  virtual `zena:host/terminal` sizing and `raw-mode-events`, and `stop()`
  cancellation for both CPU loops and parked async calls).

## compiler

### Added

- Support for resolving `zena:wasm/*` WIT interfaces from `host-wit/` and
  making `zena:wasm` available on both `component` and `zena-component`.
- `zena:wasm`: `startModuleBytes`, `runModuleBytes`, `Session`,
  `SpawnOptions`, `SessionOutcome`, `SessionResult`, `TerminalSize`,
  `spawnModule`, and `spawnModuleBytes`.
