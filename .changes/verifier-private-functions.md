## verifier

### Changed

- A clause that is shown to fail in a private function is a fault only when a call leads to the failure. Private is a top-level function that no library at the edge exports, and a method, getter or setter whose name starts with `#`. Suppose `#zero(width: i32)` returns `this.#terms.bitVectorConstant(0, width)`, and `bitVectorConstant` has `requires (width >= 1)`. The method no longer needs that `requires` itself: the verifier looks at each call of `#zero`, with the method's body read at the call. A call that passes 0 is reported with its place and the function it is written in. The verifier follows a private caller one more call up.

### Added

- `Boundary`, which says which functions code outside the files being verified cannot call, and `Verifier.boundary`. Without one, no function is private.
- `ClauseResult.isUnreached`, `reachedFrom`, `reachedAt`, `reachedWith` and `isReachedFromPrivate`.

## cli

### Changed

- `zena verify` treats as private what the package's public libraries do not export, or with paths what the named files do not export. A failure in such a function that no call leads to is no fault, and `--verbose` prints it with "No call of '…' is shown to lead to that."

## smt

### Changed

- The three functions inside the package that stated the range of the width they hand on no longer do. `zena verify` reports no fault in the package without those clauses.
