## compiler

### Added

- `zena:worker`: a message can hold a value whose type is the interface `Sendable` itself, such as a field `payload: Sendable`. The value arrives as an instance of the class it had, which is a class that declares `Sendable`. `channel<Sendable>()` compiles, where it was an error before.
