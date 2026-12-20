# WebAssembly-Extensible AT Protocol Architecture

## Status

- **Status**: Proposed high-level design.
- **Date**: 2026-11-29
- **Scope**: Shared architecture for AT Protocol infrastructure and client systems extended with WASI 0.3+ WebAssembly components, distributed through the generalized package manager.
- **Repository note**: This work lives under `docs/design/atproto/` while the Zena language and standard library are still changing quickly, so everything can be refactored together. The AT Protocol packages and design documents will move to a repository of their own once Zena stabilizes.

## Documents

- **[infrastructure.md](./infrastructure.md)** — Wasm-extensible AT Protocol services: customizable PDSes, universal AppViews, programmable relays with declarative fast paths, modular search indexers, verifiable transparency logs, labelers, feed generators, test and policy PLC directories, and Spaces authorities.
- **[portable-compute.md](./portable-compute.md)** — On-protocol portable computation: execution sites, content-addressed pure functions and receipts, WASI 0.3 stream pipelines, schema migration lenses, CRDT merges, interactive records, and portable bots.
- **[zenafx-browser.md](./zenafx-browser.md)** — ZenaFX as an AT Protocol application browser: resolving `at://` locations, discovering and verifying viewer components, capability isolation, and mapping AT Protocol blobs and packages onto ZenaFX assets.
- **[filesystem.md](./filesystem.md)** — AT Protocol as a virtual filesystem and shell: namespace layout, a `wasi:filesystem@0.3.0` implementation for running WASI CLI components directly against repositories, and mounting the same namespace into a Wasm-compiled Linux kernel in a browser tab.

Existing documents that remain in `docs/design/` and feed into this architecture:

- **[pds.md](../pds.md)** — The Zena PDS (`packages/watproto/pds`), its storage ports, and its milestones.
- **[pds-extensions.md](../pds-extensions.md)** — Host and account extensions on the PDS, write policies, commit events, and extension storage.
- **[package-manager.md](../package-manager.md)** — On-protocol packages, `component` artifacts, attestations, and the C2SP `tlog-tiles` checksum log.
- **[components/runtime-components.md](../components/runtime-components.md)** — `zena:extensions`, long-lived extension instances, plugin kinds, resource proxies, and isolation in `zena-runtime`.
- **[zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md)** — URL navigation, chrome, and content-addressed asset manifests in ZenaFX.

## Overview

Zena's package manager (`packages/package-manager`, `packages/watproto/pds`, `packages/registry`) uses AT Protocol accounts to represent non-human objects: scopes, organizations, teams, packages, and automation bots. Its PDS (`packages/watproto/pds`) enforces delegation for managed accounts and restricts which Lexicon collections each account kind may write, preventing package accounts from becoming automated spam vectors.

Those package-registry rules are one specific policy over a standard PDS. The same split — a general AT Protocol host paired with WebAssembly components that supply domain policy, indexing, filtering, or rendering — applies across the rest of the protocol stack:

- A **PDS** loads policy, route, and validation components for the host or for individual accounts (for example, a collaborative document system where each document is an account with write validation).
- An **AppView** loads indexer, XRPC handler, and viewer components so one deployment can index, query, and render any Lexicon it has components for.
- A **Relay** combines indexed declarative filters with Wasm filter and transform components, delivering batched updates over HTTP to clients that cannot hold open a full firehose WebSocket.
- **Firehose consumers** split the shared ingestion, backfill, and storage plumbing from per-Lexicon Wasm logic, covering both custom search services and verifiable CID transparency logs.
- **Auxiliary services** — labelers, feed generators, test or policy-enforcing PLC directories, and Spaces authorities — follow the same host-plus-component pattern.
- **Client runtimes** — a ZenaFX graphical browser, a WASI shell, or a Wasm-compiled Linux kernel — fetch and run components directly off AT Protocol repositories to inspect, transform, and edit records locally.

Every extension interface in this design uses the WebAssembly Component Model, WIT, and WASI 0.3 (`async func`, `stream<T>`, `future<T>`, and `resource`). Targeting the Component Model keeps the host and its plugins language-independent: hosts can be written in Zena while plugins are written in Zena, Rust, Go, TypeScript, or any other language that compiles to WASI 0.3 components.

## On-protocol component distribution

Zena's package manager already defines a `component` artifact kind on AT Protocol release records ([package-manager.md](../package-manager.md#artifacts)):

- A release record lives in the package account's AT Protocol repository, signed by the repository's key.
- A `component` artifact carries the component binary (as one blob or an ordered list of part blobs for artifacts over 5 MB), its cryptographic CID, the WIT `world` it targets, and its WIT text as a separate small blob so hosts can inspect the interface before downloading the binary.
- A public, append-only checksum log in C2SP `tlog-tiles` format records each release's CIDs only after the package's threshold of maintainers have attested it, and detects subsequent mutations by any PDS.

Generalizing the package manager from Zena source packages to arbitrary Wasm components requires small changes to validation and manifest metadata: allowing releases whose primary artifact is a `component` (with no Zena source archive) and recording WIT package dependencies and required capability hints in the release metadata.

Once generalized, every host in this architecture loads extensions through one resolution pipeline:

```mermaid
flowchart LR
  ref["Component ref (DID + version or CID)"] --> resolve["Resolve DID & fetch release record"]
  resolve --> verify["Verify CID against checksum log & labels"]
  verify --> check["Inspect WIT blob & world compatibility"]
  check --> fetch["Fetch component blob(s) & check CID"]
  fetch --> compile["AOT compile & cache by (CID, engine)"]
  compile --> inst["Instantiate with explicit capability bindings"]
```

1. **Address by DID + version or by CID.** Operator configurations and lockfiles pin a release's DID, version, and artifact CID. Dynamic lookups (such as discovering a viewer for an unfamiliar Lexicon) resolve candidates through an indexer and select one using client trust heuristics, then verify its CID against the checksum log.
2. **Pre-flight WIT check.** Because the WIT text is stored as a separate small blob, a host checks that the component targets the expected world and imports only interfaces the host is willing to bind before downloading a multi-megabyte binary.
3. **Content-addressed compilation cache.** Compiled native code (`.cwasm` in Wasmtime) is keyed by `(component_cid, engine_version, engine_flags)`. Two tenants, accounts, or services running the same component share one compiled artifact on disk or in object storage while keeping separate runtime stores and state.

### Component discovery and Lexicon mapping

Any account can publish a component for any Lexicon — a third-party viewer for `app.bsky.feed.post`, an indexer for a community schema, or a VFS projector for a document format. Discovery does not depend on a single central registry or exclusively on the Lexicon's original author:

1. **On-protocol self-advertisement.** A component's package or release records advertise which WIT worlds it implements and which Lexicon NSIDs or prefixes it handles (for example, `watproto:browser/zenafx-atproto-app` handling `com.whtwnd.blog.*`).
2. **Indexing.** An AppView or component-directory indexer consumes those advertisement records alongside checksum-log status, moderation labels, and social records (such as likes and endorsements), answering queries for all components claiming to handle a given `(world, collection)`.
3. **Client-side selection heuristics.** Clients and universal hosts combine several signals to pick a component:
   - **User pins.** Explicit per-Lexicon or per-prefix overrides always win.
   - **Signer and ownership preference.** Clients can prefer official components signed or owned by designated accounts — for example, the Lexicon's authority DID, an organization the user trusts, or accounts in the user's social graph.
   - **Safety filters.** Components missing from the configured checksum log or flagged by subscribed moderation/security labelers are excluded.
   - **Community signals.** Remaining candidates are ranked by likes, endorsements, and other indexer-supplied signals, prompting the user before running an unfamiliar component that does not meet an auto-trust rule.

## Shared `watproto` WIT layer

Lexicons change independently of hosts and runtimes. Encoding individual Lexicon schemas as WIT records would couple every host build to the Lexicons it handles. Following [pds-extensions.md](../pds-extensions.md#loading-extensions), records cross component boundaries as raw DAG-CBOR bytes (`list<u8>`), which AT Protocol hosts already hold because a record's CID is the hash of its DAG-CBOR encoding. Each component decodes the collections it understands with its own AT Protocol library (`packages/watproto/atproto` in Zena).

All WIT packages in these documents use `watproto:` as a working placeholder namespace. Keeping `zena` out of the namespace reflects that the interfaces are language-independent, and using a placeholder avoids prematurely claiming `atproto:`.

A small shared WIT package, `watproto:core@0.1.0`, provides the primitive types and common host capabilities that all services reuse.

```wit
package watproto:core@0.1.0;

interface types {
  type did = string;
  type handle = string;
  type nsid = string;
  type rkey = string;
  type cid = string;
  type at-uri = string;
  type dag-cbor = list<u8>;

  record record-ref {
    repo: did,
    collection: nsid,
    rkey: rkey,
    cid: cid,
  }

  record record-data {
    ref: record-ref,
    value: dag-cbor,
  }

  variant write-op {
    create(record-data),
    update(record-data),
    delete(record-ref),
  }

  record commit-event {
    seq: u64,
    repo: did,
    rev: string,
    commit-cid: cid,
    since: option<string>,
    time: string,
    ops: list<write-op>,
  }

  record blob-ref {
    cid: cid,
    mime-type: string,
    size: u64,
  }

  record xrpc-error {
    status: u16,
    name: string,
    message: string,
  }
}

interface repo-read {
  use types.{did, nsid, rkey, cid, record-data, xrpc-error};

  get-record: async func(
    repo: did,
    collection: nsid,
    rkey: rkey,
  ) -> result<option<record-data>, xrpc-error>;

  list-records: async func(
    repo: did,
    collection: nsid,
    cursor: option<string>,
    limit: u32,
  ) -> result<tuple<list<record-data>, option<string>>, xrpc-error>;

  get-blob: async func(
    repo: did,
    blob: cid,
  ) -> result<stream<u8>, xrpc-error>;

  get-blob-range: async func(
    repo: did,
    blob: cid,
    offset: u64,
    length: u64,
  ) -> result<list<u8>, xrpc-error>;
}

interface identity {
  use types.{did, handle, xrpc-error};

  resolve-handle: async func(handle: handle) -> result<option<did>, xrpc-error>;
  resolve-did-doc: async func(did: did) -> result<option<list<u8>>, xrpc-error>;
}

interface kv-store {
  record kv-entry {
    key: string,
    value: list<u8>,
  }

  resource txn {
    get: async func(key: string) -> result<option<list<u8>>, string>;
    put: async func(key: string, value: list<u8>) -> result<_, string>;
    create-if-absent: async func(key: string, value: list<u8>) -> result<bool, string>;
    delete: async func(key: string) -> result<_, string>;
    commit: async func() -> result<_, string>;
  }

  get: async func(key: string) -> result<option<list<u8>>, string>;
  put: async func(key: string, value: list<u8>) -> result<_, string>;
  delete: async func(key: string) -> result<_, string>;
  scan: async func(prefix: string, limit: u32) -> result<list<kv-entry>, string>;
  begin: func() -> own<txn>;
}
```

Three design choices shape this shared layer:

- **Asynchronous by default.** Every I/O interface uses WASI 0.3 `async func` and `stream<u8>` / `stream<T>`. Blocking calls would stall the host's event loop and prevent re-entrant callbacks from an extension into a Zena host ([components/runtime-components.md](../components/runtime-components.md#calls-back-into-the-program)).
- **Explicit capability scoping.** A `repo-read` import given to a PDS account extension only resolves records belonging to that account and rejects any other `repo` DID. The same WIT interface given to an AppView plugin resolves across cached or networked PDSes according to the AppView's policy. The interface shape stays uniform while the host binds a scoped object per installation.
- **Standard WASI where it already fits.** HTTP handlers and outgoing requests use `wasi:http@0.3.0`, clocks use `wasi:clocks@0.3.0`, randomness uses `wasi:random@0.3.0`, and virtual filesystems use `wasi:filesystem@0.3.0`. Custom `watproto:*` interfaces are introduced only for protocol-specific concepts such as commits, CIDs, repository reads, and scoped storage.

## Execution sites and trust boundaries

The same underlying question appears across every idea in this design: given a small Wasm component stored on AT Protocol, where does it execute, what data can it read or write, and who pays for its compute?

| Execution site               | Host                                              | Data in scope                                                            | Latency and resource budget                                                    | Who installs components                              |
| ---------------------------- | ------------------------------------------------- | ------------------------------------------------------------------------ | ------------------------------------------------------------------------------ | ---------------------------------------------------- |
| Storage edge                 | PDS                                               | One account (or all accounts for host extensions), private blobs, Spaces | Synchronous on write path; tight CPU and memory limits                         | Host operator; individual accounts or orgs           |
| Stream edge                  | Relay / event router                              | Firehose commit stream, optional identity cache                          | Microseconds per event on fast path; bounded per-event budget for Wasm filters | Relay operator; subscribing clients (within quota)   |
| Aggregation edge             | AppView, Search Indexer, Transparency Log         | Global or filtered network history, secondary indexes, Merkle log state  | Background indexing plus per-request XRPC/page latency                         | Service operator; multi-tenant workspaces            |
| Identity and moderation edge | Labeler, Feed Generator, PLC Directory            | Firehose events, PLC operation logs, viewer context                      | Event-driven or per-feed-request; signing keys held strictly by host           | Service operator; users choosing labelers or feeds   |
| Client edge                  | ZenaFX (`zfx` / `zenafx-web`), CLI, Browser / VFS | User's local cache, fetched public records, OAuth-delegated writes       | Interactive frame budget or local CLI budget; user pays compute                | End user (explicit install or trust-gated discovery) |

Two security invariants hold across every site:

1. **The host holds all private keys and credentials.** A component never receives repository signing keys, PLC rotation keys, OAuth client secrets, or database credentials. When a component is authorized to sign a label, commit a record, or submit a PLC operation, it returns a proposed payload or calls a host-provided capability that checks policy and signs on its behalf.
2. **Default-deny import binding.** Every component runs with a strict binding list (`zena:extensions`'s `load`, never `load-trusted` for third-party code). Any import absent from the host's allow list fails load before instantiation.

## Runtime model and prerequisites

Zena's `zena-runtime` already implements much of the extension host machinery ([components/runtime-components.md](../components/runtime-components.md)): long-lived Wasmtime instances in isolated stores, per-extension memory limits via `ResourceLimiter`, epoch-based call timeouts, concurrent async calls, bidirectional typed forwarding through plugin kinds, resource proxies, and compile-time interface checking (`--extension-wit`).

Supporting the full set of services in these documents requires five additions to `zena-runtime` and `packages/watproto/atproto`:

1. **Bridging `stream<T>` and `future<T>` across extensions.** Today `zena:extensions` rejects streams and futures in extension interfaces because the forwarder only maps flat values and same-interface resources ([components/runtime-components.md](../components/runtime-components.md#the-programs-side-of-a-shared-interface)). Relay filters (`stream<commit-event>`), blob reads (`stream<u8>`), AppView streaming HTTP responses, and `wasi:filesystem@0.3.0` all depend on forwarding WASI 0.3 streams and futures between the host component and its loaded extensions.
2. **Fine-grained CPU metering (fuel) alongside epoch timeouts.** Epoch deadlines interrupt runaway calls, which works for coarse request timeouts (hundreds of milliseconds). High-fan-out hosts such as a multi-tenant Relay running untrusted client filters need deterministic per-event instruction budgets (Wasmtime fuel) so one expensive filter cannot starve sibling subscriptions.
3. **Persistent AOT cache for stateless deployments.** Cloud Run and similar serverless hosts discard local disk on scale-to-zero. The runtime needs a pluggable cache backend (for example, Cloud Storage keyed by `(component_cid, engine_version)`) so cold starts load precompiled `.cwasm` artifacts instead of recompiling every installed extension.
4. **WebSocket server and client support in `zena-runtime`.** Relays, firehose consumers, and PDS `com.atproto.sync.subscribeRepos` require HTTP upgrade to WebSockets alongside `wasi:http@0.3.0`.
5. **Component-artifact publishing in `packages/package-manager`.** Extending `zena pkg publish` and `zena pkg fetch` to support standalone Wasm component packages (without requiring Zena source files) and WIT metadata inspection.

## Relationship to existing Zena work

Because Zena's compiler, standard library, and `packages/watproto/atproto` are evolving rapidly, these services share the same monorepo and Workspace build for now. The separation of concerns stays strict so extraction to a dedicated repository is mechanical later:

- `packages/watproto/atproto` holds protocol primitives (DAG-CBOR, CID, CAR, MST, crypto, identity, XRPC, firehose, C2SP `tlog-tiles`) with no dependency on the Zena compiler or package registry.
- Shared `watproto:*` WIT definitions live alongside `packages/watproto/atproto` and are versioned independently of Zena's language version.
- Each extensible service (PDS, AppView, Relay, Indexer, Transparency Log) compiles as a standard WASI 0.3 component (or `zena-component` when using `zena:extensions`) that imports only its storage, network, and extension-loading capabilities.

## Open questions

- **Final WIT package namespace.** `watproto:` is a working placeholder so these interfaces stay language-independent without claiming `atproto:`. Settling on a permanent namespace can wait until the interfaces stabilize and other implementations test them.
- **Canonical ABI cost for high-frequency events.** Passing `commit-event` lists across the Component Model boundary copies `list<u8>` payloads into each extension's linear memory. Batching events into chunks (`list<commit-event>`) amortizes call overhead; benchmarks on `zena-runtime` will show where the crossover sits between batching and declarative host filtering.
- **Component advertisement record schema.** Components self-advertise the Lexicons and WIT worlds they handle so indexers can collect them alongside labels, likes, and publisher ownership. The exact Lexicon fields for those advertisements (and whether endorsements are a distinct record type or reuse social likes) still need design.
- **Upgrading extensions with persistent state.** When an operator or account upgrades an installed AppView indexer or PDS extension to a new version, how are schema migrations in its scoped `kv-store` or SQL storage coordinated and rolled back on failure?
