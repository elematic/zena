## compiler

### Fixed

- Calls without explicit type arguments now use defaults for type parameters
  left unset by inference. A default such as `Out extends R | I = R | I`
  uses the types inferred for `R` and `I`.
