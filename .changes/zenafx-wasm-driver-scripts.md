## zenafx

### Added

- `zfx drive <app.wasm> <driver.wasm>` and `zfx screenshot --actions <driver.wasm>` execute a separate Wasm driver component speaking `zenafx:host/driver@0.1.0` against an unmodified target application component.
- Documented the `--actions` JSON format, `--dump-tree` / `/inspect` JSON schema, `zfx driver` HTTP API, and `zenafx:host/driver@0.1.0` WIT workflow in `docs/design/zenafx-driver.md`.
