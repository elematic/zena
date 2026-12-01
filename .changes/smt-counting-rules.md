## smt

### Added

- The rewriter multiplies out a constant added to one factor of a product: `(x + c) * y` becomes `x * y + c * y`.
- The rewriter drops from a sum each term the sum both adds and subtracts, and joins its constants: `(x + y) + (z - y)` becomes `x + z`.

## verifier

### Fixed

- A loop invariant about a product, such as `q * b + rest == a` in a loop with `q += 1; rest -= b;`, is proved. The solver gave up on it at its limit.
