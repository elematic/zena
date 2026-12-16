## pds

### Added

- Pluggable `WritePolicy` hooks (`pds/policy`) checked before record writes and blob uploads, with a host WIT view (`packages/watproto/pds/wit/pds-host.wit`) for loading compiled `watproto:pds` Wasm policy extensions via `zena:extensions`.
- Sequenced in-memory `CommitLog` attached via `Pds.attachCommitLog()` for live commit listeners and cursor-based polling.

### Changed

- Removed `package-manager` from `packages/watproto/pds` dependencies so the PDS has no Zena-registry-specific dependency.

## appview

### Added

- `packages/watproto/appview` (`watproto-appview`): reusable AppView host with `ScopedIndexStore`, `RecordCache`, `DerivedCache`, and `watproto:appview@0.1.0` WIT host views for indexer, XRPC, and deriver Wasm extensions.

## search

### Added

- `packages/watproto/search` (`watproto-search`): local-first BM25 full-text, facet, and backlink search engine with `watproto:search@0.1.0` WIT host views for Wasm document extractors.

## package-manager

### Added

- `checkComponent` and `validateComponentRelease` in `package-manager/validate` to validate component-only releases without requiring a Zena source archive.
