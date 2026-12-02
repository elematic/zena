## compiler

### Added

- `@signal` field decorator in `zena:signals`, storing values directly on the host instance and allocating a `Tracker` lazily on the first tracked read.

### Fixed

- Reachability now discovers types and traverses dependencies per decorator application when a generic field decorator is applied to multiple fields of different types on one class.
