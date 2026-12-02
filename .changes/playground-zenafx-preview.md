## playground

### Added

- Add live ZenaFX UI preview mode (`<zena-playground zenafx>`) backed by a lazy-loaded `<zena-fx-preview>` element.

## compiler-js

### Added

- Add `compileToComponent` to `ZenaCompiler` for compiling `component` and `zena-component` targets (including declared WIT worlds) directly in `compiler.wasm`.

## zenafx

### Added

- Add `wasi:cli/stdout@0.3.0`, `wasi:cli/stderr@0.3.0`, and `onTrap` hooks to `ZenaFxComponentRunner` in `packages/zenafx-web`.
