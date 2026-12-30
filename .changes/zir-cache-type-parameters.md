## compiler

### Fixed

- A program no longer fails to compile with `zir unsupported`, about a
  missing constructor or function, when it reads a library's entry in
  the `.zir` cache that another program wrote, and the library has a
  generic function with no return type that only one of the two
  programs led the checker to. The cache named a type parameter by a
  number counted over the library's declarations, and such a function
  was counted only once its body was checked. It now names a type
  parameter by where it is declared.
