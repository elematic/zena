## compiler

### Fixed

- `a.x ??= v` compiles when `x` is an accessor, or a field that a
  subclass overrides with one, and reads and writes through the
  accessor as `a.x` and `a.x = v` do.
