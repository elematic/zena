## compiler

### Added

- Template literal types (`` `/${String}` ``, `` `${HttpMethod} /${String}` ``, `` `v${u32}.${u32}` ``): parsing, AST, AST JSON, canonical normalization with a 256-member distribution cap, decimal-inclusion and DP subtyping, union subsumption, erasure to `String` (sharing generic specializations with `String`), and composition with `where`, `distinct`, and `opaque`.
- Template literal type synthesis from untagged template literal expressions and string `+` concatenation, enum value formatting in template literals, `let` vs unannotated `var` widening with initial flow tracking, array literal widening, and generic inference widening.
- Sound runtime matching for template literal types and string-pattern unions in `is`, `as` (throwing `ContractError` on failure and checking string literals at compile time), `match` patterns, and `--host-refinements` (`refuse`, `check`, `trust`), backed by zero-allocation canonical integer slice matchers in `zena:core`.
- Control-flow narrowing from `startsWith`, `endsWith`, `contains` (accounting for prefix/suffix overlap), `==`/`!=`, `!isEmpty`, and `utf8.length` bounds under `#keepsRefinement` mutability rules.
- Value analysis seeding of UTF-8/UTF-16/code-point length bounds, `graphemes.count() >= 1`, `!isEmpty`, and prefix/suffix/substring facts from template literal types.

## formatter

### Added

- Formatting support for template literal type annotations in type positions and `match` patterns.

## lint

### Changed

- Recognize template literal types, string literal types, and string-pattern unions as strings in lint rules.

## zenadoc

### Added

- Documentation rendering support for template literal type annotations.

## verifier

### Added

- Static verification of length, `!isEmpty`, prefix/suffix/substring, and template literal cast obligations derived from template literal types.
