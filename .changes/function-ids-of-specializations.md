## compiler

### Added

- `zena:worker`: a generic function has a function id for each of its specializations. The type of the id says which one: `functionId<(value: i32) => i32>(same)` is the id of `same<i32>`, and so is `same` written as the argument for a `FunctionId<(value: i32) => i32>` parameter. `functionId(same)` with nothing that says a type is an error.
