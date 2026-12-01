## cli

### Added

- `zena verify <paths...>` asks the static verifier whether the `ensures` clauses of the functions written in the files can fail. A clause that is not proved prints as `path:line:column: message` with the arguments that break it, and the command exits 1. `--verbose` prints the proved clauses too. This first version knows integer arithmetic and branches, and not what a loop or a call leaves behind.

## verifier

### Added

- `ClauseResult.path`, `line` and `column`: where a result's clause is written.
- `Verifier.includes` chooses the files whose functions are verified, so that a program's own files can be verified without the standard library's.
