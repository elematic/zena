## compiler

### Added

- At a stand-in, the verifier's compile records a cast of a type parameter's value to a class, `value as Shape`, where the cast is a `ref.cast`, and the test of a class pattern in a let-condition on such a value, `if (let Shape {sides} = value)`, as type tests. A cast the stand-in passes on, because the parameter's bound is the class cast to, is no instruction and has no record. A literal pattern on such a value, `if (let 'zero' = value)`, leaves the body out.

## cli

### Changed

- `zena verify` proves the clauses of a generic function that casts a value of its type parameter to a class, as it does for one that tests the value with `is`; it reported them as not verified before.
