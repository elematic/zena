## compiler

### Added

- Top-level module getters and setters (`export? name: Type { mutating? get { ... } set(v) { ... } }`), matching class accessor syntax and purity rules.
- Writable `export var` imports and imported top-level setters (Dart-style), keeping `export let` and getter-only accessors read-only.

### Changed

- Module-level variables, destructured globals, class static fields, namespace imports, and string literal caches now initialize lazily on first read instead of through a synthesized `__start()` function, eliminating the Wasm start section and letting unused globals be dropped by reachability.
- Numeric, boolean, `null`, negated/`as`-cast numeric literals, and fieldless zero-argument `new C()` singletons are promoted directly to immutable WebAssembly constant globals.
- Exported module variables and accessors are now exported as `get:<name>` / `set:<name>` functions at the core WebAssembly boundary.
- Annotated module-level values may now cross import-cycle back edges.

## formatter

### Added

- Formatting support for top-level module accessor declarations.

## language-service

### Added

- Document symbol outline support for top-level module accessor declarations.

## wasm-web-ui

### Changed

- `readDefinitions` invokes exported `get:` element-definition getters before querying `webui_element_count()`, matching lazy-by-default module globals.
