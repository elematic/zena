## compiler

### Changed

- `zena:worker`: a worker belongs to the task group of the task that
  started it. `group.cancel()` asks the worker to stop, as
  `worker.stop()` does, also when the worker's handle has moved out of
  the group. A worker that was started outside every group is not
  affected.
