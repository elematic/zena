## verifier

### Added

- `ValueAnalysis` pre-filter in `Verifier` (`useValueAnalysis`, on by default)
  so contract clauses and traps already proved by fixed value-analysis rules
  skip SMT solver queries and, when every check in a function settles, skip
  translating the body to SMT formulas.
- Trap verification (`Verifier.checkTraps`, `TrapKind`, `TrapResult`) checking
  raw array index bounds and integer division/remainder safety (zero divisor
  and signed minimum overflow) for `--verify=strict`.
- Source-hashed proof records (`zena-proofs.json`, `ProofRecord`, `ProofStore`,
  `normalizeSource`, `proofHashFor`, `buildProofRecord`, `parseProofRecord`,
  `stringifyProofRecord`) keyed by normalized source and contract hashes, with
  `compilerVersion` and `solverLimit` stored as metadata so compiler upgrades
  do not invalidate dependency proofs.
- `Verifier.staticOnly`, `Verifier.onlyStaticFor`, `Verifier.trustStatic`, and
  `Verifier.recordedStaticLookup` for enforcing `static` clauses, trusting
  dependency proof records, and skipping uncached `static` obligations under
  `--trust-static`.

## cli

### Added

- `zena check --verify=strict` (and `"verify": "strict"` in
  `zena-package.json`) fails when any contract clause, explicit `as` refinement
  cast, or provable trap (raw array bounds, division by zero, or signed
  division overflow) remains unproved.
- `zena build --verify` (and `--verify=strict`) verifies reached clauses and
  refinement casts, fails on broken clauses or unproved `static` clauses, and
  passes proved pure verdicts into codegen check elimination while keeping
  dependency runtime checks unless `--replay` is passed.
- `--trust-static` on `zena check` and `zena build` skips the SMT solver on
  uncached `static` clauses, assumes them for the run, and prints the skipped
  obligations.
- Package `zena check --verify` writes `zena-proofs.json` beside
  `zena-package.json` on clean verification without `--trust-static`; builds
  and checks trust recorded dependency proofs for `static` clauses across
  compiler upgrades, and `--replay` (with `--verify`) ignores recorded proofs
  and re-runs the solver to confirm them.

## compiler

### Added

- `ProvedChecks` (`WasmModule.provedClauses` and `WasmModule.provedCasts`),
  `CompileSession.checkForBuild`, `CompileSession.emitChecked`, and
  `CompileSession.checkPackagePrograms` to omit verifier-proved runtime clauses
  and refinement casts from emitted WebAssembly.
- `ValueAnalysis.isTrapProvedSafe` and optional `allowGetterBody` and
  `collectGuards` parameters on `FunctionEffects` and `ValueAnalysis` for
  verifier pre-filtering.
- `OptionType.OptionalString` and `OptionConfig.implicitVal` in `zena:args` for
  optional `=`-valued options (`--opt` / `--opt=<val>`) that do not consume
  following positional arguments.

### Fixed

- `ValueAnalysis` now excludes `old(...)` pre-state expressions of unrun
  (`static`/`debug`) clauses from narrowing body paths, and `constantOf` in
  `codegen/verification.zena` now matches `isWasmConstGlobalInit` for negated
  constant literals.

## package-manager

### Added

- Optional `"verify": "default" | "strict"` field in `zena-package.json`
  manifests, and automatic inclusion of root `zena-proofs.json` in published
  package archives.
