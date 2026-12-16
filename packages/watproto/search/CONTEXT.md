# watproto/search (For AI Agents)

`packages/watproto/search` provides a pure-Zena BM25 + facet + backlink search index (`SearchIndex`) and host WIT (`wit/search-host.wit`) matching `../wit/search.wit` (`watproto:search@0.1.0`).

- `src/tokenize.zena` — identifier-aware tokenizer (splits camelCase, kebab-case, dots, slashes, colons).
- `src/index.zena` — `SearchIndex`, `SearchDoc`, `SearchQuery`, `SearchHit`, `FacetFilter`, backlink reverse index.
- `wit/search-host.wit` — host-side WIT view checked with `--extension-wit ../wit/search.wit`.
- `test/search_test.zena` — unit tests and Wasm `zena:extensions` integration test (`test/fixtures/sample-extractor.zena` + `test/fixtures/search-host.zena`).
