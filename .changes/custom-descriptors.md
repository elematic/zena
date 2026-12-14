## compiler

### Added

- Experimental `--custom-descriptors` flag (`ZENA_CUSTOM_DESCRIPTORS=1`) for
  core Wasm targets (`core`, `js`, `zena-js`) that lowers surviving class
  `<vtable>` fields into WebAssembly Custom Descriptors
  (`(descriptor ...)` / `(describes ...)`, `struct.new_desc`, `ref.get_desc`).

## cli

### Added

- `--custom-descriptors` flag on `zena build` for core Wasm targets.
