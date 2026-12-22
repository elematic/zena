## compiler

### Added

- `zena:worker`: `encode(writer, value)` writes a value of a `Sendable` type to a `MessageWriter`, and `decode<T>(reader)` reads one from a `MessageReader`, with code the compiler writes for the type: one function for each tuple, record and array type that a message holds. A message can hold numbers, booleans, enums, strings, tuples, records without optional fields, arrays, and `T | null` of these.
- `zena:worker`: `Sender<T>`, `Receiver<T>` and `channel<T>()`, channels of values. `new Sender<T>(byteSender)` and `new Receiver<T>(byteReceiver)` wrap a byte channel's ends, and `takeBytes()` gives them back.
