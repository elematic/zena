## lint

### Fixed

- `empty-constructor` no longer removes a constructor that has a contract clause, such as `new() requires (ready);`. The constructor the compiler synthesizes in its place checks nothing, so the fix dropped the clause.
