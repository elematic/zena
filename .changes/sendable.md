## compiler

### Added

- Added `Sendable`, in `zena:worker`: the bound for a type whose values
  can be copied to a worker. Primitives, enums, `String`, and records,
  tuples, arrays and unions of Sendable parts satisfy it, and so does a
  `final` class, a sealed class or a case class whose fields are all
  Sendable. A class that can be extended, or an interface, declares it
  (`implements Sendable`, `extends Sendable`), and the compiler checks
  the fields of every class under it. A function, an `Own<T>` and a
  resource class never satisfy it. `value is Sendable` is an error
  unless the value's type already says so.
- `HashMap`, `OrderedMap`, `MapEntry` and `Box` are `Sendable` for the
  type arguments that are.
