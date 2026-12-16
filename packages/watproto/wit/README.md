# watproto WIT Definitions

Shared WebAssembly Component Model WIT interfaces for Wasm-extensible AT Protocol services ([docs/design/atproto/README.md](../../../docs/design/atproto/README.md)):

- `pds.wit` (`watproto:pds@0.1.0`) — PDS write-policy and commit-listener extensions.
- `appview.wit` (`watproto:appview@0.1.0`) — AppView indexer, XRPC handler, and deriver plugins.
- `search.wit` (`watproto:search@0.1.0`) — Search document extractor plugins.

Records cross component boundaries as raw DAG-CBOR bytes so hosts stay independent of Lexicon schemas. Each WIT file keeps its interface types self-contained so extensions only import capabilities they actually invoke under `zena:extensions`.
