## compiler

### Changed

- `Box<T>` is now immutable (`value: T`) and conditionally implements `Stringable`, `Equatable`, and `Hashable` when `T` satisfies the corresponding bound.
- `dedent`, `dedentRaw`, and `zena:http`'s `html` template tag (`TemplateValue`) now accept `Stringable`, allowing primitives (boxed as `Box<P>`) and custom `Stringable` types in interpolations while continuing to reject non-`Stringable` classes.
