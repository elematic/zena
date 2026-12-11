## verifier

### Fixed

- A `static` or `debug` clause whose condition has no value for some arguments could be proved for those arguments. A condition has no value when its computing traps or throws: a division by zero, an array index out of bounds. Suppose `share(total: i32, n: i32)` has `static requires (div(total, n) >= 0)`. The call `share(10, 0)` was reported as meeting the clause, and the body of `share` was verified as if `n` were never 0, though no build runs the clause and the call goes on into the body. Such a clause is now proved only when the verifier shows that the condition can be computed and is true. The code after a `debug` clause, and after a `static` clause that is not proved, is no longer verified as if the clause's condition had been computed. The same holds for an `old(e)` in a `static` or `debug` `ensures`.
