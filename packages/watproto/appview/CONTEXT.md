# watproto/appview (For AI Agents)

`packages/watproto/appview` implements the reusable AT Protocol AppView host plumbing (`IndexStore`, `ScopedIndexStore`, `RecordCache`, `DerivedCache`, `AppViewHost`) and host-side WIT (`wit/appview-host.wit`) matching `../wit/appview.wit`.

- `src/store.zena` — `IndexStore`, `MemoryIndexStore`, `ScopedIndexStore`.
- `src/cache.zena` — `CachedRecord`, `RecordCache`, `DerivedArtifact`, `DerivedCache`.
- `src/host.zena` — `AppViewHost` helpers and collection matching.
- `wit/appview-host.wit` — host-side WIT checked with `--extension-wit ../wit/appview.wit`.
- `test/appview_test.zena` — unit tests and full `zena:extensions` integration tests for `appview-indexer`, `appview-xrpc`, and `appview-deriver`.
