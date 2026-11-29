# ZenaFX as an AT Protocol Application Browser

## Status

- **Status**: Proposed high-level design.
- **Date**: 2026-11-29
- **Depends on**: [README.md](./README.md), [portable-compute.md](./portable-compute.md), [zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md), and [zenafx-ui.md](../zenafx-ui.md).

## Overview

ZenaFX (`packages/zenafx` for native desktop via `zfx`, and `packages/zenafx-web` for web browsers) is a sandboxed graphical runtime that loads WebAssembly components over the network, lays out retained UI scenes (`taffy`, `parley`, `vello_cpu`), draws unspoofable host chrome, and manages navigation and content-addressed asset manifests ([zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md)).

ZenaFX's architecture aligns directly with AT Protocol:

- ZenaFX already treats a package as a signed, content-addressed manifest of components and assets; AT Protocol package releases store `component` artifacts and content-addressed blobs with CIDs verified in a transparency log.
- ZenaFX already isolates every loaded component behind explicit WIT capabilities and draws its own location bar above the content area so untrusted UI cannot spoof provenance.
- ZenaFX already runs the same unmodified `.wasm` component natively (`zfx`) and inside a standard web browser (`zenafx-web`).

Adding an `at://` resolver and AT Protocol host interfaces turns ZenaFX into a browser for on-protocol applications, custom Lexicon viewers, and interactive embeds. Because ZenaFX is part of this project, its current implementation gaps (such as unfinished pointer routing, accessibility, or blob-backed assets) are work to build out, and impose no architectural constraint on what the browser host can support.

## Resolving `at://` locations

[zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md#what-a-location-is) splits every ZenaFX location into two parts: the component identity (changing it triggers a **navigation** that replaces the window's root store) and the `?query#fragment` suffix (changing it triggers an in-component **transition**).

Extending ZenaFX's location scheme to `at://` handles two distinct addressing modes:

1. **Direct component navigation (an application).**
   ```
   at://<pkg-did-or-handle>/dev.zena-lang.package.release/<version>?<query>#<fragment>
   ```
   or a shorthand package URI resolved through the package manager:
   ```
   at+pkg://<scope>:<name>[@<version>]?<query>#<fragment>
   ```
   The host fetches the release record, verifies its CID against the checksum log, checks its WIT world against the ZenaFX UI world, and instantiates the component as the window root.
2. **Data-first navigation (a record or repository).**
   ```
   at://<account-did-or-handle>/<collection>/<rkey>?<query>#<fragment>
   at://<account-did-or-handle>/<collection>
   at://<account-did-or-handle>
   ```
   Here the URL names a record or repository. The browser resolves the target record (or repository listing), determines its Lexicon (`$type`), selects a ZenaFX viewer component for that Lexicon, and passes the `at://` target to the viewer.

Navigating between two records that use the same viewer component (for example, clicking from one blog post to another, or browsing files inside one package) can be handled as a transition inside the running viewer when the target uses the same viewer CID and capability grant, avoiding full store teardown on every click.

## Viewer discovery and trust chain

When a user opens a data-first `at://` URI, the browser selects which ZenaFX component to run. Components advertise on protocol which Lexicons (`nsid` or prefix) and WIT worlds they handle; an indexer collects those advertisements along with labels, likes, and ownership metadata ([README.md](./README.md#component-discovery-and-lexicon-mapping)). Because the data author and the application author are often different parties, the browser resolves a viewer using client-controlled heuristics:

```mermaid
flowchart TD
  uri["Open at://did/collection/rkey"] --> fetch["Fetch record & read $type"]
  fetch --> user{"User has pinned a viewer for $type?"}
  user -->|"Yes"| verify["Verify component CID against checksum log & labelers"]
  user -->|"No"| idx["Query component indexer for ($type, zenafx-atproto-app)"]
  idx -->|"Candidates found"| rank["Filter by labelers & rank by heuristics (trusted signers, likes, endorsements)"]
  idx -->|"None"| fallback["Built-in generic DAG-CBOR / record inspector"]
  rank --> policy{"Top candidate meets auto-trust policy or user confirms?"}
  policy -->|"Yes"| verify
  policy -->|"No"| fallback
  verify -->|"Valid"| run["Instantiate component in isolated Store with scoped bindings"]
  verify -->|"Mutated / Labeled malicious"| block["Refuse load & show provenance warning in host chrome"]
```

1. **User-pinned viewers.** Users can bind their preferred viewer component for any Lexicon or prefix (for example, always opening `app.bsky.*` records in their preferred Bluesky client component, or `dev.zena-lang.package.*` in a specific package explorer).
2. **Indexed self-advertisements and heuristics.** When the user has no pin, the browser queries a component indexer for published components advertising support for the record's `$type` and the ZenaFX browser world. The client filters and ranks candidates using local heuristics:
   - Preferring official components signed or owned by trusted accounts (such as the Lexicon's authority DID, user-configured organizations, or accounts the user follows).
   - Excluding components flagged by subscribed moderation or security labelers, or missing from the configured checksum log.
   - Ranking remaining candidates by community signals such as likes and endorsements, and letting the user pick from alternatives in the host chrome.
3. **Built-in fallback inspector.** If no viewer is found, or if the user declines to run an unfamiliar component, ZenaFX renders the record using its built-in generic inspector (displaying the verified DID, handle, CID, raw fields, blob previews, and linked `at://` records).
4. **Trust verification before download.** Before fetching the component binary, the browser verifies the release against the configured checksum log (C2SP `tlog-tiles`), checks subscribed labelers for abuse or mutation labels, and reads the small WIT blob to display what capabilities the component requests.

## Host chrome and identity provenance

In [zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md#the-chrome), the host draws the URL bar outside the content area so components cannot paint over it. For AT Protocol browsing, the host chrome carries three security-relevant indicators that content components cannot forge:

- **Target identity.** The verified handle and DID of the data being viewed, plus whether the record's MST proof and signature checked out.
- **Component provenance.** Which package (scope, name, version, publisher DID) is currently rendering the screen, distinct from the data's author — so the user can always tell _whose data_ they are viewing and _whose code_ is displaying it.
- **Active identity and grants.** Which AT Protocol account the user is currently signed into (if any) and what capabilities this component holds (for example, `read-only`, `write: com.example.doc.*`, `network: appview.example.com`).

OAuth sign-in, write confirmation dialogs, and capability prompts are always rendered by the host chrome, never by the untrusted component.

## Capabilities and AT Protocol WIT bindings

A ZenaFX component runs with zero ambient authority. To interact with AT Protocol, the browser binds a subset of `watproto:browser@0.1.0` interfaces according to the user's grant for that component:

```wit
package watproto:browser@0.1.0;

interface session {
  use watproto:core/types@0.1.0.{did, handle, nsid, rkey, dag-cbor, cid, xrpc-error};

  /// The signed-in user's identity, if the user granted identity visibility.
  current-account: func() -> option<tuple<did, handle>>;

  /// Request a write to the user's repository.
  /// The host checks granted Lexicon scopes and may prompt the user in host chrome.
  put-record: async func(
    collection: nsid,
    rkey: option<rkey>,
    value: dag-cbor,
  ) -> result<tuple<rkey, cid>, xrpc-error>;

  delete-record: async func(
    collection: nsid,
    rkey: rkey,
  ) -> result<_, xrpc-error>;

  /// Call a proxied XRPC method through the user's PDS (atproto-proxy)
  /// or an allowlisted AppView.
  call-xrpc: async func(
    service-did: did,
    method: nsid,
    params: list<tuple<string, string>>,
    body: option<list<u8>>,
  ) -> result<list<u8>, xrpc-error>;
}

interface viewer-target {
  use watproto:core/types@0.1.0.{at-uri, record-data};

  /// The record or location this component was opened to display.
  initial-target: func() -> at-uri;

  /// Stream of target changes when the host performs an in-component transition.
  target-updates: func() -> stream<at-uri>;

  /// Stream of live commit updates for watched DIDs/collections
  /// (backed by a programmable relay HTTP stream or local cache).
  subscribe-updates: async func(
    repos: list<string>,
    collections: list<string>,
  ) -> result<stream<record-data>, string>;
}

world zenafx-atproto-app {
  // Standard ZenaFX UI & asset imports:
  // import zenafx:ui/...;
  // import zenafx:navigation/navigation;
  // import zenafx:assets/assets;

  import watproto:core/repo-read@0.1.0;
  import watproto:core/identity@0.1.0;
  import viewer-target;
  import session;            // Optional; omitted for read-only / anonymous viewers
  import wasi:clocks/wall-clock@0.3.0;

  // Exports standard ZenaFX render/event/navigable interfaces.
}
```

### Capability tiers

Separating read, embed, and write permissions keeps casual browsing safe:

- **Anonymous read-only viewer (default).** Receives `repo-read` (public records and blobs via the browser's cache/Slingshot/PDS fetcher), `identity`, and `viewer-target`. Receives no `session`, no arbitrary `wasi:http`, and no local filesystem. A malicious viewer cannot steal credentials, exfiltrate private data, or post on the user's behalf.
- **Embedded child widget (custom embeds).** A feed client component can spawn a child viewer component for an unfamiliar embedded record (for example, a poll, code snippet, or collaborative doc card inside a social feed) using ZenaFX's child-component slot (`content::child`). The host restricts the child component: it receives only `repo-read` scoped to the embedded record's DID/blobs, no `navigation` grant (so an embed cannot hijack the whole window), and a tight frame-time and memory budget.
- **Interactive app with scoped writes.** When the user clicks "Sign in" or attempts an edit, the host checks the component's requested AT Protocol OAuth scopes (such as `repo:com.example.doc.edit` or `rpc:dev.zena-lang.registry.*`), asks the user to confirm in host chrome, and binds `session` strictly limited to those scopes. The component never sees DPoP keys, refresh tokens, or raw OAuth credentials.

## Assets and blobs

[zenafx-navigation-and-assets.md](../zenafx-navigation-and-assets.md#assets) defines a ZenaFX package manifest listing named assets and their cryptographic hashes, exposed to components as opaque `asset` handles so the host decodes and caches images and fonts once across all components.

On AT Protocol, this maps directly onto existing structures:

- **Package assets** (icons, fonts, bundled images shipped with the app) live as blobs referenced by the package's release record (or as raw blocks inside its archive), keyed by CID in the browser's content-addressed cache.
- **Dynamic record media** (a user's avatar, an image attached to a post, a diagram inside a document) are AT Protocol `blob-ref`s (`(repo_did, cid)`). Extending ZenaFX's `assets` interface with `open-blob(repo: did, cid: cid) -> future<result<asset, string>>` lets the host fetch, verify the CID, decode the image outside the component's memory, upload the GPU texture once, and hand the component an opaque handle. Components never need to bundle PNG/JPEG/WebP decoders or hold raw decoded pixel buffers in Wasm memory.

## Native (`zfx`) and web (`zenafx-web`) parity

Because both `packages/zenafx` and `packages/zenafx-web` run unmodified WASI 0.3 ZenaFX components over the same `zenafx-render` engine:

- **`zfx` (native desktop/mobile)** gives users a standalone AT Protocol browser with persistent local `.cwasm` AOT compilation caches, offline repository caching, OS keychain OAuth storage, and direct PDS/relay connections without browser CORS limits.
- **`zenafx-web` (web browser)** lets anyone click a link to an `at://` record on the web and run the exact same ZenaFX component inside a `<canvas>` tab, backed by browser IndexedDB caching and CORS-friendly AT Protocol endpoints (PDSes, Slingshot caches, and programmable relays over HTTP).

## Open questions

- **Component-to-component communication for embeds.** When an embedded widget (such as a poll or payment button) completes an action, how should it notify its parent component without breaking isolation? A typed, host-mediated message or simply refreshing the underlying AT Protocol record via `subscribe-updates`?
- **Caching and offline editing.** Should the browser's local AT Protocol cache support offline read-only browsing of previously visited repos and queued local drafts that commit once connectivity returns?
- **Bandwidth and cold-start size in `zenafx-web`.** Native `zfx` compiles and caches `.cwasm` once; in `zenafx-web`, downloading a large Wasm component per unfamiliar Lexicon record could feel slow. Keeping viewer components small (Zena's Wasm-GC output is compact because the runtime and UI renderer live in the host) and sharing common library components across viewers will matter here.
- **Accessibility and text selection.** Because ZenaFX renders through `zenafx-render` with no browser DOM, the host's accessibility tree and clipboard handling must expose record text and links so an AT Protocol browser works with screen readers and copy/paste.
