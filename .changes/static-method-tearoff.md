## compiler

### Fixed

- Lower static method tear-offs (such as `lines.filterMap(Clue.parse)` or
  `let f = MathUtil.add`) to closure pairs around closure-ABI wrappers,
  fixing `zir unsupported: static member not found` during ZIR lowering
  (#1633).
