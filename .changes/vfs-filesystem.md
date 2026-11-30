## compiler

### Added

- `zena:fs`: `Path`-typed `Filesystem` interface, `HostFilesystem`
  (`defaultFilesystem`) wrapping WASI 0.3 preopens, and an in-memory
  `VirtualFilesystem` (with optional WASI preopen emulation) for tests and
  virtualized environments.
- `zena:path`: `hasTrailingSlash` and `isDescendant` path utilities (with
  `Path.hasTrailingSlash` and `Path.isDescendantOf`).

### Changed

- `zena:fs`: replaced `FsErrorCode` and numeric `FsError.errno` with a sealed
  `FsError` hierarchy (`NotFoundError`, `AlreadyExistsError`,
  `NotDirectoryError`, `IsDirectoryError`, `NotEmptyError`, etc.), and typed
  `GlobOptions.cwd` as `Path`.
