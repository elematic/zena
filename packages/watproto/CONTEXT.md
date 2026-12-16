# watproto (For AI Agents)

`packages/watproto/` holds the nested Zena packages for the WebAssembly-extensible AT Protocol stack ([docs/design/atproto/README.md](../../docs/design/atproto/README.md)). Each component lives in its own subdirectory with its own `zena-package.json`, `README.md`, `CONTEXT.md`, and `CLAUDE.md`.

Read the nearest sub-package `CONTEXT.md` or `DEVELOPMENT.md` before editing:

- [`packages/watproto/atproto/DEVELOPMENT.md`](./atproto/DEVELOPMENT.md) — core AT Protocol libraries (`zena-lang:atproto`: DAG-CBOR, CID, CAR, MST, crypto, identity, PLC, OAuth, XRPC).
- [`packages/watproto/wit/CONTEXT.md`](./wit/CONTEXT.md) — shared `watproto:*` extension-side WIT interfaces (`pds.wit`, `appview.wit`, `search.wit`).
- [`packages/watproto/pds/CONTEXT.md`](./pds/CONTEXT.md) — the PDS (`pds`), ported from `pds.js`, managed accounts, and `watproto:pds` Wasm policy extensions.
- [`packages/watproto/appview/CONTEXT.md`](./appview/CONTEXT.md) — reusable AppView host (`watproto-appview`) for `watproto:appview` indexer, XRPC, and deriver Wasm plugins.
- [`packages/watproto/search/CONTEXT.md`](./search/CONTEXT.md) — local-first BM25, facet, and backlink search host (`watproto-search`) for `watproto:search` Wasm extractors.

## Adding a new sub-package

When adding a new package under `packages/watproto/<name>`:

1. Give it a `zena-package.json`, `README.md`, `CONTEXT.md`, and `CLAUDE.md` containing `@./CONTEXT.md`.
2. Register `packages/watproto/<name>` in the root `zena-package.json` under `workspace.packages` and wire its `:test` target into `scripts.test:others`.
3. Add a unit entry in `.changes/config.json` with `"dir": "packages/watproto/<name>"` if it carries a changelog.
4. Keep WIT definitions under the `watproto:` placeholder namespace (`docs/design/atproto/README.md`).
