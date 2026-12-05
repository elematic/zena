## verifier

### Added

- The verifier knows module variables. A read gives what was last assigned, a clause can speak of one before and after (`ensures (count == old(count) + 1)`), and a call or a loop forgets only the module variables it may assign. A function's write bound (`WriteBound`) names the module variables it and the functions it calls assign. A failure's report gives what a module variable held when the function was called.

### Changed

- `FieldSet` is `WriteSet`, since it holds module variables too.

## cli

### Changed

- `zena verify` proves clauses about module variables, and its report of a clause that is not proved names them among what it does not know at a call.
