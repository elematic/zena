## verifier

### Added

- A call through an interface is known by the clauses of the interface's method: its `requires` is asked about at the call, and what it ensures is supposed after it. `ensures (result >= 0)` is proved for `return gauge.level(2);` when `Gauge` declares `level(scale: i32): i32 requires (scale > 0) ensures (result >= 0);`. A call of an abstract method is known by the method's clauses in the same way. Methods of generic interfaces and classes are not read yet.

### Changed

- What a method that a client's subclass could override ensures is supposed after a call of it, and so is its unmarked `requires`: an override takes the method's clauses on and checks them in its own body.
