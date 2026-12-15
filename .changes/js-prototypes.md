## compiler

### Added

- Experimental `--js-prototypes` flag (`ZENA_JS_PROTOTYPES=1`) for `--target js`
  and `--target zena-js` (implies `--custom-descriptors`). Roots entry-module
  `export class` declarations, pins their descriptors and public fields from
  dead-field elimination, synthesizes public-field getters/setters and `String`
  boundary adapters, and wires `wasm:js-prototypes` (`configureAll`) from the
  module start function.

## cli

### Added

- `--js-prototypes` flag on `zena build` for JS targets.

## runtime-js

### Added

- `jsPrototypes` option on `instantiate()` enabling the `js-prototypes` builtin,
  default `protos` `Proxy` factory, `env.constructors`, and exposing configured
  class constructors on `instance.exports`.
