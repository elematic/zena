## verifier

### Changed

- A failure that comes after a read through `this`, or through a parameter whose type has no `null`, is reported as a fault when it is the same whatever the object holds. Suppose a method `zero(width: i32)` returns `this.terms.bitVectorConstant(0, width)`, and `bitVectorConstant` has `requires (width >= 1)`. The call fails for every `width` below 1, and `zena verify` now reports it. Before, the verifier counted "`this` is null" as a way for the run to stop before the call, though `this` is never null.

## smt

### Changed

- Three functions inside the package now state the range of the width they hand on (`requires (width >= 1 && width <= MAX_WIDTH)`). `zena verify` reports no fault in the package.
