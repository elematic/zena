## compiler

### Fixed

- A `let` annotated with a function type can be used before its
  declaration. `let twice: Step = (n) => n * 2;` below a function that
  calls it reported that `n` cannot be inferred. A second build of such a
  program from the cache reported the same.
