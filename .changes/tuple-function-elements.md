## compiler

### Fixed

- A tuple whose element is a function value, used as a tuple whose
  element is another function type (`(() => i32, i32)` as
  `((x: i32) => i32, i32)`), wraps the function as an assignment
  outside a tuple does, instead of failing to compile.
