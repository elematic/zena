# watproto (For AI Agents)

`packages/watproto/` holds the nested Zena packages for the WebAssembly-extensible AT Protocol stack ([docs/design/atproto/README.md](../../docs/design/atproto/README.md)). Each component lives in its own subdirectory with its own `zena-package.json`, `README.md`, `CONTEXT.md`, and `CLAUDE.md`.

Read the nearest sub-package `CONTEXT.md` or `DEVELOPMENT.md` before editing:

- [`packages/watproto/atproto/DEVELOPMENT.md`](./atproto/DEVELOPMENT.md) — core AT Protocol libraries (`zena-lang:atproto`: DAG-CBOR, CID, CAR, MST, crypto, identity, PLC, OAuth, XRPC).
- [`packages/watproto/pds/CONTEXT.md`](./pds/CONTEXT.md) — the PDS (`pds`), ported from `pds.js`, and its managed accounts.

## Adding a new sub-package

When adding a new package under `packages/watproto/<name>`:

1. Give it a `zena-package.json`, `README.md`, `CONTEXT.md`, and `CLAUDE.md` containing `@./CONTEXT.md`.
2. Register `packages/watproto/<name>` in the root `zena-package.json` under `workspace.packages` and wire its `:test` target into `scripts.test:others`.
3. Add a unit entry in `.changes/config.json` with `"dir": "packages/watproto/<name>"` if it carries a changelog.
4. Keep WIT definitions under the `watproto:` placeholder namespace (`docs/design/atproto/README.md`).
