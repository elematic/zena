# WebAssembly Components for the Web (Firefox Nightly)

Demonstrates compiling Zena directly to WebAssembly components that run in the
browser against Firefox Nightly's Component Model JS-API.

## Two Firefox Nightly Targets

The demos are organized around two levels of browser support:

1. **Plain Firefox Nightly** (stock Nightly builds, with
   `javascript.options.wasm_components = true` in `about:config`): supports the
   initial reviewed subset of the Component Model JS-API — world-level
   function/resource imports and direct calls to native DOM methods
   (`createElement`, `getElementById`, `setAttribute`, `append`, `remove`,
   `classList.add`). It does not yet support imported WIT interfaces
   (`wasm:js/global`), `{ builtins: ['js/global'] }`, or `get()`/`set()`
   property accessors, so `hello-dom` and `dom-app` pair a flat `world.wit` with
   the small property-accessor shim in `web-host.js`.
2. **Full Web Preview build** (Firefox preview builds with the complete web
   preview, plus `javascript.options.experimental.wasm_esm_integration = true`
   for the no-JS `<script type="module">` demos): binds `globalThis`,
   `get()`/`set()` property accessors, `@external-id`, `wasm:js/callbacks`,
   `wasm:js/cast`, and `wasm:js/init` natively with no JS DOM shims at all.

## Structure

- **`web.wit`** — Shared Web Platform WIT interfaces (`package wasm:js`:
  `global`, `globals`, `callbacks`, `cast`, `console`) for the full web preview
  demos, registered as the `wasm` WIT dependency in `zena-package.json`.
- **`web-host.js`** — Minimal JS host shim for the plain-Nightly demos
  (`hello-dom` and `dom-app`), passing DOM constructors, `getDocument`, `log`,
  and method aliases for the few DOM properties that lack method equivalents.
- Each demo directory contains its own `world.wit` declaring only the imports
  and exports that component needs.

## Demos

### Plain Firefox Nightly

- **`hello-js/`** — Imports a world-level `log: func(msg: string)` and exports
  `run: func()`, instantiated via `WebAssembly.Component` in `main.js`.
- **`hello-dom/`** — Appends `<h1 class="hello from-zena">Hello from Zena!</h1>`
  to `document.body` using flat world-level DOM resources and `web-host.js`.
- **`dom-app/`** — Interactive counter and dynamic DOM list using flat
  world-level DOM resources and `web-host.js`.

### Full Web Preview Build (No JS DOM Shims)

- **`hello-dom-native/`** — Appends `<h1 class="hello from-zena">Hello from Zena!</h1>`
  to `document.body` using `web.wit` directly against `globalThis` via
  `new WebAssembly.Component(bytes, { builtins: ['js/global'] })`.
- **`hello-dom-zero-js/`** — Same DOM update loaded directly via
  `<script type="module" src="./hello-dom-zero-js.wasm">` with no JavaScript.
- **`zero-js/`** — Interactive counter and todo list loaded directly via
  `<script type="module" src="./zero-js.wasm">` with no JavaScript, using
  `wasm:js/global`, `wasm:js/callbacks`, and `wasm:js/init`.
- **`templates/`** — Simplified lit-html-style tagged templates (`html\`...\``)
in pure Zena using `<template>`, `innerHTML`, `document.importNode()`,
`TreeWalker`, and `wasm:js/cast` with no JavaScript.

## Build

Requires a built Zena CLI (`./target/release/zena`, via
`cargo build --release -p zena` and `./target/release/zena build ./packages/cli:build`).

From `examples/components-web/`:

```bash
# Plain Firefox Nightly demos
../../target/release/zena -O 2 build -t component \
  --wit hello-js/world.wit \
  hello-js/hello-js.zena \
  -o hello-js/hello-js.wasm

../../target/release/zena -O 2 build -t component \
  --wit hello-dom/world.wit \
  hello-dom/hello-dom.zena \
  -o hello-dom/hello-dom.wasm

../../target/release/zena -O 2 build -t component \
  --wit dom-app/world.wit \
  dom-app/dom-app.zena \
  -o dom-app/dom-app.wasm

# Full Web Preview demos (shared web.wit via zena-package.json)
../../target/release/zena -O 2 build -t component \
  --wit hello-dom-native/world.wit \
  hello-dom-native/hello-dom-native.zena \
  -o hello-dom-native/hello-dom-native.wasm

../../target/release/zena -O 2 build -t component \
  --wit hello-dom-zero-js/world.wit \
  hello-dom-zero-js/hello-dom-zero-js.zena \
  -o hello-dom-zero-js/hello-dom-zero-js.wasm

../../target/release/zena -O 2 build -t component \
  --wit zero-js/world.wit \
  zero-js/zero-js.zena \
  -o zero-js/zero-js.wasm

../../target/release/zena -O 2 build -t component \
  --wit templates/world.wit \
  templates/templates.zena \
  -o templates/templates.wasm
```

Validate any emitted component with `wasm-tools`:

```bash
wasm-tools validate --features all hello-js/hello-js.wasm
wasm-tools validate --features all hello-dom/hello-dom.wasm
wasm-tools validate --features all dom-app/dom-app.wasm
wasm-tools validate --features all hello-dom-native/hello-dom-native.wasm
wasm-tools validate --features all hello-dom-zero-js/hello-dom-zero-js.wasm
wasm-tools validate --features all zero-js/zero-js.wasm
wasm-tools validate --features all templates/templates.wasm
```

## Interactive Playground (Website)

The full web preview demos (plus `hello-js`) are available as live, editable
projects in the website playground at `/demos/components-web/` (compiled
directly to WebAssembly components in the browser):

```bash
./target/release/zena build ./packages/website:serve
```

Then open `http://localhost:8080/demos/components-web/` in Firefox Nightly.
