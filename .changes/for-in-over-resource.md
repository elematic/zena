## compiler

### Fixed

- `for` and `for await` over a resource that its holder owns or borrows: a value of type `Own<R>` or `Borrow<R>`, where `R` is an `Iterable<T>`, an `Iterator<T>`, an `AsyncIterable<T>` or an `AsyncIterator<T>`, was refused with "Type is not iterable." The loop reads the resource's elements and does not take it, so an owner that is looped over is still released where its block exits.
