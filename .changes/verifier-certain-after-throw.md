## verifier

### Fixed

- A true clause after a call that throws for some arguments is no longer reported as failing for them. With `function mustBePositive(n: i32): void { if (n <= 0) { throw new Error('not positive'); } }`, a function whose body is `mustBePositive(n); return n;` had its `ensures (result > 0)` reported as failing for a negative `n`. Before the verifier reports a failure as certain, it now reads the bodies of the function's calls, where it may read them, and the clause is proved. Where it may not read the body, as for a function of another package, the report is as before, and an `ensures (n > 0)` on the callee proves the clause.
