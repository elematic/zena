## compiler

### Fixed

- `.zena/links.json` entries are now propagated into the `dependencies` map of
  every loaded package (including sibling linked packages and their transitive
  path dependencies), so a linked package can import another linked package
  declared in the consumer's `.zena/links.json`.

## zenafx

### Fixed

- `ZenaFxComponentRunner` in `zenafx-web` now binds default
  `zenafx:host/embed@0.1.0` (returning an unsupported error in browser mode),
  `wasi:clocks/system-clock@0.3.0`, and `zena:host/stack-trace@1.0.0` imports so
  components targeting both native `zfx` and browser `zenafx-web` instantiate
  cleanly.
