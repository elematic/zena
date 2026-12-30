## compiler

### Added

- A function of a `sendable` type is a `Sendable` value. `encode` and
  `decode` of `zena:worker` write and read one, a channel carries one
  (`Sender<sendable (value: i32) => i32>`), a tuple, a record, an array
  or a field of a class that declares `Sendable` holds one, and a
  closure that crosses can capture one. The receiver gets a function
  with its own copies of the captured values. A function value that a
  message holds in two places arrives as one function. A class instance
  that the function captured, and that the same message holds in
  another place, arrives as one instance.

### Changed

- The error for a function where a `Sendable` value is needed says
  what would make it one: "'() => i32' is a function whose type is not
  'sendable'".
