## compiler

### Added

- `??` now unwraps boxed `(true, T) | (false, ...)` tuple unions (such as `Result<T, E>` and tuple-based `Option<T>`), matching inline protocol tuple unions.
- Structural `==` and `!=` now compare boxed tuple unions by value rather than reference identity.

### Fixed

- Types containing a tuple hole `_` (such as `(false, _)`) are now treated as concrete during codegen specialization and reachability, so generic classes and interfaces specialized with `(true, T) | (false, _)` (such as `Array<Opt<T>>` and `Future<Opt<T>>`) emit their interface vtables and specializations properly.
