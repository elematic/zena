## compiler

### Added

- `CompileFileOptions.receiverThunks` (`--receiver-thunks`,
  `ZENA_RECEIVER_THUNKS=1`): the method table of a class reaches a
  method the class inherits through a function that casts the receiver
  to the class and calls a copy of the method that has no cast. The
  method's own cast of its receiver is a call into Wasmtime's runtime
  when the object is of a subclass, and the function's cast is one
  comparison. Off by default.

## cli

### Added

- `zena build --receiver-thunks`, for programs that call methods their
  classes inherit often and run on Wasmtime.
