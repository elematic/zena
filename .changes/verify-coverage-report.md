## verifier

### Added

- Verification coverage report module (`report.zena`: `VerificationReport`,
  `SafetyObligations`, `ProverBreakdown`, `AnalysisReach`,
  `BuildCheckElimination`, `ApiSpecCoverage`, `Ratio`, `computeReport`,
  `emptyReport`, `formatReportText`, `formatReportJson`) reporting SPARK
  Silver safety obligations, prover breakdown, analysis reach, and
  informational public API specification coverage without collapsing axes
  into one percentage.

## cli

### Added

- `--report[=text|json]` on `zena check --verify` and `zena build --verify`
  to print a verification coverage report (collecting trap statistics even
  without `--verify=strict` without turning unproved traps into faults, and
  reporting runtime checks eliminated vs kept on `zena build --verify`).
