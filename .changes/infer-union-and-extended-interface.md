## compiler

### Fixed

- Generic type-argument inference now infers type parameters from non-tuple
  union parameter types (such as `Iterable<T> | Iterator<T>` and
  `Box<T> | null`) and from extended interfaces (such as passing `Array<i32>`
  where `Iterable<T>` is expected).
- Generic type-argument inference skips spliced default-argument placeholders
  and `NeverType`.
