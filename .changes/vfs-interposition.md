## runtime-wasmtime

### Added

- `zena:wasm/vfs@0.1.0` host bridge and WASI 0.3 filesystem adapter
  (`packages/runtime-wasmtime/src/vfs.rs`) allowing a component to mount its
  `Filesystem` as WASI 0.3 preopened directories for child components, combine
  virtual and host preopens, and propagate virtual filesystems into nested
  child runs (including loading `.wasm` binaries from the VFS).

## compiler

### Added

- `zena:wasm`: `MountedFilesystem`, `VfsHandle`, `VfsMount`, and `fs` /
  `fsMounts` / `mountedFs` options on `RunOptions` and `SpawnOptions`.
