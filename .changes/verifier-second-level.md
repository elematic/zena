## verifier

### Added

- The verifier reads a callee's body one call further down. Where a clause is not proved with the bodies of the calls written in the function, it now also reads the bodies of the calls inside those bodies. Suppose `double(n)` returns `n + n`. With `function quadruple(n: i32): i32 { return double(double(n)); }`, `ensures (result == 12)` is now proved for `return quadruple(3);`, and the proof reads the bodies of `quadruple` and `double`. A call inside the body of `double` would still be known by its callee's clauses. The body of a function is read for a call inside a body by the rules for a call written in the function being verified. Among them: only when the clause uses what the call returns or may have written, only when the call can run that function and no other, only when the function is in a file being verified, and never when it is `async` or a generator.
- After `new` of a subclass, the verifier knows what the statements of the superclass's constructor body assign to a `var` field. That holds where a method of the superclass reads the field: a read through the subclass is not known yet (#1610). What the superclass's initializer list gave the field is still not known.

### Fixed

- A clause was reported as failing for arguments with which the function throws before it returns, where the `throw` is two calls down. With `function relayed(n: i32): void { mustBePositive(n); }`, where `mustBePositive(n)` throws unless `n > 0`, `ensures (result > 0)` was reported as failing for a negative `n` in a function whose body is `relayed(n); return n;`. The verifier now reads the body of `mustBePositive` too before it reports such a failure, and the clause is proved.
