## compiler

### Added

- Allow `boolean`-tagged tuples (`(boolean, T)`) to coerce to discriminated
  boolean-tagged tuple unions (`(true, T) | (false, _)`, inline or boxed) and
  participate in generic type inference (e.g. `arr.filterMap((x) => { ... return (!x.isEmpty, x); })`).
  For affine / owned elements (`Own<R>`), codegen releases the owner on the
  `_` hole arm so ownership remains sound without leaks or double-disposes;
  `Scoped<T>` values are rejected.

### Fixed

- Infer return types of block-bodied arrow functions against contextual inline
  return types containing open type parameters during generic call inference
  (e.g. `arr.filterMap((line) => { let l = line.trim(); return if (l.isEmpty) (false, _) else (true, l); })`).
