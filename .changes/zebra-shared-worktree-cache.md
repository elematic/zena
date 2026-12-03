## zebra

### Added

- Content-addressed build outputs (`blobs/` and per-step manifests) are shared across linked Git worktrees automatically under `<git-common-dir>/zebra-cache/`, and can be pointed at any directory with `ZEBRA_CACHE_DIR`. Per-checkout state (`state.json`, `hashes.json`, and `plans/`) stays inside each worktree.

### Fixed

- Temporary files written by `DiskCache` and `GitHubActionsCache` now include a per-instance random nonce so parallel builds across worktrees do not collide on temp paths.
