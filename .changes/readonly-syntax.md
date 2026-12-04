## compiler

### Added

- `readonly` before `function` and before the name of a method in a class or an interface, and `mutating get` in an accessor block and an accessor signature. The compiler parses them and keeps them on the syntax tree (`isReadonly`, `isMutating`). It does not check them yet. Both are contextual keywords, so a name `readonly` or `mutating` keeps working.

## formatter

### Added

- `zena fmt` prints `readonly` and `mutating get`.

### Fixed

- An interface's accessor signature, `length: i32 { get; }`, keeps its block. It was printed as `length: i32;`, which reads back as a field.
