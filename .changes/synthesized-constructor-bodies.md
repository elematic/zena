## compiler

### Added

- The verifier's compile hands the sink the body of each constructor the compiler makes, and of its value phase: a case class's own, the one of a class that declares none, and the one a subclass that declares none gets from its superclass. Its parameters are named as the nearest declared constructor's above it, which it passes them to, and an instruction no field initializer made has the class's declaration as its source node.

## cli

### Changed

- `zena verify` asks whether a superclass constructor's `requires` holds where the constructor the compiler makes for a subclass calls it, and reports a failure at the subclass's declaration: `class Forwarded extends Positive {}` breaks `Positive`'s `static requires (n > 0)` for `n = -1`.
- `zena verify` proves of a case class's objects what its constructors give every one of them, as it does for a class whose constructors are all written: with `class Dot(x: i32) { size: i32 = 5; }`, that `dot.size == 5`.
