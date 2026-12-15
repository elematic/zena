## verifier

### Added

- A value of a refinement type that a body reads is known to pass the type's condition, wherever the body gets it: a call's result, a field, an array's element, a variable, a name bound by a pattern. With `port: Positive` in a record, a clause that needs `server.port > 0` is proved. Before, only a parameter of the type and a value just cast were known to pass.
