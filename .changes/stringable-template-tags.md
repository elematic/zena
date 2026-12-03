## compiler

### Changed

- `Box<T>` implements `Stringable` via `toString(this.value)`.
- `dedent`, `dedentRaw` (`zena:core` / `zena:string`), and `html` (`zena:http`)
  accept `Stringable` values, allowing primitives (boxed as `Box<P>`) and
  custom `Stringable` classes to be interpolated alongside `String`.

### Fixed

- Tagged-template primitive boxing packs `Box<P>` into its target interface
  when the tag's value type accepts the box through an interface (such as
  `Stringable`).
- `??` expressions that type as a class and flow into an interface union slot
  (such as `Stringable | ...`) merge as the class before adapting to the
  interface, instead of failing lowering with `nullish arm type`.
