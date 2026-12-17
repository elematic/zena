## wit-parser

### Added

- Support for WIT `get()` and `set()` property accessors on interfaces,
  resources, and worlds, including `[get]`/`[set]` binary encoding with
  getters ordered before setters.
- Support for `@external-id("...")` attributes and aliased world interface
  imports (`import alias: path;`), encoded with `0x02` `nameattributes`
  (`implements` and `external-id`).
- Support for resource constructors with explicit return types (such as
  `constructor() -> result<T, error>`).
- Support for world-level type and resource definitions (`resource`, `record`,
  `enum`, `flags`, `variant`, and `type` aliases) encoded as component-level
  imports.
- Support for world-level `use` statements, `export resource` declarations
  (required by the `wasm:js/callbacks` Web Preview 2 convention), `wasm:js/cast`
  interface encoding, and transitive member pruning for `wasm:js/*` interfaces.

## compiler

### Added

- WIT module synthesis and component emission for world-level function and
  resource imports (imported via the world's `ns:pkg/world` specifier),
  world-level `use` and `export resource` declarations, `get()`/`set()`
  accessors, renaming `use` statements, `@external-id` on world exports, and
  `wasm:js/*` `resource class` synthesis.
- Avoid rooting the async WASI driver for synchronous component export wrappers.

## language-service

### Added

- Dynamic open `.wit` document tracking and multi-file WIT resolution.

## playground

### Added

- `component`, `world-name`, and `opt-level` compilation support in the
  playground compiler worker and `<zena-example-playground>`, powering the
  `/demos/components-web/` WebAssembly Components playground and examples under
  `examples/web-components/`.
