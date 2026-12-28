## compiler

### Fixed

- Exhaustiveness checking now covers record patterns (including optional fields),
  tuple patterns, and class patterns with refutable nested field patterns.
- Arms after a class pattern with a literal or refutable field pattern are no
  longer reported as unreachable.
- A class test, cast, or pattern on an `anyref` now unwraps an instance held as
  an interface when the target class can be held as an interface.
- A nested class pattern on a field or element whose type can hold an interface
  now unwraps an instance held as an interface.
