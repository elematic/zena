## compiler

### Added

- `zena:worker`: `for await (let value in receiver)` over a `Receiver<T>` takes values until the channel is empty and every sender is gone, and `for await (let value in worker)` over a `Worker<In, Out>` takes what the worker sends until it has ended. The loop does not close the receiver, and one that `break`s leaves the rest in the channel.
