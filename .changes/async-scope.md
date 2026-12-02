## compiler

### Changed

- **Breaking:** `CancelScope` in `zena:async` is now `AsyncScope`. It
  carries the observer of signal reads as well as the cancelled flag.
  `currentScope()` keeps its name.
