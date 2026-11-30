# Labelers

Status: **Proposed.** Nothing here is built yet. It is the design of the
labeler in [package-manager.md](package-manager.md), "Labelers" and
"Abuse and moderation" (#668).

## Overview

An atproto **label** is a short value that one account, a **labeler**,
puts on another account or on a record, and signs. For example, the Zena
project's labeler can say that the release record
`at://did:plc:abc…/dev.zena-lang.package.release/1.2.0` is `malware`. Anyone
can run a labeler, and each client chooses which labelers it follows and
what each label does there.

The package manager uses labels for what neither a package's maintainers
nor the App View's records can say about a package: that a release is
malicious, that a package's identity was taken over, that a release record
changed after the checksum log recorded it, or why something was taken
down. `zena` refuses or warns about what the labelers it follows have
labeled, and the App View's pages show the labels.

The parts:

- **The labeler**, `packages/labeler`: a Zena service of its own, which
  keeps labels, signs them and serves them. It serves two labelers: Zena's,
  and a test labeler for trying labels on production without anyone
  following them.
- **The App View** collects labels from labelers for its pages, and for
  `zena`, through a new method.
- **`zena`** follows the labelers the workspace's manifest names, Zena's
  by default, and applies their labels in `zena pkg add`, `update` and
  `fetch`.

## Labels in atproto

This section summarizes the atproto label specification
(https://atproto.com/specs/label) and the lexicons
`com.atproto.label.defs`, `com.atproto.label.queryLabels` and
`com.atproto.label.subscribeLabels`.

**A label** has these fields:

| Field | Meaning                                                                                                                   |
| ----- | ------------------------------------------------------------------------------------------------------------------------- |
| `ver` | The label format's version, 1.                                                                                            |
| `src` | The labeler's DID.                                                                                                        |
| `uri` | What is labeled: an account's DID, or a record's `at://` URI.                                                             |
| `cid` | Optional: the one version of the record the label is about.                                                               |
| `val` | The value: lowercase ASCII letters and inner `-`, at most 128 bytes. A leading `!` marks a global value, such as `!hide`. |
| `neg` | Optional: true takes back an earlier label with the same `src`, `uri` and `val`.                                          |
| `cts` | When the label was made. Of two labels with the same `src`, `uri` and `val`, the later one counts.                        |
| `exp` | Optional: when the label stops counting.                                                                                  |
| `sig` | The signature.                                                                                                            |

**Signing.** The signature is over the label without `sig`, encoded as
deterministic DAG-CBOR and hashed with SHA-256, made with the key the
labeler's DID document lists as `#atproto_label`, as a commit's signature
is made (`atproto/repo`). A label whose labeler lists no `#atproto_label`
key is not valid. Labels have no domain separation, so a label must hold
no field beyond these, or its signature could be taken for another kind of
signed object's.

**The labeler's DID document** names the key and a service with the id
`#atproto_labeler`, of type `AtprotoLabeler`, whose endpoint is an origin
with no path. There it serves:

- `com.atproto.label.queryLabels`: the labels on the subjects that
  `uriPatterns` names, each a full URI or DID, or a prefix ending in `*`;
  optionally only those from `sources`; at most 250 a page, with a
  `cursor`.
- `com.atproto.label.subscribeLabels`: every label, in order, over a
  WebSocket, from a sequence number on.

**Choosing labelers per request.** A client names the labelers whose
labels it wants in the request header `atproto-accept-labelers`, as
`did:web:labels.example, did:plc:abc;redact`. The service answers with
`atproto-content-labelers`, naming the labelers it could ask. With no
header, the service uses its own default labelers, and with an empty
header, none.

## Label values

Zena's labeler uses these values. Each has a default action in `zena`,
which a workspace can change (see [`zena`](#zena)), and it means the same
on the test labeler.

| Value             | On                                 | Meaning                                                             | Default in `zena` |
| ----------------- | ---------------------------------- | ------------------------------------------------------------------- | ----------------- |
| `malware`         | a release, or a package's DID      | The release, or every release of the package, is malicious.         | refuse            |
| `release-mutated` | a release, with its new CID        | The release record changed after the checksum log recorded it.      | refuse            |
| `compromised`     | a package's DID                    | Someone other than its maintainers controls the package's identity. | refuse            |
| `legal`           | a release, a package or a scope    | Taken down for a legal notice.                                      | refuse            |
| `spam`            | a package, a scope or a maintainer | Taken down as spam.                                                 | refuse            |
| `impersonation`   | a package, a scope or a maintainer | Taken down for pretending to be another project or person.          | refuse            |

`zena` gives the global values `!hide` the action refuse and `!warn` the
action warn, whichever labeler puts them on. It shows any other value from
a labeler it follows as a warning.

**Actions.** _Refuse_ on a release means choosing a version skips it, as
it skips a retracted one, and fetching it, though the lockfile pins it,
fails with the label's value and labeler. On a package it means the same
for all of its releases. _Warn_ prints the label and goes on. _Ignore_
does nothing. `zena` applies the labels on packages and their releases;
the labels on scopes and maintainers are for the App View, which shows
them, and later refuses calls from labeled maintainers.

## The labeler

`packages/labeler` is a server written in Zena, deployed from the image
the App View and padstone come from, as a third Cloud Run service. One
service serves both labelers, each at a host name of its own, since an
atproto `did:web` is a host name with no path:

| Labeler | DID (production)                        | Staging                                         |
| ------- | --------------------------------------- | ----------------------------------------------- |
| Zena's  | `did:web:labels.pkg.zena-lang.dev`      | `did:web:labels.pkg-staging.zena-lang.dev`      |
| Test    | `did:web:labels-test.pkg.zena-lang.dev` | `did:web:labels-test.pkg-staging.zena-lang.dev` |

The names are in the zones the deploy scripts keep, and the App View
reserves `labels` and `labels-test` as scope names. The service answers for
the labeler whose host a request names: its DID document at
`/.well-known/did.json`, and its labels.

- **Keys.** Each labeler signs with a Cloud KMS key of its own, in a
  hardware security module, as the App View's signing key is. Its DID
  document lists the key as `#atproto_label`. Rotating a key changes the
  document; the labeler then signs again, with the new key, the labels it
  answers with, keeping their `cts`.
- **Storage.** Firestore, under a tenant of its own (`LABELER_TENANT`):
  each label in `labels/{seq}`, with a sequence number per labeler, and the
  current label for each `src`, `uri` and `val` beside it, which
  `queryLabels` reads. A negation replaces the label it takes back, so a
  client that had the label learns that it no longer counts.
- **Methods.** `com.atproto.label.queryLabels`, public. Labeling,
  `dev.zena-lang.labeler.createLabel`, which takes the labeler, the
  subject (`uri`, optionally `cid`), the value, `neg`, an optional `exp`,
  and a reason the labeler keeps to itself; it answers with the signed
  label. Its callers are the labeler's admins (`LABELER_ADMIN_DIDS`), with
  service-auth tokens from their PDSes, as the App View's admins call the
  App View, and later the App View itself, for takedowns. Each call is in
  the labeler's activity log with its caller and reason, which only its
  admins read. `dev.zena-lang.labeler.describeLabeler` answers with the
  values above as `com.atproto.label.defs#labelValueDefinition`s, for
  clients that do not know them.
- **`subscribeLabels`** comes later. It needs WebSocket support in
  `zena:http` and in the runtime, which have none. Neither the App View nor
  `zena` needs it: both ask with `queryLabels`. Services other than ours
  that follow Zena's labeler will need it.

**`zena pkg label`.** An admin labels from the command line:

```sh
zena pkg label add acme:router@1.2.0 malware --reason "steals tokens"
zena pkg label remove acme:router@1.2.0 malware
zena pkg label add acme:router@1.2.0 malware --labeler did:web:labels-test.pkg.zena-lang.dev
```

`<package>@<version>` labels the release record, with its CID; a package,
scope or person alone labels its DID. `--labeler` defaults to Zena's
labeler. `remove` publishes the negation. The command signs in to the
labeler as the registry commands sign in to the App View, so `zena`'s
OAuth scope gains `rpc:dev.zena-lang.labeler.createLabel?aud=*`, and a
maintainer signed in before that signs in again.

## The App View

**Which labelers.** The App View has default labelers,
`APP_VIEW_LABELERS`, which production's settings set to Zena's labeler.
Its pages show the labels from those. An admin can turn on the test
labelers, `APP_VIEW_TEST_LABELERS`, for their own pages, from `/admin`;
the choice is kept in a cookie, and every page that shows labels says when
it is on. A method answers with the labels from the labelers its request
names in `atproto-accept-labelers`, or from the defaults without the
header.

**Collecting labels.** For each labeler in play, the App View asks
`queryLabels` for the subjects of the page or the call: each package's or
scope's DID, and `at://<DID>/*` for its records. It checks each label's
signature against the labeler's DID document, as the specification asks
of a service that receives labels, and drops a label that does not check,
has expired, or was taken back. It keeps the labels it got for a minute,
per labeler and subject. A labeler it cannot reach, or whose DID document
names no labeler service or key, is left out of `atproto-content-labelers`.

**Pages.** The package page shows its package's labels and its releases'
labels beside each version, the scope and person pages theirs, and each
label's value, labeler and time. A refuse value is shown as an alert, and
the others as notes.

**`dev.zena-lang.registry.getLabels`**, the method `zena` calls, takes up
to 100 DIDs as `subjects`, and answers with the labels on each and on its
records, from the labelers in `atproto-accept-labelers`, each label in
full, with its signature. It takes up to 10 labelers.

## `zena`

**Which labelers.** The root `zena-package.json` names the labelers the
workspace follows and what their values do:

```json
{
  "labelers": {
    "did:web:labels.pkg.zena-lang.dev": {"compromised": "warn"},
    "did:web:labels.reviews.example": {"vulnerable": "refuse"}
  }
}
```

Without `labelers`, the workspace follows Zena's labeler. With it, the
workspace follows exactly the labelers it names, so `"labelers": {}`
follows none. A value takes its action from the labeler's entry, else its
default from [Label values](#label-values), else warn. `ZENA_LABELERS`
names more labelers, separated by commas, for one run, with the defaults:
`ZENA_LABELERS=did:web:labels-test.pkg.zena-lang.dev zena pkg add …`
applies the test labeler's labels.

**When.** `zena pkg add` and `zena pkg update` ask the registry's App View
for the labels on every package version selection reaches, in one
`getLabels` call with the workspace's labelers in
`atproto-accept-labelers`, and apply them while choosing versions.
`zena pkg fetch` asks about the pinned releases before it downloads them.
`zena` checks each label's signature against its labeler's DID document,
so an App View cannot make up a label, and says which of the workspace's
labelers the App View could not ask. A workspace that pins a release a
labeler has since labeled refuse has to update it away.

**When the App View cannot answer**, `add` and `update` stop, since they
may be about to choose a release the App View would have shown labeled.
`fetch` warns and goes on: its pins were checked when they were chosen, and
a build should not wait on the App View.

## Tests

- **Labels.** `atproto/label` signs and checks labels against vectors made
  with the reference implementation's label signing, whose package and
  version are recorded beside them, as `packages/watproto/atproto/test/fixtures/`
  records its other vectors.
- **The labeler.** Its tests run it in memory with a software key:
  labeling, negation, expiry, `queryLabels` patterns and paging, and the
  callers it refuses.
- **End to end.** `tests/fixtures/publish-stack.zena`, which runs the App
  View and padstone for the CLI's tests, runs the labeler too, with both
  labelers. A test publishes a package, labels a release with the test
  labeler, and checks that the package page shows the label only with the
  test labelers turned on, that `zena pkg add` refuses the release only
  with `ZENA_LABELERS` naming the test labeler, and that a negation lifts
  the refusal.
- **Live, on production.** An admin labels a release of a package in a
  scope made for trying things, with the test labeler; turns on the test
  labelers on `/admin` and sees the label on the package's page; runs
  `zena pkg add` with `ZENA_LABELERS` naming the test labeler and sees it
  refused; and removes the label. Nobody else sees any of it, since
  nothing follows the test labeler by default.

## Work

1. `atproto/label`: the label, its encoding, signing and checking, the
   `queryLabels` client, and the `atproto-accept-labelers` header.
2. `packages/labeler`: storage, the two labelers, `queryLabels`,
   `createLabel`, `describeLabeler`, the activity log, its deploy (the
   service, the host names, the keys), and `zena pkg label`.
3. The App View: collecting labels, `getLabels`, the labels on its pages,
   and the test labelers' switch.
4. `zena`: `labelers` in the manifest, `ZENA_LABELERS`, and labels in
   `add`, `update` and `fetch`.
5. Later: `subscribeLabels`, with WebSockets in `zena:http`; the App View's
   takedowns labeling what they take down (#667); `release-mutated` from
   the checksum log; a `require` action, for a workspace that takes only
   releases a labeler marked `reviewed`; and the App View refusing
   maintainers whom other labelers, such as Bluesky's moderation, mark as
   spam.

## Open questions

- **A compromised package's successor.** package-manager.md says a labeler
  marks a taken-over package `compromised` and names its new DID. A label
  holds a value and nothing else, so the new DID has to be named
  elsewhere, by whatever moves a package, which has no design yet.
- **A labeler's own repository.** Bluesky's apps read what a labeler's
  values mean from a declaration record in its repository. A `did:web`
  labeler here has none, and `describeLabeler` answers instead. If other
  atproto apps are to show Zena's labels, the labelers need accounts with
  repositories, as on padstone.

## Alternatives considered

- **Labeler accounts the App View manages on padstone.** The App View
  would create the labelers as it creates scope accounts, with PLC
  documents and repositories for declaration records, and serve their
  labels itself. That adds nothing to deploy. A separate service keeps the
  label keys and the labeling out of the App View, so the labeler can be
  run and trusted apart from it, and others can run the same software.
- **The App View's own DID as the labeler.** Simplest for one labeler, but
  the test labeler would still need a DID made another way.
- **Bluesky's Ozone.** A labeler with both endpoints, a reports queue and a
  review page, but on Node.js and Postgres, with a page built around
  Bluesky's posts and profiles, and takedowns through `com.atproto.admin`
  methods padstone does not have.
- **Test values in Zena's labeler**, such as `test-malware`, which clients
  ignore unless asked. One labeler fewer, but test labels would go out
  with Zena's labeler's real ones, and test values would not behave as the
  real ones do.
- **`zena` asking each labeler itself.** `zena` would call `queryLabels` on
  every labeler it follows, so no App View could leave a label out. Going
  through the App View takes one request instead of one per labeler; `zena`
  still checks every signature, so the App View can leave labels out but
  not make them up.
- **Labelers in each person's configuration**, as Bluesky's apps keep
  them. Two people on one workspace, or a person and CI, could then get
  different versions from `zena pkg add`.
