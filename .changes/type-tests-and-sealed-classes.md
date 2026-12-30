## compiler

### Fixed

- `value is T` and `value as T` in a generic class body now preserve string and
  template literal type arguments in the class's specialization key, so
  `Checker<'read'>` tests for `'read'` rather than sharing `Checker<String>`.
- `==` and `!=` on `anyref` (or union) operands now unwrap interface fat
  pointers before comparing references and dispatching to `operator ==`.
- Function expressions in `if` and `match` expression arms that return a
  subclass now register function adaptation against the contextual function
  type.
- `Sendable` checking for generic sealed classes now instantiates each sealed
  variant at the sealed class's type arguments.
