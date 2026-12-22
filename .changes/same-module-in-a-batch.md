## compiler

### Fixed

- A program compiled by a compiler that has compiled other programs,
  as in `zena build --batch` and `zena test`, is now the same module,
  byte for byte, as when it is compiled alone. The order of its types
  and functions used to depend on what the compiler had compiled
  before.
