## zenafx

### Changed

- Raised the default per-store memory limit for components mounted via
  `zenafx:host/embed` from 64 MiB to 512 MiB (`DEFAULT_EMBED_MEMORY_LIMIT`) and
  added optional `ZENAFX_EMBED_MEMORY_LIMIT_MB` override support so
  compute-heavy zero-capability embedded workers (such as an embedded Zena
  compiler) have adequate Wasmtime copying-GC headroom while keeping resident
  memory low for small UI micro-apps.
