## compiler

### Fixed

- Inferred generic calls and `new` expressions now apply default type arguments
  for type parameters left unset by inference. For example,
  `Out extends R | I = R | I` uses the types inferred for `R` and `I`.
- Explicit partial type arguments on unconstrained generic calls now apply
  defaults for omitted trailing type parameters.
- Type parameter defaults that reference themselves or later type parameters
  are now rejected at declaration time instead of leaking unbound type
  parameters.
