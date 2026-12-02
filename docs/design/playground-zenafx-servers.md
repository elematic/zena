# Playground ZenaFX, HTTP Servers, and Interactive Shell

## Status

- **Status**: In Progress
- **Date**: 2026-12-02
- **Related**: [playground-preview.md](playground-preview.md), [wasm-web-ui.md](wasm-web-ui.md)

## Overview

`<zena-playground>` currently supports two execution modes:

1. **Console mode** (default): compiles a Zena program for `zena-js` and runs `main()` in a Web Worker, streaming `console.*` output to `<zena-console>`.
2. **Web preview mode** (`preview`): serves project `.html`, `.js`, `.css`, and compiled `.wasm` files through a Service Worker into a sandboxed `<zena-preview>` iframe.

This document specifies three additions to `<zena-playground>`, delivered in sequence so each layer builds on the previous one:

1. **Milestone 1 — Live ZenaFX previews**: compile ZenaFX UI components in the browser and render them on a `<canvas>` inside `<zena-output>` via a lazy-loaded `<zena-fx-preview>` element.
2. **Milestone 2 — Browser HTTP servers and preview URL bar**: implement `zena:host/http-server@1.0.0`, `wasi:http/types@0.3.0`, and localhost `wasi:http/client@0.3.0` in `packages/zenafx-web`, route virtual ports through the existing preview Service Worker, and add a browser-style URL bar to `<zena-preview>`.
3. **Milestone 3 — Interactive ZenaFX shell in `<zena-playground>`**: mount `shell.wasm` inside `<zena-output>` via a lazy-loaded `<zena-terminal>` element, sharing `/work`, standard library files, and running HTTP server ports with the editor and preview pane.

## Design Goals and Constraints

### Zero upfront cost for existing playgrounds

Embedded documentation playgrounds only run small `console.log` snippets or static Web Component previews. They must download zero bytes of `zenafx_web_engine.wasm`, `platform.wasm`, `shell.wasm`, fonts, `zenafx-ui` sources, or `/bin/*.wasm` tools.

To enforce this boundary:

- `<zena-playground>` and `<zena-output>` never statically import `packages/zenafx-web`.
- Runtime assets are resolved relative to a configurable `zenafx-base-url` attribute (default `/demos/zenafx/`), mirroring how `<zena-preview>` resolves `sandbox-base-url` (default `/sandbox/`).
- The browser runtime module (`{zenafxBaseUrl}runtime.js`), engine binaries, fonts, and virtual package manifests (`zenafx-ui.json`) are fetched only when a playground activates `zenafx`, `server`, or `terminal` mode (or when the user clicks the **Terminal** tab).
- Compiled `WebAssembly.Module` instances (`zenafx_web_engine.wasm`, `platform.wasm`, `shell.wasm`, and individual `/bin/*.wasm` binaries) are cached at module scope so multiple playgrounds on one page pay compilation cost once.

### One component execution model

Zena compiles standalone programs to two component targets (see `packages/compiler/src/lib/targets.zena`):

- `component`: WASI 0.3 component, also used with an explicit WIT world for ZenaFX UI applications (`export zenafx:host/app@0.1.0`).
- `zena-component`: extends `component` with `zena:host/*` interfaces (`terminal`, `http-server`, `process`, `wasm`, `extensions`, `secrets`, `stack-trace`). This is the default target of `zena build`.

Both targets execute through the same Component Model runtime (`WasiCliRunner` for CLI/server components and `ZenaFxComponentRunner` for UI components on the web; `zena_runtime` natively).

---

## Milestone 1: Live ZenaFX Previews in `<zena-playground>`

### Component and WIT compilation in `compiler.wasm`

`packages/language-service/src/compile.zena` currently invokes `BinaryGenerator.generate(program)` without the component runtime memory module or WIT import encoder, so `compiler.wasm` only emits core Wasm modules.

To emit valid components (`component` and `zena-component`) inside `compiler.wasm`:

1. **WIT collection in `DocumentHost`** (`packages/language-service/src/host.zena`):
   - Collect WIT source across every WIT-backed package in `withBuiltinPackages(stdlibRoot, packages)` (including `wasi`, `zena:host`, and workspace packages such as `zenafx` referenced from `packages/zenafx-ui/zena-package.json`), sorted by package name to keep output deterministic.
   - Pass that combined `packagesWit` string into `synthesizeWitModule` when resolving `wit:*` imports.
2. **Component emission in `LanguageService` and `compile.zena`**:
   - Add `checkProgramForComponent(path, source, target, witSource, worldName)` on `LanguageService`. When `witSource` is non-empty, pass `componentWrapperSynth` (`synthesizeExportWrapper(witSource, worldName, entryPath, ast, packagesWit)`) to `compiler.compile(...)` and return the checked `Program`, `TypeInterner`, and `packagesWit`.
   - Cache `compileComponentRuntimeModule(compiler, stdlibRoot)` once per `LanguageService` instance.
   - In `compile.zena`, when `targetEmitsComponent(effectiveTarget)` is true, attach `generator.interner`, `generator.runtimeMemoryModule`, and `generator.importEncoder = makeImportEncoder(witSourceOrNull, worldName, packagesWit)`.
   - Export `compileToComponent(path, source, target, witSource, worldName)` from `packages/language-service/src/lsp.zena` and expose `compileToComponent(path, source, options)` on `@zena-lang/compiler` (`packages/compiler-js/ts/index.ts`).
3. **Standard library and `zenafx-ui` virtual files**:
   - Update `packages/playground/scripts/build-stdlib.js` to include `.wit` files alongside `.zena` files from `packages/compiler-js/stdlib` so `/stdlib/wit/*.wit` and `/stdlib/host-wit/*.wit` are present for component compilation.
   - Generate a separate lazy manifest `{zenafxBaseUrl}zenafx-ui.json` containing `/workspace/zena-package.json`, `packages/zenafx-ui/zena-package.json`, `packages/zenafx-ui/src/**/*.zena`, and `packages/zenafx/wit/**/*.wit`. The compiler worker loads this manifest and initializes with `workspaceRoot: '/workspace'` only when a playground uses ZenaFX mode.

### Default ZenaFX playground WIT world

When a ZenaFX playground project does not supply its own `.wit` file, `<zena-project>` compiles against a default world:

```wit
package zenafx:playground@0.1.0;

world app {
  import zenafx:host/scene@0.1.0;
  import zenafx:host/style@0.1.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:cli/stdout@0.3.0;
  import wasi:cli/stderr@0.3.0;

  export zenafx:host/app@0.1.0;
}
```

`ZenaFxComponentRunner` wires `wasi:cli/stdout@0.3.0` and `wasi:cli/stderr@0.3.0` to optional `onStdout` / `onStderr` callbacks so `console.log` calls inside a ZenaFX app appear in the playground's Console tab.

### `<zena-fx-preview>` element

`<zena-fx-preview>` renders a `<canvas>` inside `<zena-output>` when `<zena-playground zenafx>` is active:

- Lazily imports `{zenafxBaseUrl}runtime.js` (`RenderEngineModule`, `ZenaFxCanvasSurface`) on first mount.
- Fetches and caches `zenafx_web_engine.wasm`, `platform.wasm`, `font.ttf`, and `font-mono.ttf`.
- On each successful compile from `<zena-project>`, replaces the running component instance via `surface.loadComponent(wasmBytes)` and forwards stdout/stderr and runtime errors to `<zena-console>`.
- Provides a `Preview | Console` toggle in `<zena-output>` (matching web preview mode) and a Canvas 2D / WebGPU selector when WebGPU is available.

---

## Milestone 2: Browser HTTP Servers and Preview URL Bar

### Host HTTP server runtime in `packages/zenafx-web`

Zena HTTP servers (`packages/stdlib/zena/http/server.zena`) target `zena-component` and import `zena:host/http-server@1.0.0` and `wasi:http/types@0.3.0` rather than raw TCP sockets. Every operation maps directly to browser `Request` and `Response` values:

- **`wasi:http/types@0.3.0`**: implement `fields`, `request`, `request-options`, and `response` resources in `WasiCliRunner` (replacing the existing stubs).
- **`zena:host/http-server@1.0.0`**:
  - `server.create(port)` allocates a virtual port (assigning an ephemeral port starting at `3000` when `port == 0`, or returning an error if `port` is already bound) and registers a listener in `HttpServerRegistry`.
  - `server.port()` returns the bound `u16` port.
  - `server.listen()` returns a Component Model async `stream<tuple<request, response-writer>>` fed whenever an incoming serialized request arrives over the worker's `MessagePort`.
  - `response-writer.complete-text(...)` and `response-writer.respond(...)` serialize `{status, headers, body}` back over the `MessagePort` to resolve the waiting HTTP request.
  - `server.close()` closes the request stream and unregisters the port from `HttpServerRegistry`.
- **`wasi:http/client@0.3.0`**: outgoing requests targeting `localhost:<port>` or `127.0.0.1:<port>` route directly to `HttpServerRegistry` inside the same session, allowing CLI tools and tests inside the shell to call running servers without touching the network.

### Port-to-path mapping in the preview Service Worker

`<zena-preview>` currently serves static project files at:

```text
{scope}{sessionId}/{filePath}
```

where `sessionId` has the format `<random>-<timestamp>` (single hyphen, never `--`).

Virtual HTTP server ports map to:

```text
{scope}{sessionId}--{port}/{path}?{query}
```

For example, a server listening on port `3000` handling `GET /users?page=2` is addressed inside the preview iframe as:

```text
/sandbox/8392104-1733175000--3000/users?page=2
```

Properties of this mapping:

- Static project files stay at `{scope}{sessionId}/{filePath}` with no breaking changes.
- Server routes never collide with a reserved path segment such as `/port/...` or `/_port/...`.
- Works identically on same-origin `localhost` (`/sandbox/`) and cross-origin production (`https://sandbox.zena-lang.dev/sandbox/`) without wildcard DNS or wildcard TLS.
- `parseScopedUrl` preserves the query string (`?query`) and forwards method, path+query, headers, and request body bytes to `FileAPI.handleHttpRequest(port, req)` over the existing Supertalk `MessagePort`.

#### Handling root-relative URLs and redirects

Inside a path-prefixed iframe (`/sandbox/{sessionId}--3000/about`), relative links (`href="style.css"`) stay under the prefix, while root-relative paths (`href="/style.css"`, `fetch('/api/todos')`, `Location: /login`) would otherwise resolve against the origin root. The Service Worker handles these cases at three points:

1. **Redirects**: when a server response has a 3xx `Location` header starting with `/`, the Service Worker rewrites it to `{scope}{sessionId}--{port}{location}`.
2. **HTML attributes**: for `text/html` responses served from a virtual port, the Service Worker rewrites root-relative `href="/..."`, `src="/..."`, and `action="/..."` attributes (excluding protocol-relative `//...` URLs) to include `{scope}{sessionId}--{port}`.
3. **Runtime bridge script**: the injected preview bridge script (extending `injectConsoleBridge`) rewrites root-relative URLs passed to `fetch()`, `XMLHttpRequest.open()`, `history.pushState()`, and `history.replaceState()`, and posts `{type: 'zena-preview-navigate', sessionId, port, path}` to the parent window on `load`, `popstate`, and `hashchange`.

### URL bar in `<zena-preview>`

`<zena-preview>` adds an optional browser-style toolbar above the preview iframe:

- **Controls**: Back, Forward, Reload, a port badge/dropdown (`:3000`), and an editable virtual path input (`/users?page=2`).
- **Virtual URL display**: shows clean virtual paths (`http://localhost:3000/users?page=2` or `:3000` + `/users?page=2`) rather than the internal `/sandbox/{sessionId}--3000/...` prefix. Typing a path or `localhost:<port>/<path>` and pressing Enter translates it to the scoped URL and navigates the iframe.
- **Visibility**: automatically shown when a server port is active or when the `url-bar` attribute is set; hidden by default on compact static Web Component previews so existing embeds keep their current height.

### Server playground mode (`<zena-playground server>`)

When `<zena-playground server>` is used:

- Pressing **Run** compiles the entry `.zena` file with `compileToComponent(..., {target: 'zena-component'})` using the playground's `compiler.wasm` (requiring zero extra compiler or ZenaFX engine downloads).
- `<zena-project>` starts the compiled component in a lightweight server worker wired to `HttpServerRegistry` and `<zena-preview>`.
- When the server calls `Server.create(port)`, `<zena-preview>` receives the bound port and loads `{scope}{sessionId}--{port}/`.
- Re-running cleanly terminates the previous server worker, unregisters its ports, and starts the new build.
- `<zena-output>` defaults to showing both the **Preview** (with URL bar) and **Console** logs (tabbed by default, with a split-view toggle so users can watch request logs while interacting with the preview).

---

## Milestone 3: Lazy Interactive Shell in `<zena-playground>` (`#1417`)

### Lazy `/bin/*.wasm` loading

In `packages/zenafx-web`, `createWasmHost` supports lazy binary descriptors in `/bin/`:

- Lightweight stub files are registered in `/bin/` at shell boot so `ls /bin` and tab-completion work immediately.
- On first invocation of a command (for example `changes`, `prompts`, `zenadoc`, `zebra`, or `zena`), the host fetches `{shellBinBaseUrl}{name}.wasm`, caches the compiled bytes/module in memory, and executes it in the CLI worker.
- The shell mounts the playground's existing `stdlib-data.json` at `/stdlib` instead of fetching a second `stdlib.json`.

### `<zena-terminal>` and `<zena-output>` integration

- `<zena-playground terminal>` (or `<zena-playground preview terminal>`) adds a **Terminal** tab to `<zena-output>`'s mode selector alongside **Console** (and **Preview** when enabled).
- `<zena-terminal>` dynamically imports `{zenafxBaseUrl}runtime.js` only when activated, boots `shell.wasm` on a `<canvas>`, and mounts `<zena-project>`'s files live at `/work` (via `MemoryFileSystem` + `onChange` synchronization).
- The shell's CLI worker shares `HttpServerRegistry` with `<zena-preview>`, so running `zena run server.zena` (or `./server.wasm`) inside the shell binds a virtual port that immediately appears in `<zena-preview>`'s port picker and URL bar.

---

## Testing Strategy

- **Milestone 1**:
  - `packages/compiler-js` unit test compiling a `zena-component` CLI and a ZenaFX `component` (`--wit` / `--world app`) via `compileToComponent`, validating component magic bytes and instantiating the ZenaFX component in `ZenaFxComponentRunner` under Node.
  - `packages/playground` tests verifying `<zena-fx-preview>` renders, updates on recompile, and keeps zero static imports of `zenafx-web`.
  - `packages/website` build verification with an interactive ZenaFX playground demo.
- **Milestone 2**:
  - `packages/zenafx-web` end-to-end test compiling and running a `zena:http` `Server` component in a worker thread, dispatching GET/POST/header/status/404 requests through `HttpServerRegistry`, and exercising localhost `wasi:http/client` calls.
  - `packages/playground` unit tests for Service Worker `{sessionId}--{port}` URL parsing, query preservation, `Location` header rewriting, HTML root-relative rewriting, and `<zena-preview>` URL bar navigation.
- **Milestone 3**:
  - `packages/zenafx-web` test for lazy `/bin/*.wasm` stub resolution and caching.
  - `packages/playground` test verifying bidirectional `/work` file sync between `<zena-project>` and `<zena-terminal>` and server port bridging from the shell to `<zena-preview>`.
