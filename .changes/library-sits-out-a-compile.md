## compiler

### Fixed

- A program no longer fails to compile because of the programs its
  compiler compiled before it. In `zena build --batch` and `zena test`,
  a library that one program imported, the next did not and a third
  imported again was checked a second time, which could report
  `Variable '…' not found` or a type mismatch in code that compiles
  alone.
