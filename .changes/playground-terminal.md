## zenafx

### Added

- Add lazy `/bin/*.wasm` binary stub helpers (`encodeLazyWasmStub`, `decodeLazyWasmStub`) and `lazyBinaryLoader` / `httpRegistry` forwarding in `WasmHost` and `ZenaFxComponentRunner` (`packages/zenafx-web`).

## playground

### Added

- Add lazy-loaded `<zena-terminal>` interactive shell mode (`<zena-playground terminal>`) sharing `/work`, bundled `stdlib-data.json`, and `HttpServerRegistry` with `<zena-project>` and `<zena-preview>`.
