## compiler

### Added

- Specified local flow rules for structural `where` refinement types (`checker/refinement-flow.zena`), accepting proved base values without `as` casts or run-time checks while keeping `distinct` and `opaque` barriers. Supported fact sources include branch and loop guards (with NaN-safe De Morgan negation), unmarked and `spec` `requires`/`assert`/`invariant` clauses, declared class invariants, unannotated `var` initial-value and reassignment tracking, array/string lengths and completed array index bounds, non-wrapping constant-bounded integer arithmetic (including `+=`/`-=`), counted `for`/`while`/`for-in` loops, pure-call congruence on unchanged values, and string prefix/suffix/length summaries across literals, `+`, and templates.
- Purity recognition for built-in immutable string views (`StringUtf8View`, `StringUtf16View`) so `where` clauses can inspect `self.utf8.length` and `self.utf16.length`.
