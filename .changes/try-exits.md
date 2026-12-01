## compiler

### Changed

- **Breaking:** A statement after a `try` whose body and handler both end in a `return` or a `throw` is reported as unreachable code, as one after an `if` whose two branches return is.

### Fixed

- A function whose return type is inferred can end in a `try` whose body and handler both return or throw. It was rejected with "A function with a non-void return type must return a value."
