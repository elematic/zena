## compiler

### Added

- `Dispatch.Table` (`CompileFileOptions.dispatch`, `--dispatch table`,
  `ZENA_DISPATCH=table`): a class's method table holds indices into a
  function table, and a call through it is a `call_indirect`, where by
  default it holds function references and the call is a `call_ref`.
  Wasmtime runs the table form faster: two of the Are We Fast Yet
  benchmarks by 14% and 26%. The default is unchanged.

## cli

### Added

- `zena build --dispatch <ref|table>` chooses how a call through a
  class's method table reaches its function.
