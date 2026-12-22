## compiler

### Added

- `zena:worker`: `MessageWriter` and `MessageReader` write and read a
  message a field at a time (`writeI32`, `writeF64`, `writeString`,
  `writeBytes` and the matching reads), in the memory the host copies
  the message from, so a message of numbers is never built as a byte
  array. `sendMessage` and `receiveMessage` on `ByteSender`,
  `ByteReceiver` and `Worker` send and receive them.
