## compiler

### Added

- Promoted constant `if`/`else` expressions, simple parameter-property and
  initializer-list class constructors (`new(this.x, this.y)` and
  `new(x: i32) : x = x, y = 10;`), and `zena-js` string literals to eager Wasm
  globals.
- Initialized `zena-js` imported string wrapper globals as immutable
  `(ref $String)` `struct.new` globals instead of lazily initializing them at
  every string literal site.

### Changed

- Removed dead `__start` global-initialization lowering helpers from
  `ir/lowering.zena` and updated stale `__start` design doc notes.
