## compiler

### Fixed

- A static field that only methods read, of a class nothing else
  constructs, no longer fails to compile with
  `zir unsupported: static member not found`.
