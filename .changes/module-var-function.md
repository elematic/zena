## compiler

### Fixed

- A module-level `var` that starts with a function expression can be
  called, read and assigned another function.
- An exported `var` that starts with a function expression exports
  `get:<name>` and `set:<name>`, as any other exported `var` does. It used
  to export the function it starts with, so a program whose `main` is a
  `var` has to declare it with `let` or `function`.
