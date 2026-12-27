## compiler

### Fixed

- The default of a destructured optional field can read a variable:
  `let {size = fallback} = options;`. Before, any name in such a
  default was reported as "Variable 'fallback' not found".
