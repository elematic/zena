## compiler

### Fixed

- Destructured top-level `let` and `var` declarations (records, tuples,
  arrays, and class instances), including `export let {x, y} = ...` and
  namespace imports of them, now lower to module globals and initialize
  in `__start` instead of failing with `non-local identifier`.
