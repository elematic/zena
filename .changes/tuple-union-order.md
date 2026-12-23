## compiler

### Fixed

- A worker message written as a union of tuples and read as the same union with its tuples in another order, `(0, i32) | (1, String)` and `(1, String) | (0, i32)`, gave wrong values or trapped.
