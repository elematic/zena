## compiler

### Fixed

- Functions, closures, class methods, and parameter defaults can now read
  module-level `let` and `var` bindings (including destructured declarations)
  declared below them in the same library (#1106).
- `simplify` now folds `global_get` of immutable constant module-level `let`
  bindings directly to immediate constants (enabling constant folding,
  strength reduction, and pruning of unused constant globals) (#1362).
