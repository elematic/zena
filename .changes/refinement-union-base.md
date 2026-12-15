## compiler

### Fixed

- A refinement type in a union with a type it refines is that type: `Positive | i32` is `i32`. Before, a function that returned a `Positive` on one path and an `i32` on another got the type `Positive | i32`, and an operator on its result was an error.
