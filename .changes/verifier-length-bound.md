## verifier

### Added

- A loop whose test compares its counter with a value that no turn changes no longer needs the invariant written, also when the loop computes the value again in each turn: `while (i < values.length)` for a `FixedArray` or an `ImmutableArray`, `while (i < this.slots)` for a field without `var`, and a sum, a difference or a product of such values, as in `while (i < this.items.length - 1)`. The verifier proposes `i <= values.length` and proves it, as it does for a limit computed before the loop.
