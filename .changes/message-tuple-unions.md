## compiler

### Added

- `zena:worker`: a message can hold a union of tuples: `Option<T>`, `Result<T, E>`, and a union that a program declares, such as `(0, i32) | (1, String)`. `channel<Result<i32, String>>()` and `encode(writer, option)` compile, where they were an error before.
