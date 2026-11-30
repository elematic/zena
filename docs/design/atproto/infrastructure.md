# Wasm-Extensible AT Protocol Infrastructure

## Status

- **Status**: Proposed high-level design.
- **Date**: 2026-11-29
- **Depends on**: [README.md](./README.md) (shared `watproto:core@0.1.0` WIT types, distribution, and runtime model) and [pds-extensions.md](../pds-extensions.md).

## Overview

AT Protocol separates data storage (PDS), network aggregation (Relay), application state and presentation (AppView), identity history (PLC Directory), and moderation (Labeler). In practice, building a new application on AT Protocol still means re-implementing large amounts of identical operational plumbing: repository storage, firehose ingestion, historical backfill, cursor recovery, CAR verification, service-auth validation, and search or audit indexing.

This document designs five Wasm-extensible infrastructure components where a reusable host owns the protocol plumbing, cryptography, storage durability, and scaling, while WASI 0.3 WebAssembly components supply application-specific behavior:

1. **Customizable PDS** — policy, delegation, and write validation at the storage edge.
2. **Universal Extensible AppView** — pluggable indexers, custom XRPC endpoints, derived artifacts, and Lexicon viewers.
3. **Programmable Relay and HTTP Event Delivery** — two-tier declarative and Wasm filtering over the firehose with batched HTTP delivery.
4. **Modular Firehose Consumers** — shared ingestion powering custom Search Indexers and verifiable CID Transparency Logs.
5. **Auxiliary Services** — Labelers, portable Feed Generators, test or policy-enforcing PLC Directories, and Spaces authorities.

## Customizable PDS

The PDS extension architecture is designed in [pds-extensions.md](../pds-extensions.md) and builds on `packages/watproto/pds` ([pds.md](../pds.md)). The core PDS owns repository commits, MST maintenance, blobs, `com.atproto.sync`/`com.atproto.repo` endpoints, `did:plc` genesis and rotation, DNS handle records, managed accounts, and service-auth verification. Extensions load at two privilege tiers:

- **Host extensions** installed by the server operator see all accounts and may request managed account creation (for example, the Zena package registry App View).
- **Account extensions** installed by a single account or organization see only that account's writes, requests, and isolated storage quota.

### Non-package use cases

Zena's package registry uses managed accounts so packages, scopes, teams, and organizations each have their own DID and repository, with collection restrictions blocking automated spam. The same mechanism generalizes to other non-human objects:

- **Collaborative documents (Google Docs on AT Protocol).** Each document or folder is a managed account with its own DID, repository, and access-control list. A PDS extension enforces who may append edit operations (verified via service-auth tokens from human collaborators' PDSes), validates that every commit carries a well-formed CRDT delta or schema-valid snapshot, and restricts the document account to `com.example.doc.*` collections. Moving a document between servers becomes standard AT Protocol account migration.
- **Shared team artifacts.** Issue trackers, wikis, calendars, and project boards where an organization owns the accounts, delegates write rights to team members through an extension's role check, and prevents any single compromised user session from emitting unrelated social records.
- **Strict personal accounts.** An individual installs an account extension that validates outgoing records against custom schemas, automatically signs cross-references, or blocks accidental deletion of archival collections.

### Conceptual PDS extension world

Summarizing [pds-extensions.md](../pds-extensions.md) in the shared `watproto:core@0.1.0` style:

```wit
package watproto:pds@0.1.0;

interface write-policy {
  use watproto:core/types@0.1.0.{did, write-op, xrpc-error};

  check-write: async func(
    account: did,
    actor: did,
    op: write-op,
  ) -> result<_, xrpc-error>;
}

interface commit-listener {
  use watproto:core/types@0.1.0.{commit-event};

  on-commit: async func(event: commit-event) -> result<_, string>;
}

interface account-admin {
  use watproto:core/types@0.1.0.{did, handle, xrpc-error};

  record create-account-request {
    handle: handle,
    extra-rotation-keys: list<string>,
    allowed-collections: list<string>,
  }

  create-managed-account: async func(
    req: create-account-request,
  ) -> result<did, xrpc-error>;
}

world account-extension {
  import watproto:core/repo-read@0.1.0;   // Scoped to the installing account
  import watproto:core/kv-store@0.1.0;    // Scoped to this installation
  import wasi:clocks/wall-clock@0.3.0;

  export write-policy;
  export commit-listener;
}

world host-extension {
  import watproto:core/repo-read@0.1.0;
  import watproto:core/kv-store@0.1.0;
  import account-admin;
  import wasi:http/client@0.3.0;

  export write-policy;
  export commit-listener;
  export wasi:http/handler@0.3.0;        // Custom XRPC methods and routes
}
```

## Universal Extensible AppView

An AppView aggregates records from across the AT Protocol network, builds queryable views, exposes custom XRPC queries and procedures, and often renders web pages. Existing community projects illustrate pieces of this space: HappyView provides a schema-driven "AppView-in-a-box" with Lua scripts and Wasm integrations for custom triggers, while Microcosm offers reusable building blocks such as Constellation (global backlink index) and Slingshot (edge record and identity cache).

A Wasm-extensible AppView generalizes this into one host that can index, serve, and render any Lexicon for which it has plugins installed (or, for read-only viewing, discovered on demand).

### AppView host responsibilities

The host implements everything shared across AT Protocol applications:

- **Ingestion and backfill.** Subscribing to relays (or a programmable relay described below), verifying repository commits and CAR proofs, tracking cursors, and backfilling newly seen accounts (similar to `@atproto/tap`).
- **Record and identity caching.** Caching resolved DID documents, handles, and raw records so plugins do not hit origin PDSes repeatedly.
- **Authentication and proxy verification.** Checking `com.atproto` service-auth JWTs (with audience and NSID matching plus replay protection) and OAuth sessions for browser pages.
- **Scoped storage engines.** Providing each plugin installation with isolated KV/document storage, relational/secondary indexes, and a derived-artifact blob cache (generalizing `packages/registry`'s `release-contents` cache).
- **Routing.** Dispatching `/xrpc/<nsid>` requests and web page paths to the plugin that declared them.

### Four plugin roles

An AppView separates four distinct plugin worlds so simple plugins stay small and privilege stays minimal:

1. **Indexer plugin (`appview-indexer`).** Declares the collection NSIDs it cares about. The host feeds it a filtered `stream<commit-event>` (during both backfill and live sync) and grants write access to the plugin's scoped index tables.
2. **XRPC handler plugin (`appview-xrpc`).** Declares the query and procedure NSIDs it serves. On each request, the host verifies auth, passes the caller's DID and request payload, and provides read access to the plugin's index tables plus `repo-read` and optional outbound HTTP. For write procedures that manage accounts on a PDS (like Zena's package registry), the host can grant a scoped PDS client capability.
3. **Derived-artifact plugin (`appview-deriver`).** Pure or cache-backed transformation triggered lazily when a record or blob is requested (for example, unpacking a package archive to extract its file tree and rendered README, generating image thumbnails, or rendering a document snapshot). Outputs are cached by `(plugin_cid, record_cid, format_version)`.
4. **Record viewer / page renderer plugin (`appview-viewer`).** Renders any record of a supported Lexicon into HTML (using Radica design tokens for server-rendered pages), structured JSON summaries, or an embed card. An AppView configured as a **universal record explorer** can discover viewer plugins for any `$type` it encounters through the component-advertisement indexer ([README.md](./README.md#component-discovery-and-lexicon-mapping)), selecting candidates with operator-configured trust heuristics (preferred signers, checksum-log verification, labels, and community likes) and rendering unknown record types inside the sandbox.

### Conceptual AppView WIT

```wit
package watproto:appview@0.1.0;

interface index-store {
  record row {
    key: string,
    sort-key: string,
    payload: list<u8>,
  }

  put-row: async func(table: string, row: row) -> result<_, string>;
  delete-row: async func(table: string, key: string) -> result<_, string>;
  query-range: async func(
    table: string,
    prefix: string,
    cursor: option<string>,
    limit: u32,
  ) -> result<tuple<list<row>, option<string>>, string>;
}

interface indexer {
  use watproto:core/types@0.1.0.{nsid, commit-event};

  /// Collections this indexer handles, checked before routing events.
  collections: func() -> list<nsid>;

  /// Process a stream of commit events, returning the last committed seq.
  ingest: async func(events: stream<commit-event>) -> result<u64, string>;
}

interface xrpc-handler {
  use watproto:core/types@0.1.0.{did, nsid, xrpc-error};

  record xrpc-request {
    method: nsid,
    caller: option<did>,
    params: list<tuple<string, string>>,
    body: option<list<u8>>,
    content-type: option<string>,
  }

  record xrpc-response {
    status: u16,
    content-type: string,
    body: list<u8>,
  }

  handle: async func(req: xrpc-request) -> result<xrpc-response, xrpc-error>;
}

interface record-viewer {
  use watproto:core/types@0.1.0.{nsid, record-data};

  record rendered-view {
    title: string,
    html-fragment: string,
    summary: option<string>,
  }

  collections: func() -> list<nsid>;
  render: async func(rec: record-data) -> result<rendered-view, string>;
}

world appview-indexer {
  import index-store;
  import watproto:core/repo-read@0.1.0;
  import watproto:core/identity@0.1.0;
  export indexer;
}

world appview-xrpc {
  import index-store;
  import watproto:core/repo-read@0.1.0;
  import watproto:core/identity@0.1.0;
  export xrpc-handler;
}

world appview-viewer {
  import watproto:core/repo-read@0.1.0;
  import watproto:core/identity@0.1.0;
  export record-viewer;
}
```

Viewers that need client-side interactivity can also advertise a ZenaFX component reference in their metadata; [zenafx-browser.md](./zenafx-browser.md) describes how ZenaFX loads and runs those components on the client.

## Programmable Relay and HTTP Event Delivery

Consuming the global AT Protocol firehose (`com.atproto.sync.subscribeRepos`) today requires holding open a long-lived WebSocket, decoding every CAR frame on the network, verifying signatures, and discarding 99.9% of events that do not match an application's Lexicons. Jetstream lowers bandwidth by filtering by collection and DID and converting commits to JSON, and `@atproto/tap` adds backfill and reliability, but clients still manage streaming connections and cannot offload custom predicates or event shaping to the relay.

A **programmable relay** sits between PDSes (or an upstream relay) and downstream clients, combining fast declarative matching with optional Wasm filter and transform components, and delivering updates over ordinary HTTP.

### Two-tier filtering architecture

Running a Wasm component for every subscription on every firehose event would not scale: a relay seeing 5,000 events per second with 10,000 subscribers would attempt 50 million Wasm calls per second. Instead, every subscription begins with a **declarative pre-filter** that the relay indexes in native data structures, and optionally attaches a **Wasm stage** that runs only on events passing the declarative gate.

```mermaid
flowchart LR
  pds["PDSes / Upstream Relay"] --> verify["Verify commit & decode ops"]
  verify --> index["Declarative Router (Collection / DID / Field / Backlink inverted index)"]
  index -->|"Declarative-only subs"| batch["Per-subscriber Batcher & Queue"]
  index -->|"Matched candidate events"| wasm["Wasm Filter / Transform Component (fuel-metered)"]
  wasm -->|"Kept / projected events"| batch
  batch --> http["HTTP Delivery (Signed Webhook / SSE / HTTP Stream / Pull Cursor)"]
```

- **Tier 1: Declarative fast path.** Subscriptions declare structured predicates:
  - Collections (`dev.zena-lang.package.*`, exact NSID or prefix).
  - Repository DIDs (explicit set or membership in a tracked list record).
  - Operation kinds (`create`, `update`, `delete`).
  - Field equality or prefix predicates on top-level or dotted record paths (for example, `subject.uri == "at://did:plc:..."` for backlinks, or `lang == "en"`).
  - The relay maintains inverted indexes (hash maps and tries) over these predicates so matching an incoming event touches only the subscriptions that match it, in time proportional to the number of matching subscriptions. Subscriptions that need no custom logic bypass Wasm completely.
- **Tier 2: Wasm filter and transform stage.** Once an event passes a subscription's declarative pre-filter, the relay feeds a batch of matched events into the subscriber's Wasm component. The component can:
  - Evaluate arbitrary predicates (regexes, nested graph checks, semantic version range checks, cryptographic signature checks on embedded attestations).
  - Project and redact records to emit smaller custom payloads (cutting egress bandwidth).
  - Deduplicate or aggregate events over a short window using bounded per-subscription state.
  - Format the output directly for a downstream consumer (for example, a Slack webhook, a CI trigger, or a custom JSON schema).

### HTTP delivery modes

Many consumers — serverless functions on Cloud Run or Workers, mobile clients, CLI daemons behind NAT, and small personal apps — work far better with HTTP than with permanent WebSockets. The relay supports three HTTP delivery modes backed by a durable per-subscription cursor and dead-letter queue:

1. **Signed HTTP webhooks (push).** The relay batches matched events (by count or time window, such as 100 events or 250 ms), signs each HTTP POST with the relay's key (HTTP Message Signatures or HMAC with a shared secret), and retries with exponential backoff on non-2xx responses.
2. **HTTP/2 or HTTP/3 streaming and SSE (long-lived pull).** A client connects with `?cursor=<seq>` and receives a framed stream of matched batches over standard HTTP, automatically resuming from the last acknowledged sequence number on reconnect.
3. **Cursor-based batch polling (pull).** A stateless job or cron calls `GET /xrpc/.../pollEvents?subscription=<id>&cursor=<seq>&limit=500`, receives the next batch and new cursor, and exits.

For subscriptions that need historical state before live events, the relay can pair with a Tap-style backfill worker that feeds historical records through the same declarative and Wasm pipeline before cutting over to the live cursor.

### Conceptual Relay filter WIT

```wit
package watproto:relay@0.1.0;

interface filter {
  use watproto:core/types@0.1.0.{commit-event, did, nsid};

  record field-match {
    path: string,
    equals: option<string>,
    prefix: option<string>,
  }

  record declarative-spec {
    collections: list<nsid>,
    repos: list<did>,
    include-deletes: bool,
    field-matches: list<field-match>,
  }

  record emitted-event {
    seq: u64,
    content-type: string,
    payload: list<u8>,
  }

  /// Returned once at subscription registration so the relay indexes the fast path.
  pre-filter: func() -> declarative-spec;

  /// Run on batches of events that already passed pre-filter.
  /// Returns zero or more shaped events to deliver.
  transform: async func(
    batch: list<commit-event>,
  ) -> result<list<emitted-event>, string>;
}

world relay-filter {
  import wasi:clocks/wall-clock@0.3.0;
  // Optional bounded state for deduplication or sliding-window aggregation:
  import watproto:core/kv-store@0.1.0;
  export filter;
}
```

### Abuse and resource controls

Because subscribers can install untrusted Wasm filters on a shared relay:

- Every subscription must specify a bounded declarative pre-filter unless granted an elevated operator quota; wildcard `*` subscriptions with Wasm attached are rejected for untrusted tenants.
- The relay enforces strict Wasmtime fuel limits per event and per batch, plus a small linear/GC memory cap (for example, 4–16 MiB).
- A filter that repeatedly exhausts fuel or traps is automatically paused and its subscriber notified via a status endpoint or webhook alert, without affecting other subscribers.
- Identical filter components (by CID) share one compiled module across subscribers.

## Modular Firehose Consumers: Search and Transparency Logs

Two concrete needs arise repeatedly in AT Protocol ecosystems:

1. **Domain-specific search.** Full-text, faceted, and relational search over a subset of Lexicons (such as Zena packages, blog posts, code repositories, or academic papers) without every application team operating custom Elasticsearch/Meilisearch ingestion pipelines.
2. **Verifiable transparency logs.** Append-only cryptographic logs that record record CIDs as they appear so clients can detect silent mutation or equivocation by a PDS — exactly the supply-chain defense Zena's package manager uses with its C2SP `tlog-tiles` checksum log ([package-manager.md](../package-manager.md#the-checksum-log)).

These two services share the entire front half of their architecture — relay subscription, repository verification, historical backfill, cursor checkpointing, and declarative collection filtering — and diverge cleanly in their storage engine and trust guarantees. Running them as one modular **Firehose Consumer** host with pluggable storage backends (or as two sibling services sharing one ingestion library) keeps both small and testable.

### Custom Search Service

A search service host handles firehose ingestion, backfill, tokenizing/indexing engines (for example, BM25 full-text inverted indexes, trigram prefix indexes, numeric/date range indexes, and backlink graphs), and query execution. Per-Lexicon Wasm plugins supply only the schema-specific extraction and ranking logic:

- **Document extractor.** Given a `commit-event` for a matched collection, emits zero or more typed index documents (`id`, searchable text fields with weights, filterable facets, outgoing AT-URI links for backlinks, sort keys).
- **Optional query rewriter / ranker.** Translates domain-specific query syntax (such as semver constraints, `scope:acme`, or license filters) into host index queries and scores results.

Because the host owns the search index format, adding a new Lexicon to a search engine takes publishing a small Wasm extractor component.

### Verifiable Transparency Log Service

In Zena's package manager, a publisher controls their PDS and could alter or replace a release record after publication. The checksum log prevents that attack from going undetected: it appends each release's CIDs to a Merkle tree (C2SP `tlog-tiles`), publishes signed checkpoints that independent witnesses can cosign (`tlog-witness`), and lets a labeler flag any repository that later mutates a logged record.

Other domains need the exact same guarantee:

- **Software supply chain and builds.** Logging SBOMs, reproducible-build attestations, Wasm component releases, or container manifests published on AT Protocol.
- **Notarization and archival.** Logging journalism articles, scientific preprints, governance votes, or legal notices so later silent edits are provably detectable.
- **Identity auditing.** Logging PLC operations or handle transitions for high-value organizations to detect unauthorized key rotations.

A general **Transparency Log Service** separates the cryptographic log machinery from the domain admission policy:

- **Host owns the cryptography and availability.** Maintaining the append-only Merkle tree, serving immutable C2SP `tlog-tiles` static files (mirrorable on any CDN), signing tree heads, coordinating witness cosignatures, ingesting firehose events, and handling lookup requests (`get-entry`, inclusion proofs, consistency proofs).
- **Wasm policy component owns admission and mutation rules.**
  - `evaluate-admission(candidate)`: Given a newly observed record (or lookup request) and read-only access to referenced repositories/attestations, decides whether the record meets the domain's rules for entry into the log (for example, verifying that a threshold of maintainers attested a package release and that human approval-key WebAuthn assertions are valid), and returns the canonical log entry bytes and lookup key.
  - `check-mutation(logged-entry, new-event)`: When a repository later updates or deletes a record whose key is already logged, decides whether the change violates immutability (for example, mutating a release record is forbidden, whereas appending a retraction record is allowed) and emits a structured alert or moderation label event.

```wit
package watproto:tlog@0.1.0;

interface policy {
  use watproto:core/types@0.1.0.{commit-event, record-data, xrpc-error};

  record log-entry {
    /// Deterministic lookup key (e.g., "<did>@<version>").
    lookup-key: string,
    /// Canonical bytes hashed into the Merkle tree leaf.
    leaf-bytes: list<u8>,
  }

  variant admission-decision {
    admit(log-entry),
    pending(string),
    reject(xrpc-error),
  }

  record mutation-alert {
    lookup-key: string,
    label: string,
    detail: string,
  }

  /// Evaluate whether a record is ready to be appended to the transparency log.
  evaluate-admission: async func(
    rec: record-data,
  ) -> result<admission-decision, string>;

  /// Evaluate a later commit affecting a previously logged lookup key.
  check-mutation: async func(
    lookup-key: string,
    logged-leaf: list<u8>,
    event: commit-event,
  ) -> result<option<mutation-alert>, string>;
}

world tlog-policy {
  import watproto:core/repo-read@0.1.0;
  import watproto:core/identity@0.1.0;
  import watproto:core/kv-store@0.1.0;
  export policy;
}
```

### Search vs. Transparency Log comparison

| Dimension         | Search Service                                                | Transparency Log Service                                              |
| ----------------- | ------------------------------------------------------------- | --------------------------------------------------------------------- |
| Ingestion         | Firehose + backfill via relay                                 | Firehose + on-demand lookup on publish                                |
| Storage model     | Mutable inverted/secondary indexes; re-indexable from scratch | Strictly append-only Merkle tree (`tlog-tiles`); history is immutable |
| Trust requirement | Best-effort; users can re-run or switch search providers      | High integrity; signed checkpoints + witnesses prove non-equivocation |
| Plugin role       | Extract searchable fields and facets; optional ranking        | Verify attestations/thresholds; emit canonical leaf; detect mutations |

Because the ingestion, verification, and caching layers are identical, both can run on the same base runtime while keeping their storage engines and operational trust boundaries distinct.

## Other Wasm-Extensible AT Protocol Services

Several smaller AT Protocol components benefit directly from the same WASI 0.3 plugin model:

### Labelers and moderation engines

An AT Protocol labeler subscribes to events, evaluates moderation rules, and publishes signed `com.atproto.label.defs#label` assertions. Moving classification rules into Wasm components allows:

- **Composable moderation pipelines.** A labeler host manages the signing key, `subscribeLabels` stream, appeal queue, and database, while loading multiple Wasm classifier components (spam heuristics, link/domain checks, package mutation detectors tied to a transparency log, image hash matchers).
- **Shareable community rulesets.** Communities can publish and audit open-source moderation components on protocol, inspect their source and WIT permissions (no network access, bounded CPU), and run them inside their own labelers.

### Portable feed generators

Standard AT Protocol feed generators are standalone HTTP services implementing `app.bsky.feed.getFeedSkeleton`. With a `feed-generator` WIT world:

- A single multi-tenant **Feed Host** maintains shared post/social-graph caches and serves `getFeedSkeleton`, while authors deploy small Wasm ranking components instead of running servers.
- Because the component is portable and content-addressed, a user can also pull someone else's feed component and run it **locally** on their own device (for example, inside ZenaFX or a personal PDS/AppView) using their own private mute lists and social graph without revealing their preferences to a third-party feed server.

### Test and policy-enforcing PLC directories

Zena already includes a staging PLC directory (`packages/registry`'s `plc-directory`) that records staging DIDs locally while delegating other DIDs to the public directory ([pds.md](../pds.md#staging)). Adding Wasm policy hooks to a PLC directory serves two uses:

- **Testing and chaos engineering.** A test PLC directory loads Wasm hooks that simulate 72-hour recovery windows with compressed clocks, inject validation failures, simulate equivocation, or verify that clients correctly handle key rotations and tombstones.
- **Enterprise or consortium PLC directories.** Private or domain-scoped PLC deployments can enforce custom genesis and rotation policies — for example, requiring every organizational DID to include a corporate hardware recovery key at rank 0, or mirroring every accepted operation into an internal transparency log before returning 200 OK.

### Spaces authorities and delegation evaluators

AT Protocol Spaces (permissioned, private data repositories) rely on access-control lists, delegation tokens, and space authorities. A Wasm policy hook on a PDS or Spaces authority lets an organization define custom membership and authorization logic — such as evaluating Zena's private-membership commitments, checking external group memberships, or enforcing time-bounded review grants — without baking domain-specific access models into every PDS implementation.

## Open questions

- **Multi-tenant billing and quotas on shared Relays and AppViews.** How should fuel budgets, storage quotas, and HTTP delivery retries be accounted when third-party clients install Wasm filters on a public relay?
- **SQL vs. KV storage for AppView indexers.** A simple `index-store` (ordered key-value with prefix scans) maps cleanly onto both Firestore and embedded stores (SQLite/RocksDB), whereas complex AppViews often want relational joins and full-text search. Exposing declarative table/index schemas in a plugin's manifest may avoid shipping raw SQL across the WIT boundary while still enabling rich queries.
- **Event ordering across sharded Wasm instances.** A stateful indexer or transparency log policy needs deterministic ordering per repository DID; the host must partition `stream<commit-event>` by `repo` DID when scaling horizontally.
- **Cross-service composition.** When an AppView wants both a transparency log and a labeler (as Zena's package registry does for `release-mutated`), should those run as separate components loaded into one host process (wired via `zena:extensions`'s `fromExtension`) or as separate networked services communicating over AT Protocol streams?
