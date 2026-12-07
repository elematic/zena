## cli

### Changed

- Compile caches (`zena run`, `zena test`, `zena bench`) now store immutable content-addressed modules under `blobs/<sha256>.wasm` (with sibling `.cwasm` files) and portable dependency entries under `entries/<stem>_<slot>.deps` keyed by canonical paths and content hashes.
- Under `ZENA_PROJECT_CACHE`, linked Git worktrees automatically share `<git-common-dir>/zena-cache/` for compiled modules and fetched packages while keeping `.zena/tmp` per-checkout (`ZENA_LOCAL_CACHE` forces per-checkout `.zena/`).
- Added throttled LRU pruning (`ZENA_CACHE_MAX_MB`, default `2048`, `0` to disable) that evicts oldest blob groups (`.wasm`, `.cwasm`, `.lock`), dangling entries, and legacy flat cache files.
