## compiler

### Fixed

- A `shielded { … }` block is a statement in the body of a `try` and in
  its `cancel`, `catch` and `finally` blocks. There it was read as an
  expression, so a block that started with an `await` did not compile.
