## workflow

### Added

- Tree-structured `concurrencyGroups` in `Engine`, where a parent group's limit bounds the combined concurrency of itself and its descendants, with bottom-up permit acquisition.

## zebra

### Added

- `concurrencyGroups` configuration in `zebra.json` and `zena-package.json`, per-script `concurrencyGroup` selection, and `ZEBRA_GROUP_<NAME>` environment overrides.

## cli

### Changed

- `zena test` and `zena build` coordinate concurrent compile and test permits through Zebra's `concurrencyGroups`.
