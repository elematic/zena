## cli

### Changed

- `zena test` caps and pools `CompileSession` batches across concurrent `zena:test` steps (default 10 files per worker, configurable via `ZENA_TEST_COMPILE_BATCH`), pipelining test runs as each batch finishes.
