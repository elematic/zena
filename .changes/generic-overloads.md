## compiler

### Added

- Overloads with type parameters. A call selects a generic overload
  when its type arguments can be inferred from the arguments and
  satisfy their constraints, for top-level functions and for methods
  of classes and interfaces. A call that writes its type arguments
  selects among the overloads that take that many.

### Changed

- A second declaration of a function or method with the same parameter
  types as an earlier one is an error. It used to compile, and calls
  ran the first declaration. Two generic declarations that differ only
  in the names or constraints of their type parameters count as the
  same.

### Fixed

- Fixed a call of an overloaded generic function or method running the
  first overload declared, whatever its arguments were.
