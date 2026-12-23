## compiler

### Added

- `zena:worker`: a sender or a receiver can move to another instance inside a message. `end.moveInto(writer)` puts a `ByteSender`, `ByteReceiver`, `Sender<T>` or `Receiver<T>` in a `MessageWriter`, and `ByteSender.takeFrom(reader)`, `ByteReceiver.takeFrom(reader)`, `Sender.takeFrom<T>(reader)` and `Receiver.takeFrom<T>(reader)` take the ends out of the `MessageReader` on the other side, in the order they were moved in. An end in a message that is not sent, not received, or not taken out of its reader is closed.

## runtime-wasmtime

### Changed

- `zena:host/channels`: `sender.send` takes a list of channel ends beside the bytes, and `receiver.receive` returns a `message` record with the bytes and the ends. A program compiled before this change does not link against the new interface.
- A channel drops the messages still waiting in it when its last receiver is dropped.
