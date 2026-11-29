# Portable Computation on AT Protocol

## Status

- **Status**: Proposed high-level design.
- **Date**: 2026-11-29
- **Depends on**: [README.md](./README.md) (on-protocol component distribution and `watproto:core@0.1.0`).

## Overview

AT Protocol makes user data portable across servers: repositories are signed Merkle Search Trees (MSTs), blobs are content-addressed by CID, and Lexicons define data shapes independently of any single server. Computation, however, still lives inside centralized AppViews, feed generators, and single-vendor web frontends.

Storing WASI 0.3 WebAssembly components as content-addressed artifacts on AT Protocol — using the generalized package manager described in [README.md](./README.md) — extends portability from static records to small programs. The same component binary can execute on a PDS, on a relay, in an AppView, in a CLI tool, or inside a client browser, depending on what data it needs and who trusts it.

This document surveys prior art, classifies portable computation by execution site and capability requirements, and sketches concrete patterns: content-addressed pure functions with verifiable receipts, composable WASI 0.3 stream pipelines, Lexicon schema lenses, deterministic CRDT merges, interactive records, portable bots, and client-side privacy codecs.

## Prior art and influences

Several projects explore parts of this space:

- **Dan Abramov, "A Social Filesystem".** Frames AT Protocol repositories as user-owned folders and Lexicons as file formats so multiple independent tools can read and render the same data.
- **`at-functions`.** An experimental project storing small WebAssembly functions referenced by AT Protocol records and executing them on demand inside a sandboxed runtime.
- **IPVM and Homestar.** An open specification and Rust runtime for content-addressed Wasm computation over IPLD data, pairing CID-addressed functions and inputs with capability tokens (UCANs) and content-addressed execution receipts that any node can memoize or re-verify.
- **Cambria (Ink & Switch).** Bidirectional schema lenses that translate records between schema versions on read and write, letting older and newer applications cooperate over shared data.
- **HappyView and Microcosm.** Practical AT Protocol infrastructure composed from small, declarative or scripted building blocks (backlinks, record caches, schema-driven AppViews).

WASI 0.3 adds two primitives that tie these ideas together cleanly: strict capability-based imports declared in WIT, and first-class `stream<T>` and `future<T>` channels that compose across polyglot components without glue event loops.

## Execution sites and data access

Custom Lexicon viewers, custom XRPC endpoints, relay transforms, and standalone on-protocol applets look similar at the binary level: each is a Wasm component fetched by CID from an AT Protocol account. They differ along four concrete axes:

1. **Where the computation runs.** Server-side (PDS, Relay, AppView, or third-party compute node) versus client-side (ZenaFX, browser tab, CLI).
2. **What data it can read.** A single record and its blobs; one repository; a bounded subgraph of linked records; or a global index across many repositories.
3. **Whether it can mutate state.** Pure (zero side effects, deterministic), scoped local state (`kv-store`), or authenticated AT Protocol writes (via OAuth or service-auth delegation).
4. **Who pays for CPU and memory.** The hosting operator (requiring strict fuel/memory quotas), the author, or the end user on their own hardware.

Matching a task to its execution site determines which WIT world it targets:

| Pattern                             | Typical site                             | Inputs                                                | Side effects                                              |
| ----------------------------------- | ---------------------------------------- | ----------------------------------------------------- | --------------------------------------------------------- |
| Pure transform / verifier / lens    | Any (client, AppView, build cache)       | Explicit records and blobs (by CID)                   | None; deterministic output                                |
| Lexicon viewer / interactive applet | Client (ZenaFX / browser) or AppView SSR | Target record, linked records, blobs                  | Render UI; optional OAuth-delegated writes                |
| Stream filter / pipeline stage      | Relay, CLI, or client                    | `stream<commit-event>` or `stream<record-data>`       | Filtered/transformed output stream                        |
| Stateful bot / agent                | Personal host, PDS, or cloud worker      | Firehose events + agent's own repo                    | Commits to agent's own AT Protocol repository             |
| E2E encryption / privacy codec      | Client only                              | Plaintext/ciphertext bytes + user keys (held by host) | Returns encrypted/decrypted bytes; server sees ciphertext |

## Content-addressed pure functions and verifiable receipts

Suppose an application needs to verify a reproducible build, extract a syntax-highlighted HTML preview from a source archive, compute a perceptual hash of an image blob, or validate a complex cryptographic proof attached to a record.

If the computation is a **pure Wasm component** — importing no clocks, no randomness, no network, and no mutable storage — its output depends solely on its own CID and the CIDs of its inputs.

### Pure function WIT

```wit
package watproto:compute@0.1.0;

interface pure-fn {
  use watproto:core/types@0.1.0.{cid};

  record input-item {
    name: string,
    cid: cid,
    media-type: string,
    bytes: list<u8>,
  }

  record output-item {
    name: string,
    media-type: string,
    bytes: list<u8>,
  }

  /// Deterministic function over content-addressed inputs.
  /// Determinism requires floating-point NaN canonicalization and no ambient I/O.
  evaluate: func(
    inputs: list<input-item>,
  ) -> result<list<output-item>, string>;
}

world pure-compute {
  // No WASI clocks, random, HTTP, or filesystem imports are bound.
  export pure-fn;
}
```

### Verifiable execution receipts

Because `evaluate` is deterministic, any node that runs it can publish or cache a **compute receipt** record on AT Protocol (borrowing the receipt model from IPVM):

```json
{
  "$type": "dev.zena-lang.compute.receipt",
  "component": {
    "did": "did:plc:...",
    "version": "1.2.0",
    "cid": "bafkrei..."
  },
  "inputs": [{"name": "archive", "cid": "bafkrei..."}],
  "outputs": [
    {"name": "readme.html", "cid": "bafkrei...", "mediaType": "text/html"}
  ],
  "createdAt": "2026-11-29T18:00:00Z"
}
```

Receipts enable three properties:

1. **Global memoization.** An AppView or client that trusts the receipt's signer (or checks a threshold of independent verifiers) fetches the output blob by CID directly instead of recomputing it.
2. **Audit by re-execution.** Any skeptic can fetch the component CID and input CIDs, run `evaluate` locally in an isolated sandbox, and prove whether the claimed output CID matches. A false receipt is publicly provable fraud and can trigger a moderation label.
3. **Flexible compute placement.** Heavy work (such as indexing a large archive or transcoding media) can run on a server when the user is on a phone, or run locally on a desktop when offline, producing the exact same output CID either way.

Note on determinism: WebAssembly core instructions are deterministic except for NaN bit patterns in floating-point operations and relaxed SIMD. Hosts running `pure-compute` components enforce canonical NaNs (a standard Wasmtime configuration option) and disable nondeterministic CPU extensions so outputs hash identically across x86_64 and ARM64.

## Composable WASI 0.3 stream pipelines

With WASI 0.3 `stream<T>`, small on-protocol components can be stitched into dataflow pipelines without writing custom server orchestration. Each stage implements a uniform streaming transform interface:

```wit
package watproto:pipeline@0.1.0;

interface stage {
  use watproto:core/types@0.1.0.{cid, dag-cbor};

  record envelope {
    uri: string,
    cid: cid,
    collection: string,
    payload: dag-cbor,
  }

  /// Consume an upstream stream and produce a downstream stream.
  process: async func(
    input: stream<envelope>,
  ) -> result<stream<envelope>, string>;
}

world pipeline-stage {
  import watproto:core/repo-read@0.1.0;
  export stage;
}
```

A user or developer can describe a pipeline declaratively as an AT Protocol record listing component CIDs and wiring:

```
Relay source (dev.zena-lang.package.release)
  |> filter-by-license (MIT / Apache-2.0)
  |> enrich-with-maintainers
  |> check-tlog-inclusion
  |> render-rss-or-webhook
```

Two composition modes use the exact same components:

- **Static composition.** `wac` (WebAssembly Composition) links the components ahead of time into a single deployable Wasm component with direct cross-component calls.
- **Dynamic runtime wiring.** A host built on `zena:extensions` loads each stage by CID and wires stage `N`'s export to stage `N+1`'s import (`fromExtension`), running the pipeline in a CLI command, inside a relay, or in a browser tab.

Because WASI 0.3 streams carry runtime-managed backpressure, a slow sink automatically throttles upstream stages without buffering unbounded firehose events in memory.

## Domain patterns

### Lexicon schema migration lenses

Lexicons evolve over time: fields are renamed, nested structures flatten, or a community adopts a new revision of a record type (`com.example.doc.v2`) while older repositories still hold `com.example.doc.v1`.

A **schema lens** is a tiny `pure-compute` component attached to a Lexicon transition `(source_nsid -> target_nsid)` that converts old records into the newer shape on read (and optionally translates writes back for compatibility with older readers). An AppView or client encountering a `v1` record applies the lens component in memory and passes the resulting `v2` record to its viewer or indexer, avoiding forced data migrations across millions of user PDSes.

### Deterministic CRDT merge components

In a collaborative document system built on AT Protocol (such as the managed-account documents described in [infrastructure.md](./infrastructure.md#non-package-use-cases)), concurrent collaborators may produce edits while offline or before synchronizing with the document's PDS.

Packaging the document type's CRDT merge and snapshot logic as a `pure-compute` Wasm component allows both the PDS write-policy extension and every client (ZenaFX, web, CLI) to run the exact same merge algorithm. Clients preview merges locally without a round trip, and the PDS validates that submitted snapshots match the deterministic merge of prior delta records.

### Interactive records and micro-apps

A record on AT Protocol remains plain structured data readable by any generic JSON or DAG-CBOR inspector. Components published on protocol advertise which Lexicons they handle, and an indexer collects those advertisements alongside labels, likes, and publisher ownership so clients can select an interactive component for a record ([README.md](./README.md#component-discovery-and-lexicon-mapping)):

- A **poll or voting record** paired with a tallying component that reads backlink votes and verifies signatures.
- A **chess or turn-based game record** paired with a move-validator and board-renderer component where each move is a signed record referencing the previous move's CID.
- A **spreadsheet or notebook record** paired with a formula-evaluation component that recalculates derived cells locally.

Data stays decoupled from code: if the referenced component becomes unavailable or untrusted, the underlying records remain intact and readable, and any user can substitute a different viewer component for the same Lexicon.

### Repo-backed portable bots and agents

An autonomous bot or workflow agent on AT Protocol can keep its entire persistent state inside its own AT Protocol repository (or private Space) and define its logic as a Wasm component triggered by relay events.

```wit
package watproto:agent@0.1.0;

interface actor {
  use watproto:core/types@0.1.0.{commit-event, write-op};

  /// Handle incoming events and return proposed repository writes and outbound messages.
  step: async func(
    events: list<commit-event>,
  ) -> result<list<write-op>, string>;
}

world portable-agent {
  import watproto:core/repo-read@0.1.0;
  import watproto:core/identity@0.1.0;
  import wasi:clocks/wall-clock@0.3.0;
  export actor;
}
```

Because the agent holds no local disk state outside its repository and receives its signing authority from the host that runs it, moving the bot from one cloud host to another — or running it on a home server — requires only migrating its account and pointing the new host at the same component CID.

### Client-side privacy and encryption codecs

For AT Protocol Spaces or end-to-end encrypted records, neither the PDS nor any AppView should hold decryption keys or plaintext. A Wasm codec component running strictly inside the client (ZenaFX or CLI) can implement format-specific encryption, key-wrapping, or media-stripping logic while the host manages hardware-backed keys (OS keychain, passkeys) through an opaque crypto resource handle. The server stores only ciphertext blobs and encrypted records.

## Security and trust model

Running third-party code fetched from a decentralized network requires clear boundaries:

1. **No ambient execution.** Fetching or viewing a record never executes arbitrary untrusted code silently unless the host's trust policy allows it. Trust policies can be tiered:
   - _Pure, zero-I/O components_ (viewers, lenses, verifiers) with strict CPU/memory caps can run in a sealed sandbox after checking the checksum log and labelers.
   - _Networked or write-capable components_ require explicit user approval, signed capability grants (OAuth scopes or service-auth audiences), and visible provenance.
2. **Provenance via the checksum log and labelers.** Every component fetched from AT Protocol is checked against its package's C2SP `tlog-tiles` checksum log entry (proving maintainer threshold approval and immutability) and queried against the user's subscribed moderation labelers (blocking known-malicious or compromised component CIDs).
3. **Resource isolation.** Every component runs in its own Wasmtime store with explicit memory ceilings and instruction/time budgets, preventing denial-of-service from infinite loops or allocation bombs.

## Open questions

- **Component discovery vs. pinning in records.** Embedding a specific component CID inside a compute receipt or workflow record guarantees reproducibility, while component self-advertisements indexed with labels, likes, and preferred-signer heuristics support upgrades and user choice for viewers and lenses. The exact record schema for component advertisements and endorsements still needs design.
- **Deterministic Wasm subset verification.** Should `pure-compute` hosts verify at load time (by inspecting the component's imports and core modules) that no nondeterministic instructions or forbidden WASI imports exist, and reject the component before instantiation?
- **Cross-component data sharing.** Passing large blobs (tens of megabytes) through `list<u8>` copies bytes into each stage's linear memory. Using `stream<u8>` or opaque host-managed blob handles (as [zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md#assets) does for images) avoids redundant copies and decoding.
- **Paying for third-party server compute.** Client-side execution shifts compute cost to the user's device, which works for viewers and small transforms. For heavy server-side compute nodes executing `pure-compute` workflows on behalf of users, how should rate limits, authentication, or resource accounting work?
