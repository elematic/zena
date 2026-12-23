## compiler

### Fixed

- A resource class with `scoped` type parameters and no `dispose` of its own did not compile when it was dropped (`zir unsupported: using dispose method not found`).
