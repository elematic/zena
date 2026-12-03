## zenafx

### Added

- `zfx screenshot` renders a ZenaFX component headlessly to PNG, with optional scripted actions, render-tree JSON dumps, and `--perf` frame timing output.
- `zfx driver` serves a local HTTP+JSON control server for driving compiled ZenaFX components, querying placed nodes, capturing scene snapshots and PNGs, and reading frame metrics.
- `zfx --test` links the test-only `zenafx:host/driver@0.1.0` interface in-process so Zena `zena:test` suites can mount views directly via `TestHost` in `zenafx-ui`.
- `--inspect` and `Ctrl/Cmd+Shift+I` toggle a console DevTools mode that highlights a node's box model on hover and prints its metrics and resolved style to the terminal on click; `--perf` logs per-frame stage timings.
