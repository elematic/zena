# zenafx-devtools

Live WebAssembly DevTools inspector component for `zenafx` (`out/devtools.wasm`), implementing the `zenafx:devtools/devtools` world over `zenafx:host/devtools@0.1.0` and `zenafx-ui`.

## Panels & Controls

- **Toolbar**: Element Picker (`Pick`), Alt spacing measurement overlay (`Alt`), viewport/node PNG screenshots (`Shot`, `Node`), snapshot refresh, and dock mode switcher (`Right`, `Bottom`, `Window`).
- **Elements & Styles**: Filterable hierarchical scene tree (`#id`, `kind`, `"text"`, `role`, `focused`/`hovered`/`spilled` badges, host selection/hover sync) paired with the Box Model diagram, matched stylesheet rules, inline declarations, resolved properties, and active flags/numbers.
- **Performance**: Per-stage frame timings (`guest`, `style`, `layout`, `display-list`, `raster`, `present`, `total`) and render/signal counters.
- **Accessibility**: Selected node ARIA `role`, `name`, `description`, `states`, value range, `Focus Node` action, and clickable accessibility parent/child links.

## Commands

- Build host artifact (`packages/zenafx/out/devtools.wasm`): `./target/release/zena run ./packages/zenafx:build:devtools`
- Build standalone package artifact: `./target/release/zena run ./packages/zenafx-devtools:build`
- Run `TestHost` UI tests: `./target/release/zena run ./packages/zenafx-devtools:test:ui`
- Run package build and tests: `./target/release/zena run ./packages/zenafx-devtools:test`
