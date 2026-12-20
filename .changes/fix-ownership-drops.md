## compiler

### Fixed

- Implicit drops now run for `Own<T>` values inside generic functions and
  classes when `T` is a type parameter extending `Resource` (including
  `ResourceCell<T>.[Disposable.dispose]()`), rooting `:dispose` for each
  specialization's concrete resource type rather than skipping drop planning.
- Overwriting or clearing a module-level `var` holding an owned resource
  (`Own<T>`, `Own<T> | null`, unions, or tuples containing `Own<T>`) now
  disposes the previous value after storing the replacement.
