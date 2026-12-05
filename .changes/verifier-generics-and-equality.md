## verifier

### Changed

- A generic function is named in a report as the source names it: `first`, where it was `first_spec_T$standIn_s1879048193`. A specialization a program makes is named with its type arguments, `first<i32>`.

### Fixed

- `==` between values of a class a client can extend, or of a type parameter, is no longer read as identity: a client's class may declare `operator ==`, so `ensures (result == 1)` is not proved for `return if (a == a) 1 else 0;`. The comparison still changes nothing. A test or cast against an interface is likewise read as unknown, since a client's class may implement the interface.

## cli

### Changed

- `zena verify` says what it does with generics: its closing line for a package, and the reason it gives for a clause whose function has no body, no longer say that a type argument a client supplies is not covered.
