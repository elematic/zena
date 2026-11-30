## runtime-wasmtime

### Added

- `zena:host/wasm`: interactive `session` resource (`from-path`, `from-bytes`,
  streaming `stdout` and `stderr`, writable `write-stdin`/`close-stdin`,
  virtual `zena:host/terminal` sizing and `raw-mode-events`, and `stop()`
  cancellation for both CPU loops and parked async calls).

## compiler

### Added

- `zena:wasm`: `Session`, `SpawnOptions`, `SessionOutcome`, `SessionResult`,
  `TerminalSize`, `spawnModule`, and `spawnModuleBytes`.
