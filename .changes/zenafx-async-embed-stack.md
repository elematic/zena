## zenafx

### Fixed

- `zenafx:host/embed` `mount-bytes` and `mount-cached` now validate inputs
  synchronously and move SHA-256 caching, Cranelift compilation / `.cwasm`
  deserialization, instantiation, and startup onto the embedded child's own
  worker thread so mounting large components (such as `compiler.wasm`) no longer
  freezes the parent app's UI event loop. Compile and load errors surface
  through `embedded-app.wait()` (`exit-kind::trapped`) and stderr logging.
- `embedded-app.close()` now signals cancellation and detaches the worker handle
  instead of synchronously calling `join()` on the caller component's store
  thread.
- Raised ZenaFX Wasmtime stack limits (`max_wasm_stack` to 4 MiB,
  `async_stack_size` to 8 MiB, and component worker OS thread stack size to
  8 MiB) so deep recursive calls inside embedded components (such as Zena
  compiler passes on Apple Silicon `aarch64`) do not overflow Wasmtime's default
  512 KiB Wasm stack.
