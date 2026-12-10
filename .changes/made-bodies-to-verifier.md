## compiler

### Added

- The verifier's compile hands the sink the bodies the compiler makes with no source of their own: a case class's `==` and `hashCode`, `==` and hashing on records and tuples, field accessors, interface trampolines, closure wrappers and forwarders, function adaptations, the string helpers and the start function. Their `IrSources.nodes` has an entry, mostly null, for every instruction. A host import's wrapper, the state machine of a `gen` or `async` function, an intrinsic's function, a vtable slot's stub and `get_string_literal` are not handed over.

## cli

### Changed

- `zena verify` reads what a field's getter, a case class's `==` and the other functions the compiler writes do to the program's state. A call of one used to count as a call that may write any field, so after `meter.level` or `a == b` the verifier knew nothing of `meter.total`, and a clause about it was not proved.
