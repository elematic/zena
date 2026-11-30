# AT Protocol as a Virtual Filesystem and Shell

## Status

- **Status**: Proposed exploratory design.
- **Date**: 2026-11-29
- **Depends on**: [README.md](./README.md) and [portable-compute.md](./portable-compute.md).

## Overview

Every AT Protocol repository is already a hierarchical key-value tree: an account (`did` or handle) contains collections (`nsid`), each collection contains records (`rkey`), and records reference immutable content-addressed blobs (`cid`). Dan Abramov's essay "A Social Filesystem" highlights this structural analogy, and community tools like `pdsfs` demonstrate mounting a single PDS repository as a read-only FUSE filesystem so standard Unix tools (`ls`, `cat`, `jq`, `grep`) can inspect records.

Two recent developments extend this idea well beyond read-only local FUSE mounts:

1. **WASI 0.3 `wasi:filesystem@0.3.0`** provides a capability-based virtual filesystem interface that any WASI CLI component can target without OS-level FUSE privileges, running identically in a terminal, a browser tab, or ZenaFX.
2. **Linux compiled to WebAssembly** (projects such as `unkernel` and WebVM) can boot a real Linux kernel and POSIX userland inside a browser tab. Mounting an AT Protocol virtual filesystem into that kernel lets a user open a browser tab, `cd` into PDSes, accounts, collections, or records, pipe records through standard Unix utilities, edit records as files, and execute Wasm programs fetched directly from AT Protocol packages.

This document sketches a virtual filesystem namespace for AT Protocol, two ways to mount and run programs against it (pure WASI VFS and Linux-in-Wasm), and the practical boundaries around caching, writes, and security.

## Virtual namespace design

An AT Protocol virtual filesystem maps protocol entities into predictable, navigable paths. Paths stay lazy: listing `/at/` does not crawl the entire network; instead, entering `/at/<handle-or-did>/` resolves that identity on demand and caches its repository metadata.

```text
/
├── at/                                  # Global AT Protocol namespace (lazy lookup)
│   └── <handle-or-did>/                 # Resolved account (e.g. alice.bsky.social or did:plc:...)
│       ├── .meta/                       # Synthetic metadata (read-only)
│       │   ├── did                      # Canonical DID string
│       │   ├── handle                   # Current handle
│       │   ├── did.json                 # Resolved DID document
│       │   ├── head                     # Current commit CID and rev
│       │   └── plc.jsonl                # PLC operation audit log
│       ├── .blobs/                      # Account blobs addressed by CID
│       │   └── <cid>                    # Raw blob bytes (lazy range-read / cached)
│       ├── .commit                      # Plan 9-style control file for atomic write batches
│       └── <collection>/                # Collection NSID (e.g. app.bsky.feed.post)
│           ├── <rkey>.json              # Record serialized as pretty JSON
│           ├── <rkey>.cbor              # Raw signed DAG-CBOR bytes (matches record CID)
│           └── <rkey>/                  # Record projected as a directory (optional view)
│               ├── .cid                 # Record CID
│               ├── .json                # Full JSON record
│               ├── .cbor                # Full DAG-CBOR record
│               ├── <field>              # Top-level scalar or nested subfield files
│               └── blobs/               # Symlinks into ../../.blobs/<cid> for referenced blobs
│
├── pds/                                 # Direct PDS inspection by host
│   └── <pds-host>/                      # e.g. padstone.zena-lang.dev
│       ├── .server.json                 # com.atproto.server.describeServer output
│       └── repos/                       # Accounts listed via com.atproto.sync.listRepos
│           └── <did> -> /at/<did>
│
├── firehose/                            # Synthetic streaming files (Plan 9 style)
│   └── <filter-spec>                    # Opening reads a live NDJSON/CBOR stream of matching commits
│
├── pkg/                                 # On-protocol Wasm packages (generalized package manager)
│   └── <scope>/
│       └── <name>/
│           ├── latest -> <version>
│           └── <version>/
│               ├── manifest.json        # Release record & metadata
│               ├── wit/                 # Package WIT files
│               └── bin/<component>      # Executable WASI component
│
└── bin/                                 # User's installed/pinned WASI CLI tools from /pkg/
```

### Records as files and as directories

Viewing a record as a plain `.json` file works immediately with `jq`, `grep`, and text editors:

```bash
cd /at/alice.bsky.social/app.bsky.feed.post
ls | tail -n 5
jq -r '.text' 3lb4k2xyz.json
```

Projecting a record as a directory (`<rkey>/`) goes further for rich records that carry blobs or nested trees (such as a Zena package release, a blog post with images, or a collaborative document):

```bash
cd /at/router.acme.pkg.zena-lang.dev/dev.zena-lang.package.release/1.4.2/
cat .cid
ls blobs/
```

And because a package release's `source` artifact is a CAR tree mapping file paths to raw block CIDs ([package-manager.md](../package-manager.md#source-archives)), a VFS plugin (itself a small Wasm component) can project a package's archive directly as a readable subdirectory so `cd /pkg/acme/router/1.4.2/src/` shows the package's actual source tree fetched lazily via HTTP `Range` requests on the blob.

### Plan 9-style control and stream files

Borrowing from Plan 9's 9P conventions keeps protocol-specific actions accessible to any shell script without inventing custom syscalls:

- **Live firehose streams.** Reading `/firehose/collections=dev.zena-lang.package.release` opens a streaming connection to a programmable relay ([infrastructure.md](./infrastructure.md#programmable-relay-and-http-event-delivery)) and yields newline-delimited JSON events:
  ```bash
  grep --line-buffered '"version"' /firehose/collections=dev.zena-lang.package.release
  ```
- **Atomic write commits.** Editing records in an authenticated mount stages changes in a local overlay under `/at/<my-did>/`. Writing `apply` to `/at/<my-did>/.commit` submits a single `com.atproto.repo.applyWrites` transaction to the user's PDS (checking write scopes via OAuth), and reading `.commit` returns the resulting commit CID or validation error. Single-file writes in auto-commit mode can also call `putRecord` immediately for convenience.
- **On-protocol execution.** Running `/pkg/acme/md-render/1.0.0/bin/render /at/alice.bsky.social/com.whtwnd.blog.entry/3k9...json` fetches the Wasm component (verifying its CID against the checksum log), binds only the requested filesystem paths as WASI preopens, and runs it in a sandbox.

## Realization tier 1: Pure WASI 0.3 VFS and shell

The lightest, fastest, and most secure way to realize this model does not need a Linux kernel at all. It is a **WASI-native shell and VFS host** built directly on `zena-runtime` (or a browser WASI 0.3 shim):

```mermaid
flowchart TB
  shell["WASI Shell / CLI Component (or ZenaFX terminal)"] --> vfs["ATProto VFS implementing wasi:filesystem@0.3.0"]
  tool["On-protocol WASI CLI Component (jq, grep, custom tool)"] --> vfs
  vfs --> cache["Local Content-Addressed Cache (CARs, records, blobs, DIDs)"]
  vfs --> net["ATProto Network Client (PDS XRPC, Slingshot cache, Relay HTTP, Checksum Log)"]
```

- **How it works.** The host implements `wasi:filesystem@0.3.0` (`types`, `preopens`) backed by the AT Protocol VFS. When the user runs any WASI 0.3 CLI component — compiled from Zena, Rust, C, Go, or Python — the host passes a capability-scoped directory descriptor (for example, read-only access to `/at/alice.bsky.social` and `/pkg/`, or read-write access to one collection in the user's own repo).
- **Per-command capability scoping.** Unlike POSIX where every process inherits the user's entire ambient UID permissions, WASI preopens let the shell grant each invoked program access _only_ to the paths named on its command line (or explicitly mounted). A third-party formatter or analyzer run on one repository cannot read credentials, other accounts' private Spaces, or the host's real filesystem.
- **No kernel overhead.** Startup takes milliseconds, memory footprint is a few megabytes, and the same VFS works natively in a terminal (`zena` / `zfx`) and inside a web browser tab.

### Conceptual VFS plugin WIT (custom record projections)

Just as an AppView or ZenaFX browser discovers viewer plugins via on-protocol self-advertisements and client trust heuristics ([README.md](./README.md#component-discovery-and-lexicon-mapping)), the VFS host can load optional **filesystem projector** components so complex Lexicons expose meaningful virtual subdirectories (such as unpacking a CAR source archive, presenting a collaborative document as Markdown, or showing backlinks as symlinks):

```wit
package watproto:vfs@0.1.0;

interface projector {
  use watproto:core/types@0.1.0.{nsid, record-data};

  enum entry-kind {
    file,
    directory,
    symlink,
  }

  record dir-entry {
    name: string,
    kind: entry-kind,
    size: u64,
    target: option<string>,   // For symlinks (e.g. into .blobs or another /at/ path)
  }

  collections: func() -> list<nsid>;

  /// List synthetic entries inside a projected record directory.
  list-dir: async func(
    rec: record-data,
    subpath: list<string>,
  ) -> result<list<dir-entry>, string>;

  /// Read bytes of a synthetic file inside a projected record directory.
  read-file: async func(
    rec: record-data,
    subpath: list<string>,
    offset: u64,
    length: u64,
  ) -> result<list<u8>, string>;
}

world vfs-projector {
  import watproto:core/repo-read@0.1.0;
  export projector;
}
```

## Realization tier 2: Mounting into Linux-in-Wasm in a browser tab

The pure WASI tier runs only software compiled to WASI 0.3 components. Developers and power users also have decades of existing POSIX software — `bash`, `git`, `ripgrep`, `sqlite3`, `python`, `vim`, `awk`, compilers — that already runs inside Wasm-compiled Linux kernels (`unkernel`, WebVM) in a browser tab.

The exact same AT Protocol VFS backend can be exposed to a browser-hosted Linux kernel through a **9P2000.L** or **virtio-fs** device bridge:

```mermaid
flowchart LR
  tab["Browser Tab"] --> linux["Linux Kernel in Wasm (unkernel / WebVM)"]
  linux -->|"9P / virtio-fs mount at /at, /pds, /pkg"| bridge["JS / Wasm ATProto VFS Bridge"]
  bridge --> idb["IndexedDB / OPFS Content-Addressed Cache"]
  bridge --> net["PDSes, Slingshot, Relays, Checksum Log"]
  linux -->|"binfmt_misc for .wasm"| wasmrt["WASI 0.3 Component Runner"]
```

Three things happen when the two meet:

1. **Unmodified Unix tools over decentralized data.** Opening a browser tab gives an instant Linux shell where `cd /at/alice.bsky.social`, `rg`, `jq`, `git`, and shell scripts operate directly on live, cryptographically verified AT Protocol repositories with zero local installation.
2. **`binfmt_misc` for on-protocol Wasm components.** Registering WebAssembly binaries with Linux's `binfmt_misc` handler (or a thin wrapper shim) delegates execution of `.wasm` files under `/pkg/` to the host's WASI 0.3 component runner — preserving capability isolation even when invoked from inside a Linux shell pipeline.
3. **Composable developer environment.** A user can inspect an AT Protocol PDS, diff two package releases with `diff -ru /pkg/acme/router/1.4.1/src /pkg/acme/router/1.4.2/src`, write a quick script against `/firehose/...`, or author and test a new Zena Wasm plugin entirely inside a browser tab.

## Caching, consistency, and writes

Filesystems assume fast, mostly synchronous metadata queries (`stat`, `readdir`), whereas AT Protocol spans remote PDSes across the internet. Making the VFS feel responsive requires four mechanisms:

- **CAR-level prefetching and MST caching.** Fetching a repository's MST blocks (or syncing via an edge cache like Slingshot) once per account makes subsequent `ls`, `stat`, and `cat` calls inside `/at/<did>/` hit memory or IndexedDB with zero network round trips.
- **Lazy blob range reads.** Blobs under `.blobs/<cid>` are fetched only when opened and read, using HTTP `Range` requests (`com.atproto.sync.getBlob` with `Range`, already implemented in `packages/watproto/pds`) and cached locally by CID forever since CIDs are immutable.
- **Explicit freshness boundaries.** By default, an account's cached commit head refreshes on a short TTL or when the user writes `refresh` to `/at/<did>/.meta/head` (or subscribes via a relay cursor). Reading `.cbor` or `.cid` always verifies hashes against the signed commit root so a misbehaving cache cannot forge records.
- **Write isolation.** All mounts under `/at/` and `/pds/` are read-only unless explicitly authenticated for a specific user DID and collection scope via OAuth. Writing an invalid record or touching a collection outside the granted OAuth scope returns `EACCES` or `EINVAL`, with the detailed XRPC error message readable from `.commit`.

## Open questions

- **Large collections and `readdir`.** Some AT Protocol accounts have hundreds of thousands of records in one collection (for example, `app.bsky.feed.like`). A naive `ls` would trigger massive pagination; should collection directories expose paginated or date-sharded views (or cap default `readdir` with a synthetic `.all` or `.cursor` mechanism)?
- **Record filename collisions and escaping.** AT Protocol `rkey` syntax allows characters safe for POSIX filenames, though synthetic extensions (`.json`, `.cbor`) and directory projections (`<rkey>/`) could collide if an `rkey` literally ends in `.json`. Reserving a layout (such as always putting raw files inside `<rkey>/` or under separate `records/` and `json/` trees) avoids ambiguity.
- **Private Spaces in the namespace.** How should AT Protocol Spaces (permissioned, encrypted or access-controlled repositories) appear in `/at/` — under `/at/<did>/spaces/<space-id>/` once unlocked by an OAuth/space credential, and hidden or returning `EACCES` otherwise?
- **Bridging WASI 0.3 async streams with POSIX blocking reads.** In Tier 1 (WASI 0.3), filesystem reads and firehose streams are natively async. In Tier 2 (Linux-in-Wasm over 9P/virtio-fs), the kernel expects asynchronous virtqueue/9P responses served from a worker thread (`SharedArrayBuffer` + `Atomics.wait` in browsers), which constrains how the browser host schedules network fetches.
