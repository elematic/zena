## compiler

### Changed

- **Breaking:** Renamed the non-runtime contract clause modifier from `static`
  to contextual `spec` (`spec requires`, `spec ensures`, `spec invariant`,
  `spec assert`), avoiding visual collision between class invariants and
  `static` class members. `spec` remains available as an ordinary identifier
  everywhere else.
- Renamed `ContractMode.Static` to `ContractMode.Spec` and updated AST JSON
  output (`"mode": "spec"`), formatter output, and purity diagnostics
  (`A 'spec ...' condition ...`).

## verifier

### Changed

- Renamed `Verifier.staticOnly`, `Verifier.onlyStaticFor`,
  `Verifier.trustStatic`, `Verifier.recordedStaticLookup`,
  `ClauseResult.isTrustedStatic`, `hasStaticClauses`, and
  `collectStaticClauses` to `specOnly`, `onlySpecFor`, `trustSpec`,
  `recordedSpecLookup`, `isTrustedSpec`, `hasSpecClauses`, and
  `collectSpecClauses`.
- Updated `zena-proofs.json` clause mode strings from `"static"` to `"spec"`.

## cli

### Changed

- **Breaking:** Renamed `--trust-static` on `zena check` and `zena build` to
  `--trust-spec`.
