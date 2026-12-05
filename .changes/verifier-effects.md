## verifier

### Added

- A function's bound (`WriteBound`) also holds the elements of arrays and the linear memory it may write, what it may read of the state there was when it was called (`reads`), and whether it suspends. Each thing in a bound has its `Cause`: the chain of calls that ends at the instruction that writes or reads.
- `effectsOf` reads a bound as four facts (an effect, a write, a read of a module variable, a read of a field or an element that can change), and `describeCause` writes one's cause as a phrase: "calls 'bump', which assigns the module variable 'count'".
- `Verifier.bodies`: the bodies the verifier was handed.

### Changed

- `WriteSet` is `StateSet` and `FieldWrite` is `FieldPlaces`, since a set holds reads too. `mayWrite` and `mayWriteGlobal` are `hasField` and `hasGlobal`, and each `add` takes the cause.

### Fixed

- A string literal no longer makes the verifier forget every field. It is a call of a helper the compiler makes, whose body the verifier is not handed, and was read as a call of unknown code.

## compiler

### Added

- `WasmFunction.isInertHelper` marks a helper the compiler makes whose calls change nothing a program can see: `get_string_literal`.
