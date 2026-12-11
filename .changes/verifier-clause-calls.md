## verifier

### Added

- The verifier now reads the body of a function that a callee's `requires` calls. Suppose `takesSmall(n)` has `requires (isSmall(n))`, and `isSmall(n)` returns `n < 10`. The call `takesSmall(3)` is now proved to meet the clause, and `takesSmall(30)` is reported as failing every time. Before, the clause was proved only where the caller had called `isSmall` itself with the same argument. The body is read by the rules for any call: only for a clause that is not proved without it, only for a function of the package being verified, and two levels deep. A call in a callee's `ensures` is not read. `zena verify` now proves 55 clauses of `packages/smt`, where it proved 41, and takes 4.0 seconds there, where it took 1.65.
