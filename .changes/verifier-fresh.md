## verifier

### Added

- A new object is known to differ from every reference the function has when it makes the object: its parameters, the objects it made before, what calls returned and what it read out of fields. A write to a new object then changes none of them.
