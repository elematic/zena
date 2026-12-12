## compiler

### Added

- `zena:http/client`: mockable `HttpClient` interface, `ClientRequest`,
  `ClientResponse` (with full multi-value header inspection and streaming
  `body(): Stream<u8>`), `VirtualHttpClient`, `HostHttpClient`, lazy
  `defaultClient()`, `fetch`, and `fetchWith`.
- `zena:http/server`: subpath export for the HTTP server framework (`App`,
  `Router`, `Middleware`, `Request`, `Response`, `Server`, `html`, `cors`,
  `cookie`, `send`, `serve`, and WASI wire adapters).
- `zena:http`: re-exports both `zena:http/server` and `zena:http/client`,
  plus `appHandler(app)` and `appClient(app)` to dispatch `VirtualHttpClient`
  requests directly through a server `App` in memory.

### Changed

- `zena:fetch`: now a thin facade re-exporting `fetch`, `RequestInit`, and
  `ClientResponse as Response` from `zena:http/client`.
- `@zena-lang/runtime`: added `web.response_headers`, `headers_length`,
  `headers_name`, and `headers_value` host imports so `ClientResponse` header
  enumeration works on the `zena-js` target.
