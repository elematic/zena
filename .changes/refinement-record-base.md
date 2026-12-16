## compiler

### Added

- A refinement type can be over a record type that names all its fields or over a tuple that is not `inline`: `type Range = {lo: i32, hi: i32} where (self.lo <= self.hi)`, `type Ordered = (i32, i32) where (self[0] <= self[1])`. A value of the type is read as the record or the tuple: its fields, an index, a destructuring pattern, `==`. A record or tuple literal is not checked at compile time, so it is cast, `{lo: 0, hi: 1} as Range`. A record with more fields, or a tuple whose element is packed into an interface, is cast to the type before `where` first. Both were errors before.

## verifier

### Added

- A parameter or a value of a refinement type over a record or a tuple gives its `where` condition to a proof, as one over a number does. A report names a field that the condition reads as the function does, `range.lo`.
