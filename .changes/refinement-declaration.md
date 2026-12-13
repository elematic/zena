## compiler

### Added

- A type alias can have a `where` clause, `type Positive = i32 where (self > 0);`, which declares a refinement type: the values of `i32` that the condition holds for, with `self` as the value. The type before `where` is a number, a boolean, a `String` or an enum, or a distinct type or a refinement over one. The condition is a boolean that changes nothing and reads nothing that can change. This is the declaration only: a cast to a refinement type and an `is` test for one are errors until they compile to a check of the condition, so no program can make a value of the type yet.

## formatter

### Added

- `zena fmt` prints the `where` clause of a type alias.
