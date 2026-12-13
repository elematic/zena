## compiler

### Added

- A value of a refinement type is a value of the type before `where`: a `Positive` is assignable to an `i32`, and operators, conditions, `for` loops, ranges, literal patterns and members on it are `i32`'s. The result of an operator is an `i32`, never a `Positive`, and nothing is assignable to a refinement type but a value of it.
