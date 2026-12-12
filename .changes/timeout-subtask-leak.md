## compiler

### Fixed

- Fixed a Component Model subtask handle leak in `zena:task#timeout` and
  `zena:time#sleep`: `cancelPacked` now cancels (`subtask.cancel`) and drops
  (`subtask.drop`) the host subtask after unjoining it from the waitable set,
  preventing long-running processes from hitting Wasmtime's store handle limit.
- Added `subtask.cancel` canonical builtin emission to the component emitter
  (and `zenafx-web`'s async runtime).
- Pruned `AsyncScope.#children` by skipping registration on `rootScope` and
  detaching child scopes on cancellation, preventing unbounded scope retention
  across repeated `timeout()` and `TaskGroup` calls.
