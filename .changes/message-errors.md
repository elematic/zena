## compiler

### Added

- A worker message can hold an `Error`, so a worker can answer with a `Result<T, Error>`. An instance of a class under `Error` arrives as its class when a message can hold the class's fields, and otherwise as the nearest class above it that a message can hold. `getStackTrace()` of the copy gives the sender's stack trace.

### Changed

- A class under `Error` is `Sendable` only when its fields are. Before, every class under `Error` satisfied the bound, a class with a function in a field included. An abstract class under `Error` has to declare `Sendable`.
