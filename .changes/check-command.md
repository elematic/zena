## cli

### Added

- `zena check [paths...]` type-checks Zena files or directories without emitting WebAssembly, or checks the current package when given no paths. Diagnostics print to stderr and the command exits 1 on error, 0 silently on success (`--verbose` prints what was checked). Supports `--target` and `--time`.

## compiler

### Added

- `CompileSession.checkLibraries` and `CompileSession.checkPackage` type-check libraries or a package without lowering or emitting WebAssembly.
