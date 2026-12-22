## zebra

### Added

- `ZEBRA_TIMINGS=<file>` makes a build write each step's result, start, duration and work time to that file as JSON. The `zebra/timings` library reads the file and summarizes one build against earlier ones, and `dev/timings-summary.zena` prints that summary as Markdown.

## cli

### Added

- `zena test --compile` prints the time each file took to compile, which the test runner counts as part of the work time of the file's `zena:test` step.
