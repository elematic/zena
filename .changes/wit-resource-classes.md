## compiler

### Changed

- Imported WIT resources now render as `resource class` (`Own<T>` /
  `Borrow<T>` / `Unmanaged<T>`) by default for all WIT interfaces (including
  third-party packages), replacing the hardcoded `ownedResourceSpecifiers`
  allowlist; only `zenafx:host/*` remains temporarily on the legacy
  `Disposable` path pending `packages/zenafx-ui` migration.
- Exported (program-provided) WIT resources are now required to be
  `resource class`es. Synthesized export tables use `ResourceTable<R>`
  (encapsulating `Unmanaged<R>` internally): constructors and `own<r>` results
  insert `Own<R>`, methods and `borrow<r>` parameters borrow via
  `ResourceTable.withBorrow`, `own<r>` parameters reclaim `Own<R>` via `take`,
  and destructors remove and dispose via `tryTake`.
- `borrow<r>` inside aggregate types (`list<borrow<r>>`, `record` fields)
  renders as `Unmanaged<R>` instead of invalid `Borrow<R>`.

### Added

- `ResourceTable<T extends Resource>` in `zena:core` for storing `Own<T>`
  instances by integer slot id and loaning `Borrow<T>` via `withBorrow` without
  exposing `Unmanaged<T>` to callers.
- `PluginHandle` and `plugin(value: Own<T>)` in `zena:extensions` for
  registering `resource class` plugin objects with `loadExtension` /
  `loadTrustedExtension`.
