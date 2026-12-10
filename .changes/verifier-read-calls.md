## verifier

### Added

- The verifier reads the body of a callee where a clause is not proved from the callee's clauses alone. With `function double(n: i32): i32 { return n + n; }`, which has no `ensures`, `ensures (result == 6)` is now proved for `return double(3);`. Until now it read a body only for a `new`. It now reads one at any call that can run only one function: a call of a top-level function, of a static method, of a constructor, and of a method, getter or setter that no class overrides. It reads only a function in a file being verified, and not an `async` function or a generator. A call inside a body that is read is known by its callee's clauses.

### Changed

- For a callee's `requires` whose condition calls a function, such as `requires (isSmall(n))`, the verifier reads no body: it does not know what a call inside a callee's clause returns, whichever bodies it reads.
- A failure that reading a callee's body shows to be certain is reported as one. A clause that says `double(3) == 7` was reported as "not proved", and is now reported as a clause that always fails.

## cli

### Changed

- `zena verify --verbose` names every function whose body a proof read: "is proved. The proof read the body of 'double'."
