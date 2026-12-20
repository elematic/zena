## compiler

### Fixed

- The checker rejects `Meters | null` when `Meters` is an extension class on
  `i32`. The compiler used to fail later when lowering the null comparison.
