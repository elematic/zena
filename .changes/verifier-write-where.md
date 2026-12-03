## verifier

### Added

- A write bound says of which objects a field may be written: the objects the function was handed as particular parameters, or any object. A call of a method that assigns `this.count` then forgets the count of the object it is called on and keeps every other object's. A write to an object the callee made itself is no write for its callers.
- `FieldWrite`, and `FieldSet.of` and `FieldSet.writes`.

### Changed

- `FieldSet.add` and `addSet` are replaced by `addAt` and `addAnywhere`.
