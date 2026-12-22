## compiler

### Fixed

- `===` and `!==` between two values held as `anyref` compile. They
  produced a module that WebAssembly rejects.
- `===` and `!==` compare the objects when an `anyref` operand, or one
  of a union type, holds a value that came from a variable of an
  interface type.
