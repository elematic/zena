## compiler

### Changed

- Imported WIT resources now render as `resource class` (`Own<T>` /
  `Borrow<T>` / `Unmanaged<T>`) by default for all WIT interfaces (including
  third-party packages), replacing the hardcoded `ownedResourceSpecifiers`
  allowlist; only `zenafx:host/*` remains temporarily on the legacy
  `Disposable` path pending `packages/zenafx-ui` migration.
- Exported (program-provided) WIT resources are now required to be
  `resource class`es. Synthesized export tables use `ResourceTable<R>` from
  `zena:wasi` (backed by `ResourceCell<R>`): constructors and `own<r>` results
  insert `Own<R>`, methods and `borrow<r>` parameters borrow via
  `ResourceTable.borrow`, `own<r>` parameters reclaim `Own<R>` via `take`, and
  destructors remove and dispose via `tryTake`.
- Concrete `resource class`es that do not declare or inherit
  `[Disposable.dispose]` now receive a default synthesized no-op release that
  marks the resource dropped (and releases any `Own` fields).
- `borrow<r>` inside aggregate types (`list<borrow<r>>`, `record` fields)
  renders as `Unmanaged<R>` instead of invalid `Borrow<R>`.

### Added

- `ResourceCell<T extends Resource>` in `zena:core` for holding a
  `resource class` instance in an unrestricted `Disposable` wrapper, loaning
  `Borrow<T>` via `borrow`, and returning `Own<T>` once via `take` / `tryTake`
  without exposing `Unmanaged<T>`.
- `ResourceTable<T extends Resource>` in `zena:wasi` for synthesized WIT export
  tables, backed by `ResourceCell<T>`.
- `plugin(value: Own<T>)` in `zena:extensions` wrapping a `resource class`
  plugin in a `ResourceCell<T>` for `loadExtension` / `loadTrustedExtension`.
