## compiler

### Added

- `AsyncComputed<T>` in `zena:signals`: a computed whose function returns
  a `Future<T>`. It records the signals the function reads, also after
  an `await` and in async functions it calls, and starts the function
  again when one of them changes, cancelling the run in flight. `get()`
  gives the value of the last run that completed, and `status`,
  `hasValue`, `error` and `complete` describe the latest run.
- `isPending(signal)` in `zena:signals`: whether an `AsyncComputed` that
  `signal` depends on has a run in flight. A computed or effect that
  calls it runs again when such a run starts or settles, also when no
  value changes.
- `TaskGroup.observing(reads)` and `AsyncScope.reads` in `zena:async`:
  a group whose members report signal reads to a `ReadObserver`.

### Changed

- `isTracking()` in `zena:signals` is also true in the function of an
  `AsyncComputed` after an `await`.
