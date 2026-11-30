# Development

`packages/watproto/pds` is padstone, the PDS the Zena project's App View ([`packages/registry`](../../registry)) keeps its accounts on ([docs/design/package-manager.md](../../../docs/design/package-manager.md), "Managed accounts"). [docs/design/pds.md](../../../docs/design/pds.md) describes the reference implementation (`pds.js`, whose license is in `LICENSE-pds-js`), what is still missing, and the order of the work. The atproto libraries it is built on are in [`packages/watproto/atproto`](../atproto).

## Layout

```
zena-package.json      Package manifest
src/                   Zena library sources and server entry point (main.zena)
  xrpc/                com.atproto.* XRPC route handlers
test/                  Unit and conformance tests (*_test.zena)
  emulator/            Firestore emulator conformance tests
```

## Commands

From the repository root:

```sh
./target/release/zena run ./packages/watproto/pds:test               # its tests, through Zebra
./target/release/zena run ./packages/watproto/pds:test:emulator      # the storage tests against the Firestore emulator
./target/release/zena test "packages/watproto/pds/test/*_test.zena"
./target/release/zena run packages/watproto/pds/src/main.zena        # padstone alone, on $PORT, default 2583
```
