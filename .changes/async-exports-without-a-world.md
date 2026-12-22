## compiler

### Fixed

- On the `component` and `zena-component` targets, a program with no
  declared WIT world can export `async` functions other than `main`.
  Their parameters and the `T` of the `Future<T>` they return are
  written as numbers, `boolean`, `String` or (for `T`) `void`.
