## compiler

### Added

- `distinct` and `opaque` modifiers on refinement types (`distinct type Port = i32 where (self > 0 && self < 65536)` and `opaque type ... where (...)`) for nominal domain barriers that still check their `where` predicates on casts and `is` tests.
- Structural subtyping for plain `where` refinements over the same base type, covering identical predicates, declared sub-refinement chains, conjunction splitting, and constant-bound integer and float range implication.
- Unannotated `var` widening for structural refinements to their base type (while tracking the initial refinement fact in control flow; `let`, explicit `var` annotations, and `distinct` refinements stay narrowed).
- Mixed generic type-argument inference combining a structural refinement with its base type or another structural refinement of the same base.
