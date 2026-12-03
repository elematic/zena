## zebra

### Added

- Output manifests record whether an output file is executable (`"executable": true`) and `DiskCache` restores the executable permission bit before renaming restored outputs into place.

## cli

### Changed

- Unbundled `zena` binaries resolve their fallback checkout relative to the executable's path (`current_exe()`) before falling back to `CARGO_MANIFEST_DIR`, so a cached `target/release/zena` binary works across Git worktrees.
