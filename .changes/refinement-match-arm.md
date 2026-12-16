## compiler

### Added

- A `match` arm that names a refinement type tests the type's `where` conditions, as `is` does: `case Positive: half(n)` is taken where the conditions hold, with `n` a `Positive` in the arm, and `case Positive as p:` binds the value with the type. The pattern also works inside a tuple or record pattern, `case {port: Positive as port}:`. Such an arm does not cover the type it tests, so the `match` still needs an arm for the values that fail. It was an error before.
