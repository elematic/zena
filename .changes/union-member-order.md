## compiler

### Changed

- The order of a union's members is not part of its type. A
  `Holder<Start | Stop>` is a `Holder<Stop | Start>`, where the two were
  different types before.
- A class instance put in a union of interfaces it implements several
  of, such as a `Tile` in a `Shape | Named`, is held as the interface
  that comes first by name, and no longer as the one written first.

### Fixed

- A function value whose result is a union of inline tuples, used where
  a function type that writes the same tuples in another order is
  expected, no longer stops the compiler with "function-adaptation
  wrapper returns a result its target does not".
