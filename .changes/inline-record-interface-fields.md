## compiler

### Fixed

- An inline record whose field is a class, used where the field is an
  interface (`inline {who: Bird}` as `inline {who: Named}`), packs the
  field instead of crashing the compiler.
