## verifier

### Added

- For a clause that a constructor's `ensures` clauses do not prove, the verifier reads the function the compiler makes of the constructor, at each `new` the clause depends on, with the arguments of that `new`. It then knows what the constructor leaves in the fields of the new object, including a `var` field that the constructor's body assigns: after `new Doubled(3)`, where the body runs `this.value = this.value * 2;`, `ensures (result == 6)` is proved for `return made.value;`. Only a class in a file being verified is read. What a superclass's constructor does to the object is not read yet.
- `ClauseResult.bodiesRead`: the functions whose bodies a proof read. `ClauseResult.describe` names them after "is proved".

### Changed

- What a new object's fields hold is no longer read from how the constructor is written (its `this.` parameters and initializer list). A clause that needs it is proved from the constructor's function, as above. `new FixedArray<T>(length, value)` is still known by how the array class's constructor is written.

### Fixed

- After `new Doubled(3)` as above, `ensures (result == 3)` for `return made.value;` was reported as "not proved", because the verifier did not read the constructor's body. It is now reported as a clause that always fails.

## cli

### Changed

- `zena verify --verbose` names the constructors whose bodies a proof read: "is proved. The proof read the body of 'Doubled.<constructor>'."
