## zebra

### Fixed

- A write of a package's `.zebra/state.json` that fails part way, as on a full disk, no longer leaves half a file: the file is written beside itself and renamed into place.
- A `state.json` that cannot be read no longer stops every run with `Unterminated string`. The run prints a warning that names the file and goes on without its records, so that package's scripts are restored from the cache or run again.
