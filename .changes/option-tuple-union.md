## compiler

### Added

- `ok<scoped T>(value: T): inline (true, T)` and `err<scoped E>(error: E): inline (false, E)` helpers in `zena:core` for constructing `Result<T, E>` values alongside `some` and `none`.

### Changed

- **Breaking:** `Option<T>` in `zena:core` is now the tuple union `(true, T) | (false, _)`, matching `Result<T, E>`. `some(value)` returns `inline (true, T)` and `none` is `(false, _)`; match present/absent values with `(true, v)` / `(false, _)`, `??`, or `== none` / `!= none`.
- WIT bindings now always emit tuple-union `Option<T>` values and patterns.

### Removed

- **Breaking:** `Some<T>` and `None` classes in `zena:core` and the standard prelude. Use `some(value)` / `none` (or `(true, value)` / `(false, _)`) and tuple patterns instead.
