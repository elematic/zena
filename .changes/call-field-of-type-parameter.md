## compiler

### Fixed

- Fixed a compiler crash ("call of non-function field") on a call of a
  field whose type is the class's type parameter, such as
  `holder.value()` for a `Holder<() => i32>`.
