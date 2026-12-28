## compiler

### Added

- `local` on a library variable (`local var requests = 0;`,
  `export local let seen = …`) and on a `static` field
  (`static local var count: i32 = 0;`): a declaration that each instance
  of the program, the first one and each worker, is meant to have for
  itself. The word is recorded and checked for its place: it is an error
  on a variable inside a function and on a field that is not `static`.
  No rule reads it yet. It is for the rule that will refuse a use of
  other library variables in code that runs in a worker.

## formatter

### Added

- `zena fmt` prints `local` on a library variable and on a `static`
  field.
