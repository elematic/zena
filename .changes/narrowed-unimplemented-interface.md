## compiler

### Fixed

- After `x is I` on a class value, reading `x` as `I`, binding it at `I`,
  or binding it in a `case I as named` arm compiles when no class in the
  program implements `I`. It failed with an internal error.
