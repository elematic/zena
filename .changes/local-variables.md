## compiler

### Added

- `local` on a library variable (`local var requests = 0;`,
  `export local let seen = …`) and on a `static` field
  (`static local var count: i32 = 0;`): a declaration that each instance
  of the program, the first one and each worker, is meant to have for
  itself. It is an error on a variable inside a function and on a field
  that is not `static`. Code that runs in a worker may use a `local`
  variable, and no other library variable that can change.

## formatter

### Added

- `zena fmt` prints `local` on a library variable and on a `static`
  field.
