## compiler

### Added

- Generic function calls now infer remaining type arguments from the expected
  return type (matching `new` inference: arguments, then expected type, then
  declared defaults). For example, `let xs: GrowableArray<i32> = empty()` and
  `let r: Outcome<i32, String> = ok(42)` infer the open type parameters from
  context.
