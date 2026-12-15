# JS Prototypes Demo (`--js-prototypes`)

Demonstrates exposing Zena `export class` declarations directly as JavaScript
classes using WebAssembly Custom Descriptors and `wasm:js-prototypes`
(`configureAll`).

## Build and Run

Requires Node.js 26+ (V8 14.6+):

```bash
./target/release/zena -O 2 build -t zena-js --js-prototypes \
  examples/js-prototypes/shapes.zena -o examples/js-prototypes/shapes.wasm

node --experimental-wasm-custom-descriptors --experimental-wasm-js-interop \
  examples/js-prototypes/demo.mjs
```

## What It Exercises

- `Point`: case class with synthesized public field getters (`p.x`, `p.y`),
  instance method (`p.distanceTo(origin)`), static factory (`Point.origin()`),
  and zero-copy JS `String` return (`p.describe()`).
- `Counter`: private field (`#count`), explicit getter/setter (`counter.value`),
  and mutating methods (`increment`, `add`).
- `Shape` / `Circle` / `Rectangle`: prototype inheritance (`circle instanceof Shape`),
  virtual method overrides (`area()`, `summary()`), synthesized mutable field
  setter (`circle.radius = 10.0`), and passing a JS string directly into a
  Zena constructor (`new Shape('Triangle')`).
