# WebAssembly Components for the Web

Demonstrates compiling Zena directly to WebAssembly components that run in the
browser against the Component Model JS-API.

## Required Browser Features

The demos are organized by the browser features they rely on:

1. **Component Model JS-API (Core)** (Firefox:
   `javascript.options.wasm_components = true`): supports `WebAssembly.Component`,
   world-level function/resource imports, and calling native DOM methods
   (`createElement`, `getElementById`, `setAttribute`, `append`, `remove`,
   `classList.add`) directly. `hello-dom` and `dom-app` pair a flat `world.wit`
   with the small property-accessor shim in `web-host.js`.
2. **Web Preview bindings** (`builtins: ['js/global']`, `get()`/`set()`
   property accessors, `@external-id`, `wasm:js/callbacks`, `wasm:js/cast`,
   `wasm:js/init`): binds `globalThis` and DOM properties natively with no JS
   DOM shims.
3. **Wasm ESM integration** (Firefox:
   `javascript.options.experimental.wasm_esm_integration = true`): required by
   the no-JS demos loaded directly via `<script type="module" src="....wasm">`.

## Structure

- **`web.wit`** — Shared Web Platform WIT interfaces (`package wasm:js`:
  `global`, `globals`, `callbacks`, `cast`, `console`) for the Web Preview
  demos, registered as the `wasm` WIT dependency in `zena-package.json`.
- **`web-host.js`** — Minimal JS host shim for the shimmed demos (`hello-dom`
  and `dom-app`), passing DOM constructors, `getDocument`, `log`, and method
  aliases for the few DOM properties that lack method equivalents.
- Each demo directory contains its own `world.wit` declaring only the imports
  and exports that component needs.

## Demos

### Component Model JS-API (Core)

- **`hello-js/`** — Imports a world-level `log: func(msg: string)` and exports
  `run: func()`, instantiated via `WebAssembly.Component` in `main.js`.
- **`hello-dom/`** — Appends `<h1 class="hello from-zena">Hello from Zena!</h1>`
  to `document.body` using world-level DOM resources and `web-host.js`.
- **`dom-app/`** — Interactive counter and dynamic DOM list using world-level
  DOM resources and `web-host.js`.

### Web Preview Bindings (No JS DOM Shims)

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

Build all demos from the repository root (also builds the CLI if needed):

```bash
./target/release/zena build ./examples/components-web
```

Build a single demo (e.g. `hello-dom`, `dom-app`, `zero-js`, `templates`):

```bash
./target/release/zena build ./examples/components-web:build:templates
```

Build and validate every emitted component with `wasm-tools`:

```bash
./target/release/zena run ./examples/components-web:validate
```

## Website & Playground

Building the website automatically compiles and deploys both:

- **`/demos/components-web/`** — Interactive playground where each demo can be
  edited and compiled to a WebAssembly component directly in the browser.
- **`/demos/components-web/standalone/`** — Prebuilt standalone HTML + `.wasm`
  pages served directly without playground chrome or a Service Worker.

Run locally with:

```bash
./target/release/zena run ./packages/website:serve
```

Then open `http://localhost:8080/demos/components-web/` or
`http://localhost:8080/demos/components-web/standalone/`.
