## compiler

### Fixed

- `LibraryLoader` now bounds concurrent `CompilerHost.readFile` calls (default
  16 in-flight reads, queuing additional prefetches while preserving
  deterministic source-order parsing and node IDs) so large import fan-outs and
  cache refreshes do not exhaust file descriptors (`EMFILE`) on macOS.
- `LibraryLoader` now drains in-flight reads and retries once on transient
  descriptor or I/O errors (`EMFILE`, `ENFILE`, `I/O error`), propagating
  persistent I/O failures instead of silently treating them as missing modules.
