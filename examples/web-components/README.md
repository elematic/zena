# WebAssembly Components for the Web (Firefox Nightly)

Demonstrates compiling Zena directly to WebAssembly components that run in the
browser against Firefox Nightly's native Component Model JS-API prototype.

## Prerequisites

- **Firefox Nightly** with `javascript.options.wasm_components` set to `true`
  in `about:config`.
- Built Zena CLI (`./target/release/zena`, via `cargo build --release -p zena`
  and `./target/release/zena build ./packages/cli:build`).

## Demos

- **`hello-js/`** — Imports a world-level `log: func(msg: string)` and exports
  `run: func()`, talking to the DOM via `main.js`.
- **`hello-dom/`** — Reproduces `component-demos/examples/hello-world`: imports
  flat world-level DOM resources (`document`, `element`, `html-element`,
  `dom-token-list`, `window`) with `web-host.js` (no `0x42` instance types) to
  log to `console.log` and append `<h1 class="hello from-zena">Hello from Zena!</h1>`.
- **`dom-app/`** — Interactive DOM manipulation demo using the same flat
  world-level resources and `web-host.js`: creates elements, updates a live
  counter with `data-state` attributes, adds list items, counts children with
  `getChildElementCount()`, and removes nodes via `getFirstElementChild()` /
  `remove()`.
- **`hello-dom-native/`** — Zero-shim variant using `wasm:js/global`,
  `wasm:js/scope`, `get()`/`set()` accessors, and `@external-id` directly
  against `globalThis`.
- **`hello-dom-zero-js/`** — Minimal zero-JavaScript Hello DOM loaded directly
  via `<script type="module" src="./hello-dom-zero-js.wasm">`, using
  `wasm:js/global`, `get()`/`set()`, `@external-id`, and `wasm:js/init`.
- **`zero-js/`** — Fully interactive DOM app with zero JavaScript: loaded
  directly via `<script type="module" src="./zero-js.wasm">`, using
  `wasm:js/global`, `wasm:js/callbacks` for DOM click listeners, and
  `@external-id("wasm:js/init")` (requires both
  `javascript.options.wasm_components` and
  `javascript.options.experimental.wasm_esm_integration`).
- **`web-interfaces.wit`** — Multi-interface `wasm:js/global` + `scope` +
  `console` layout from `JS-Reference.md`.

## Build

From the repository root:

```bash
# 1. Hello World (hello-js)
./target/release/zena -O 2 build -t component \
  --wit examples/web-components/hello-js/hello-js.wit --world hello \
  examples/web-components/hello-js/hello-js.zena \
  -o examples/web-components/hello-js/hello-js.wasm

# 2. Hello DOM (flat world-level resources + web-host.js)
./target/release/zena -O 2 build -t component \
  --wit examples/web-components/web.wit --world hello-dom \
  examples/web-components/hello-dom/hello-dom.zena \
  -o examples/web-components/hello-dom/hello-dom.wasm

# 3. Interactive DOM App (flat world-level resources + web-host.js)
./target/release/zena -O 2 build -t component \
  --wit examples/web-components/web.wit --world dom-app \
  examples/web-components/dom-app/dom-app.zena \
  -o examples/web-components/dom-app/dom-app.wasm

# 4. Zero-shim Hello DOM (wasm:js/global + get/set + @external-id)
./target/release/zena -O 2 build -t component \
  --wit examples/web-components/hello-dom-native/hello-dom-native.wit \
  --world hello-dom-native \
  examples/web-components/hello-dom-native/hello-dom-native.zena \
  -o examples/web-components/hello-dom-native/hello-dom-native.wasm

# 5. Hello DOM (Zero-JS: ESM + wasm:js/global + wasm:js/init)
./target/release/zena -O 2 build -t component \
  --wit examples/web-components/hello-dom-zero-js/hello-dom-zero-js.wit \
  --world hello-dom-zero-js \
  examples/web-components/hello-dom-zero-js/hello-dom-zero-js.zena \
  -o examples/web-components/hello-dom-zero-js/hello-dom-zero-js.wasm

# 6. Zero-JS Interactive DOM App (ESM + wasm:js/callbacks + wasm:js/init)
./target/release/zena -O 2 build -t component \
  --wit examples/web-components/web-zero-js.wit --world zero-js \
  examples/web-components/zero-js/zero-js.zena \
  -o examples/web-components/zero-js/zero-js.wasm
```

Validate any of the emitted components with `wasm-tools`:

```bash
wasm-tools validate --features all examples/web-components/hello-js/hello-js.wasm
wasm-tools validate --features all examples/web-components/hello-dom/hello-dom.wasm
wasm-tools validate --features all examples/web-components/dom-app/dom-app.wasm
wasm-tools validate --features all examples/web-components/hello-dom-native/hello-dom-native.wasm
wasm-tools validate --features all examples/web-components/hello-dom-zero-js/hello-dom-zero-js.wasm
wasm-tools validate --features all examples/web-components/zero-js/zero-js.wasm
```

## Interactive Playground (Website)

All demos are available as live, editable projects in the website playground at
`/demos/components-web/` (compiled directly to WebAssembly components in the
browser):

```bash
./target/release/zena build ./packages/website:serve
```

Then open `http://localhost:8080/demos/components-web/` in Firefox Nightly.
