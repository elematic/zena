## compiler

### Added

- `LoweredBodySink.leftOut(func, node, reason)`: a body lowered at a stand-in type argument and left out of the verifier's compile is reported with the construct and what it does, in the source's terms ("tests `value` against the class `Shape`").
- `IrCallSite.declaration`: the declaration of the method a recorded call names, the abstract one when the call goes through a slot's stub.

### Changed

- In a program's compile for the verifier, a call of a class method that goes through the vtable is recorded in `IrSources.calls`, as a call a client's subclass could override is in a compile of libraries.

## verifier

### Added

- `Verifier.leftOutBodies` and `LeftOut`: the functions lowering left out, with why.

### Changed

- In a program's compile, a call through a class's vtable is read by the clauses of the method it names, as an open call is.
