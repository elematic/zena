## smt

### Changed

- A bit-vector's width is a `Width`, an `i32` from 1 to 64 (`type Width = i32 where (self >= 1 && self <= MAX_WIDTH)`), in `Sort.bitVector`, `Sort.width`, `maskOf`, `Terms.width`, `Terms.bitVectorConstant`, `Terms.zeroExtend` and `Terms.signExtend`. A literal width is checked when the program is compiled, and a computed one needs `as Width`. The functions no longer have `requires (width >= 1 && width <= MAX_WIDTH)`.
