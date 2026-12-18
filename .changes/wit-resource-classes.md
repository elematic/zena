## compiler

### Changed

- Imported WIT resources now render as `resource class` (`Own<T>` /
  `Borrow<T>` / `Unmanaged<T>`) by default for all WIT interfaces (including
  third-party packages), replacing the hardcoded `ownedResourceSpecifiers`
  allowlist; only `zenafx:host/*` remains temporarily on the legacy
  `Disposable` path pending `packages/zenafx-ui` migration.
- Exported (program-provided) WIT resources are now required to be
  `resource class`es. Synthesized export tables store `Unmanaged<R> | null`,
  constructors and `own<r>` results consume `Own<R>` via `disown`, `borrow<r>`
  parameters borrow via `withBorrow`, `own<r>` parameters return `Own<R>` via
  `adopt`, and destructors adopt and dispose.
- `borrow<r>` inside aggregate types (`list<borrow<r>>`, `record` fields)
  renders as `Unmanaged<R>` instead of invalid `Borrow<R>`.

### Added

- `withBorrow<T extends Resource, scoped R>(value: Unmanaged<T>, fn)` in
  `zena:core` for checked borrowing of disowned resources without mutating
  lifecycle state.
- `PluginHandle`, `TypedPlugin<T extends Resource>`, and `plugin(value: Own<T>)`
  in `zena:extensions` for registering `resource class` plugin objects with
  `loadExtension` / `loadTrustedExtension`.
