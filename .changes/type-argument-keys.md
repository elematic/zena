## compiler

### Fixed

- A generic class or function used with two record, tuple, union or function types whose parts spell the same text, such as `Box<{a: i32, b: i32}>` and `Box<{a_i32_b: i32}>`, or `Box<((i32, i32), i32, i32)>` and `Box<((i32, i32, i32), i32)>`, is compiled once for each type. The two were compiled as one, and the program failed to compile.
