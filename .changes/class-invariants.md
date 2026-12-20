## compiler

### Added

- Declared class invariants (`invariant (cond);`, `debug invariant (cond);`, and
  `static invariant (cond);`) on classes and case classes, supporting both
  immutable invariants (checked after initializer lists and before constructor
  bodies, superclass-first) and mutable `#`-private invariants (checked at
  constructor exit, on normal and throwing exits of mutating non-private
  methods, and before re-entrant calls or `await` when a watched `#` field was
  modified).
- Value analysis integration for declared class invariants, proving raw array
  accesses in bounds and eliminating proved invariant checks.

### Fixed

- Reject overriding a `final` field with an accessor on subclasses.

## formatter

### Added

- Formatting support for declared class invariants (`invariant`, `debug invariant`,
  and `static invariant` class members).

## verifier

### Added

- Verification and assumption of declared immutable and mutable `#`-private
  class invariants at constructors, method entries, mutating exits, throwing
  exits, re-entrant calls, and `await` suspension points.
