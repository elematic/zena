## compiler

### Changed

- `Dispatch.Table` (`--dispatch table`, `ZENA_DISPATCH=table`) now also
  applies to calls through interfaces, to reads of a record through a
  type that names some of its fields, and to calls of function values:
  an interface's or a record's table and a closure hold indices into the
  function table. On Wasmtime, the Richards benchmark is 13% faster than
  with the default and DeltaBlue 32%. A call in a loop of a function
  that was read before the loop stays a `call_ref`, of a reference that
  is read from the table once. The default is unchanged.

## cli

### Changed

- `zena build --dispatch table` applies to calls through interfaces and
  calls of function values as well as calls through a class's method
  table.
