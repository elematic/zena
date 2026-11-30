# Development

## Layout

```
zena-package.json      Package manifest
src/                   Zena library sources
test/                  Unit and interop tests (*_test.zena)
  fixtures/            Known-answer test vectors
```

The known-answer vectors under `test/fixtures/interop` are copied from [bluesky-social/atproto-interop-tests](https://github.com/bluesky-social/atproto-interop-tests) (CC0); `test/fixtures/interop/README.md` records the commit.

## Running Tests

From the repository root:

```sh
./target/release/zena run ./packages/watproto/atproto:test
```

Or run a test file directly with `zena`:

```sh
./target/release/zena test packages/watproto/atproto/test/cbor_test.zena
```
