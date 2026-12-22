## compiler

### Added

- Built-in `@transparent` decorator on concrete `readonly` top-level functions,
  concrete `readonly` class and extension-class methods (including `static readonly`),
  and concrete non-`mutating` getters (without setters) to expose their bodies
  across package boundaries without repeating them in `spec ensures`.
- Static validation rejecting `@transparent` on non-`readonly` functions or
  methods, `mutating` getters, setters, `declare`/`abstract` declarations,
  interface signatures, constructors, fields, classes, variables, and
  `async`/`gen` functions or methods.
- Encapsulation and body-shape checks requiring `@transparent` bodies to be
  a single `return <expr>;` (or expression body), rejecting `#`-private member
  accesses inside `@transparent` bodies, and enforcing read-only purity
  obligations for `@transparent` non-`mutating` getters. Generated API
  documentation (`zenadoc`) and IDE hover render `@transparent` declarations
  as a synthesized `spec ensures (result == (<expr>))` clause and omit
  `@transparent`.
- `@transparent` annotations on `BoundedRange.contains`, `FromRange.contains`,
  `ToRange.contains`, and `FullRange.contains` in `zena:core`, with constructor
  field `spec ensures` clauses so callers prove range membership across the
  `zena:core` boundary.

## verifier

### Added

- Cross-package body unfolding in `Verifier` (`#readableBody` and `ValueAnalysis`
  getter summaries) for callees marked `@transparent`, while keeping
  non-`@transparent` dependency bodies opaque.
- Proof-record hashing in `proofHashFor` (`zena-proofs.json`) now hashes the
  full normalized body of `@transparent` callees (including cross-package and
  `zena:` stdlib callees) so editing a dependency's `@transparent` body
  invalidates downstream proof records.

## formatter

### Added

- Printing of leading decorators on top-level `function` and module accessor
  declarations.
