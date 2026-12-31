# WebAssembly Components for the Web (Firefox Nightly)

Demonstrates compiling Zena directly to WebAssembly components that run in the
browser against Firefox Nightly's native Component Model JS-API prototype.

## Prerequisites

- **Firefox Nightly** with `javascript.options.wasm_components` set to `true`
  in `about:config`.
- For the no-JS `<script type="module" src="....wasm">` demos, also set
  `javascript.options.experimental.wasm_esm_integration` to `true`.
- Built Zena CLI (`./target/release/zena`, via `cargo build --release -p zena`
  and `./target/release/zena build ./packages/cli:build`).

## Structure

- **`web.wit`** — Shared Web Platform WIT interfaces (`package wasm:js`:
  `global`, `globals`, `callbacks`, `cast`, `console`), registered as the
  `wasm` WIT dependency in `zena-package.json`.
- Each demo directory contains its own `world.wit` declaring only the
  interfaces and exports that component needs; the compiler prunes unused
  resources and methods from emitted components.

## Demos

- **`hello-js/`** — Imports a world-level `log: func(msg: string)` and exports
  `run: func()`, instantiated via `WebAssembly.Component` in `main.js`.
- **`hello-dom-native/`** — Appends `<h1 class="hello from-zena">Hello from Zena!</h1>`
  to `document.body` using `web.wit` directly against `globalThis` via
  `new WebAssembly.Component(bytes, { builtins: ['js/global'] })` with no JS
  DOM shims.
- **`hello-dom-zero-js/`** — Same DOM update loaded directly via
  `<script type="module" src="./hello-dom-zero-js.wasm">` with no JavaScript.
- **`zero-js/`** — Interactive counter and todo list loaded directly via
  `<script type="module" src="./zero-js.wasm">` with no JavaScript, using
  `wasm:js/global`, `wasm:js/callbacks`, and `wasm:js/init`.
- **`templates/`** — Simplified lit-html-style tagged templates (`html\`...\``)
in pure Zena using `<template>`, `innerHTML`, `document.importNode()`,
`TreeWalker`, and `wasm:js/cast` with no JavaScript.

## Build

From `examples/web-components/`:

```bash
# 1. Hello World (hello-js)
../../target/release/zena -O 2 build -t component \
  --wit hello-js/world.wit \
  hello-js/hello-js.zena \
  -o hello-js/hello-js.wasm

# 2. Hello DOM (JS instantiation, no DOM shims)
../../target/release/zena -O 2 build -t component \
  --wit hello-dom-native/world.wit \
  hello-dom-native/hello-dom-native.zena \
  -o hello-dom-native/hello-dom-native.wasm

# 3. Hello DOM (No JS)
../../target/release/zena -O 2 build -t component \
  --wit hello-dom-zero-js/world.wit \
  hello-dom-zero-js/hello-dom-zero-js.zena \
  -o hello-dom-zero-js/hello-dom-zero-js.wasm

# 4. Simple App (No JS)
../../target/release/zena -O 2 build -t component \
  --wit zero-js/world.wit \
  zero-js/zero-js.zena \
  -o zero-js/zero-js.wasm

# 5. Templates (No JS)
../../target/release/zena -O 2 build -t component \
  --wit templates/world.wit \
  templates/templates.zena \
  -o templates/templates.wasm
```

Validate any of the emitted components with `wasm-tools`:

```bash
wasm-tools validate --features all hello-js/hello-js.wasm
wasm-tools validate --features all hello-dom-native/hello-dom-native.wasm
wasm-tools validate --features all hello-dom-zero-js/hello-dom-zero-js.wasm
wasm-tools validate --features all zero-js/zero-js.wasm
wasm-tools validate --features all templates/templates.wasm
```

## Interactive Playground (Website)

All demos are available as live, editable projects in the website playground at
`/demos/components-web/` (compiled directly to WebAssembly components in the
browser):

```bash
./target/release/zena build ./packages/website:serve
```

Then open `http://localhost:8080/demos/components-web/` in Firefox Nightly.
