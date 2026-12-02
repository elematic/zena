## zenafx

### Added

- Implement browser-compatible `wasi:http/types@0.3.0`, `wasi:http/client@0.3.0` (with loopback routing), and `zena:host/http-server@1.0.0` (`HttpServerRegistry`, `WasiHttpHost`, `createWorkerHttpBridge`) in `packages/zenafx-web`.

## playground

### Added

- Add virtual port routing (`{sessionId}--{port}/{path}?{query}`), `Location` and root-relative HTML/fetch rewriting, and navigation reporting to the preview Service Worker.
- Add a browser-style URL bar (Back, Forward, Reload, port picker, editable virtual path) to `<zena-preview>` and `<zena-playground server>` mode for running `zena:http` servers in the browser.
