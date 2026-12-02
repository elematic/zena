## compiler

### Added

- Node literals (`Type<T>(args) { ... }`), binding expressions (`$(expr)`), and decorated expressions (`@tag expr`), with staged tagged lowering and untagged construction via `Builder.construct` and `Builder.entry` symbols in `zena:core` (including `key => value` entries).

## formatter

### Added

- Formatting support for node literals, binding expressions, and decorated expressions.
