## compiler

### Added

- `zena:worker`: a value sent on a `Sender<T>` can hold an owned end of a channel, which moves to whoever receives the value. `Own<Sender<T>>`, `Own<Receiver<T>>`, `Own<ByteSender>` and `Own<ByteReceiver>` are Sendable, so a request can carry the sender for its answer: `Sender<(String, Own<Sender<FileHash>>)>`. `encode` and `decode` move the ends of such a value into a `MessageWriter` and take them out of a `MessageReader`.

### Changed

- `zena:worker`: the type parameters of `Sender`, `Receiver`, `Worker`, `channel`, `spawn`, `encode` and `decode` are `scoped T extends Sendable`. Code that names a type without owners is not affected, a generic function that passes on its own `T extends Sendable` included.
- `Sender<T>.send` on a sender that was closed releases the value it was given, which closes the channel ends in it.
