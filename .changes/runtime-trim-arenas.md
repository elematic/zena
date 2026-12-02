## runtime-wasmtime

### Fixed

- Trim glibc malloc arenas on Linux after Cranelift compilation and after nested component or core-module stores drop, returning freed memory to the OS instead of retaining gigabytes of RSS until process exit.
