# watproto/wit (For AI Agents)

Shared extension-side WIT definitions for the `watproto` AT Protocol infrastructure stack:

- `pds.wit`: `watproto:pds@0.1.0` (`policy-extension`, `host-extension`).
- `appview.wit`: `watproto:appview@0.1.0` (`appview-indexer`, `appview-xrpc`, `appview-deriver`).
- `search.wit`: `watproto:search@0.1.0` (`search-extractor`).

## Constraints

- Keep types self-contained per interface (no separate types-only interface imports) so `zena:extensions` does not require dummy host resources.
- Avoid `stream<T>` and `future<T>` in extension boundaries until `zena:extensions` bridges them; use batched `list<...>` payloads.
- When changing an interface here, update the matching host-side WIT views in `packages/watproto/pds`, `packages/watproto/appview`, and `packages/watproto/search` — `--extension-wit` checks them at compile time.
