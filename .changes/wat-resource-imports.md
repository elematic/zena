## compiler

### Fixed

- `zena build <file> -o <out>.wat` for a component target builds a
  program that calls a WIT resource's methods, as the `.wasm` build does.
  It refused the import as "not a kebab-case name", since the text build
  did not know which interfaces the standard library's WIT declares.
