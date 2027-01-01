## compiler

### Fixed

- `==` on a case class compares a field typed as an interface, `anyref` or a
  union with the `==` of the class its value has. An interface field compared
  by identity, and an `anyref` field compiled to a module that is not valid
  Wasm.
