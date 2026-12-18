## cli

### Added

- `zena check --verify [paths...]` type-checks and then asks the static
  verifier whether contract clauses can fail. With `--verify`,
  `--verbose` prints the proved and unproved clauses too.

### Removed

- **Breaking:** the `zena verify` command. Write `zena check --verify`,
  which takes the same paths and options and prints the same report.
