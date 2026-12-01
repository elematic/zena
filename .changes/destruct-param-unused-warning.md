## compiler

### Fixed

- Destructured parameters (`({id})`, `((a, b))`, `([x])`) no longer emit a
  spurious `Variable '$$destruct_N' is never read.` warning; unused bindings
  inside the pattern still warn.
