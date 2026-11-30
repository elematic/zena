# watproto

WebAssembly-extensible [AT Protocol](https://atproto.com) components written in Zena, targeting WASI 0.3+ and the `watproto:` WIT interfaces.

See [docs/design/atproto/README.md](../../docs/design/atproto/README.md) for the high-level architecture. This directory keeps each AT Protocol component in its own Zena package so the whole directory can move to a standalone repository once Zena stabilizes.

## Packages

- [`atproto`](./atproto) — AT Protocol core libraries: data model, DAG-CBOR, CIDs, CAR, MST, repositories and proofs, keys and signatures, identity/PLC, OAuth, service auth, sessions, and XRPC (`zena-lang:atproto`).
- [`pds`](./pds) — Multi-tenant AT Protocol PDS (ported from `pds.js`) with managed accounts, Firestore/Cloud Storage and in-memory backends, and the future host for `watproto:pds` Wasm extensions.
