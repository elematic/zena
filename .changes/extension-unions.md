## compiler

### Changed

- **Breaking:** The checker rejects an inferred union of two extension classes
  on the same type, such as `if (metric) meters else feet`. It already
  rejected a written `Meters | Feet`. The rule now also sees through
  `distinct` types, so `Metric | Feet` with `distinct type Metric = Meters` is
  rejected too.

### Fixed

- The checker rejects `Meters | null` when `Meters` is an extension class on
  `i32`. The compiler used to fail later when lowering the null comparison.
