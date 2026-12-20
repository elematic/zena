## compiler

### Added

- Added a ZIR value analysis pass (`codegen/ir/value-analysis.zena`) that runs at `-O1` and `-O2` after harvesting live bodies. The pass tracks overflow-safe integer intervals (`i32`, `i64`, `u32`, `u64`), Pentagons ordering (`a < b`, `a <= b`), short-circuiting boolean joins (`&&` and `||`, including disjunctions such as `i == 1 || i == 5`), array length stability, and read-only call congruence using interprocedural `FunctionEffects` summaries. Proved branches (`requires` checks, explicit `as` refinement checks, and inlined bounds guards such as `GrowableArray` indexing inside `for (let i in 0..xs.length)`) fold to unconditional branches, and trap-free integer operations with singleton ranges fold to constants.
