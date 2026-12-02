## zebra

### Added

- Extensible `RuleRegistry` and a declarative `zena:build` rule for single- and multi-entry Zena builds, deriving inputs, outputs, and `:source` dependencies automatically.
- Declarative `ts:build` rule deriving inputs, outputs, and `extends` chains from `tsconfig.json`.
- Declarative `rust:build` rule deriving inputs, artifacts, workspace roots, and transitive path dependencies from `Cargo.toml`.

## cli

### Added

- In-process execution of declarative `zena:build` steps through shared `CompileSession` batches.
