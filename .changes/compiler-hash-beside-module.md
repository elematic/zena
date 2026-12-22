## cli

### Changed

- The first `zena run` or `zena test` with a new cache directory no
  longer reads and hashes the compiler again, which took about as long
  as compiling a small program. The hash is kept in a file beside the
  compiler module, `zena.wasm.sha256`, for every cache directory to use.
