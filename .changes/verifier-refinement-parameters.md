## verifier

### Added

- A parameter of a refinement type is known to pass the type's condition: `function half(n: Positive)` is verified with `n > 0`, as if it required it. Before, a clause of such a function was reported as failing for a value that is no `Positive`.
