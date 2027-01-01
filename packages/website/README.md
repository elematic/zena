# @zena-lang/website

The Zena documentation site: [Eleventy](https://www.11ty.dev/) for the build,
[Lit](https://lit.dev/) for the interactive parts, and a port of the
[VitePress](https://vitepress.dev/) default theme for the design.

```bash
./target/release/zena run ./packages/website:serve   # serve _site/ with zena:http
./target/release/zena build ./packages/website:build # production build into _site/
./target/release/zena run ./packages/website:start   # serve _site/ with the Node fallback server
./target/release/zena run ./packages/website:test    # run website unit tests
```

## Running with Docker Locally

The production container runs `server.wasm` under a Linux `x86_64` `zena-run`
binary inside `debian:trixie-slim` (`linux/amd64`).

### On Linux (`x86_64`)

```bash
# 1. Build the Docker image (Zebra runs `build`, `build:server`, and `stage:docker` first)
./target/release/zena run ./packages/website:docker:build

# 2. Run the container locally at http://localhost:8080
./target/release/zena run ./packages/website:docker:run
```

### On macOS

Because the container runs a Linux `x86_64` ELF binary, `stage:docker`
automatically cross-compiles `zena-run` for `x86_64-unknown-linux-gnu` using
`cargo-zigbuild` and `zig`.

In the Nix dev shell (`direnv allow` or `nix develop`), `flake.nix` provides
`cargo-zigbuild`, `zig`, and a `rustc` sysroot containing the
`x86_64-unknown-linux-gnu` standard library out of the box — no `rustup` or
`brew` packages need to be installed manually. The same Zebra commands work
directly (using Docker Desktop's `linux/amd64` emulation on Apple Silicon, or
you can point `ZENA_LINUX_RUNNER=/path/to/zena-run` at any prebuilt Linux
`x86_64` binary):

```bash
./target/release/zena run ./packages/website:docker:build
./target/release/zena run ./packages/website:docker:run
```

### Direct Docker Commands

If you prefer invoking `docker` directly after staging the build artifacts:

```bash
./target/release/zena build ./packages/website:build
./target/release/zena build ./packages/website:build:server
./target/release/zena build ./packages/website:stage:docker
docker build --platform linux/amd64 -t zena-website packages/website
docker run --platform linux/amd64 --rm --init -p 8080:8080 zena-website
```

Press `Ctrl-C` to stop (or run `docker stop zena-website`).

## Deploying

The site runs on Google Cloud Run, built from [`Dockerfile`](Dockerfile) in this
package. You can deploy from **GitHub Actions** (recommended) or locally via
Zebra.

### Deploying from GitHub Actions

[`.github/workflows/deploy-website.yml`](../../.github/workflows/deploy-website.yml)
splits deployment into two jobs:

- **`build`** runs with `contents: read` only, builds `_site/`, `server.wasm`,
  and `zena-run` via Zebra, and uploads the staged Docker context as an
  artifact.
- **`deploy`** runs in the protected `website` GitHub environment with
  `id-token: write`, authenticates via keyless GCP Workload Identity Federation,
  builds and pushes the container image directly to Artifact Registry, and
  deploys to Cloud Run.

#### One-time setup

1. Create a **`website`** environment in GitHub repository settings with a
   required reviewer and a `main`-only deployment branch policy (matching the
   `release` environment).
2. Run the idempotent setup script once with your Google Cloud project ID (the
   `zena-website` Cloud Run service must already exist):

```bash
export ZENA_GCP_PROJECT=<project-id>
./packages/website/scripts/gcp-setup-github.sh
```

The script creates:

- A zero-role `zena-website-runtime` service account for running the Cloud Run
  container.
- A `github-website-deployer` service account with `roles/artifactregistry.writer`
  on the image repository, `roles/run.developer` on the `zena-website` service
  only, and `roles/iam.serviceAccountUser` on `zena-website-runtime` only.
- A Workload Identity Pool and OIDC provider conditioned on the repository's
  numeric `repository_id`, binding `roles/iam.workloadIdentityUser` strictly to
  the `repo:elematic/zena:environment:website` subject.

It then prints the `gh secret set --env website` commands to configure the
masked environment secrets:

- `ZENA_GCP_PROJECT`
- `ZENA_GCP_REGION` (optional, defaults to `us-central1`)
- `ZENA_GCP_REPO` (optional, defaults to `cloud-run-images`)
- `GCP_WORKLOAD_IDENTITY_PROVIDER`
- `GCP_SERVICE_ACCOUNT`
- `GCP_RUNTIME_SERVICE_ACCOUNT`

#### Triggering a deploy

Run the **Deploy Website** workflow from the GitHub Actions UI or with `gh`:

```bash
# Deploy and send live traffic to the new revision
gh workflow run deploy-website.yml -f mode=deploy

# Deploy a preview revision (no live traffic, tagged `next`)
gh workflow run deploy-website.yml -f mode=preview

# Promote the latest revision to 100% live traffic (skips the build)
gh workflow run deploy-website.yml -f mode=promote
```

The `deploy` job waits for environment approval before authenticating to GCP.
To keep the project number out of public logs, the workflow does not print the
`run.app` URL; inspect it locally with `gcloud run services describe` or in the
Cloud Console.

### Deploying locally

Every local deploy command is a Zebra task in [`zebra.json`](zebra.json), invoked
with `./target/release/zena run ./packages/website:<script>`.

Set the project once — everything reads it, and every script fails with a
message before calling `gcloud` if it is missing:

```bash
export ZENA_GCP_PROJECT=<project-id>   # required
export ZENA_GCP_REGION=us-central1     # optional, this is the default
export ZENA_GCP_REPO=cloud-run-images  # optional, this is the default
```

| Script           | What it does                                                                                                                                                                |
| ---------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `deploy:setup`   | One time. Enables the APIs, creates the Artifact Registry repository, and grants Cloud Build push access to it. Idempotent, and replaces any clicking in the Cloud console. |
| `docker:run`     | Builds the image and serves it on `:8080`, for testing locally.                                                                                                             |
| `deploy`         | Builds in Cloud Build, then deploys and sends traffic to the new revision.                                                                                                  |
| `deploy:preview` | Same build, but the revision goes up with no traffic and a `next---` URL to check first.                                                                                    |
| `deploy:promote` | Sends traffic to the newest revision.                                                                                                                                       |

#### Preview & Promote Workflow (Deploy Without Moving Live Traffic)

To deploy a new image to Cloud Run without directing live traffic to it:

```bash
./target/release/zena run ./packages/website:deploy:preview
```

This:

1. Builds `_site/` on the host via Zebra and packages/pushes the image via Cloud Build.
2. Deploys the revision to Cloud Run with `--no-traffic --tag next`.
3. Outputs a preview URL dedicated to the new revision:
   ```
   Preview URL (no live traffic):
   https://next---zena-website-<hash>-<region>.a.run.app
   ```
4. Live traffic to `https://zena-website-<hash>-<region>.a.run.app` continues serving the previous revision uninterrupted.

Once you have verified the preview URL, route 100% of live traffic to the new revision:

```bash
./target/release/zena run ./packages/website:deploy:promote
```

#### Equivalent Direct `gcloud` Commands

If you prefer running raw `gcloud` CLI commands instead of Zebra tasks:

```bash
# 1. Build and push image:
./target/release/zena run ./packages/website:deploy:image

# 2. Deploy preview revision (no live traffic):
gcloud run deploy zena-website \
  --project "$ZENA_GCP_PROJECT" \
  --region "${ZENA_GCP_REGION:-us-central1}" \
  --image "${ZENA_GCP_REGION:-us-central1}-docker.pkg.dev/${ZENA_GCP_PROJECT}/${ZENA_GCP_REPO:-cloud-run-images}/zena-website" \
  --no-traffic \
  --tag next \
  --quiet

# 3. Promote revision to 100% live traffic:
gcloud run services update-traffic zena-website \
  --project "$ZENA_GCP_PROJECT" \
  --region "${ZENA_GCP_REGION:-us-central1}" \
  --to-latest \
  --quiet
```

_(Note: Cloud Run requires at least one initial deploy to the service before `--no-traffic` can be used. If the service does not exist yet, the very first deploy must be `./target/release/zena run ./packages/website:deploy`.)_

The service is deployed public (`--allow-unauthenticated`), which is what a docs
site for testers needs — the alternative requires every reader to hold a Google
account and an IAM grant. Set `ZENA_GCP_ALLOW_UNAUTH` to anything other than
`true` to keep it private.

Nothing prompts. `gcloud` is passed `--quiet` and every prompt is answered by a
flag, because these run under Zebra, which pipes the child's stdio: a prompt
still prints, but keystrokes never reach gcloud, so the terminal echoes the
answer and the command waits forever.

If a local deploy fails at the push step with
`Permission 'artifactregistry.repositories.uploadArtifacts' denied`, re-run
`deploy:setup`. `gcloud builds submit` pushes as Cloud Build's service account
rather than as you, so being able to push from your own machine says nothing
about whether a build can. [`scripts/gcp-setup.sh`](scripts/gcp-setup.sh) grants
that account `roles/artifactregistry.writer` on the repository — scoped to the
one repository, not the project. Which account a build uses depends on the age
of the project and on org policy (Cloud Build used to default to its own
service account and now defaults to the Compute Engine one), so the script
grants whichever of the two exist rather than guessing.

### How deployment works

The site is built on the host first via Zebra (`./target/release/zena build ./packages/website:build`),
which leverages your local Zebra and Cargo caches so incremental builds take
only seconds. The output (`_site/`) contains static HTML, CSS, client JavaScript
bundles, `lsp.wasm`, and pre-compressed `.br` and `.gz` sidecar files.

[`zena/server.zena`](zena/server.zena) is compiled on the host to `server.wasm` (`build:server`),
and [`scripts/stage-docker.js`](scripts/stage-docker.js) stages the Linux `x86_64`
`zena-run` host binary into `packages/website/` (`stage:docker`, automatically
cross-compiling via `cargo-zigbuild` when run on macOS).

The Docker container packages `_site/`, `server.wasm`, and `zena-run` into
`debian:trixie-slim`, and runs `zena-run --precompile /app/server.wasm` during
`docker build` so `server.cwasm` is ahead-of-time compiled inside the image and
container startup needs no JIT compilation.

In GitHub Actions, the runner builds and pushes the Docker image directly to
Artifact Registry. For local deploys, [`cloudbuild.yaml`](cloudbuild.yaml)
packages and pushes the image, while the Cloud Run deploy is a separate step
under your own credentials so the Cloud Build service account needs no
`run.admin` or `iam.serviceAccountUser`.

`docker:build` also packages `_site/`, `server.wasm`, and `zena-run` locally for testing.

### Notes

Ctrl-C stops `docker:run`. If a container is ever orphaned, the escape hatch is
`docker stop zena-website` — that's what `--name` is for.

`zena-run` installs `SIGTERM` and `SIGINT` handlers when running as PID 1 so the
container shuts down cleanly on Cloud Run or Ctrl-C. `docker:run` also
passes `--init` so tini reaps zombies.

The build context for `Dockerfile` and `cloudbuild.yaml` is this package directory
(`packages/website`), with `.dockerignore` and `.gcloudignore` excluding everything
except `_site/`, `server.wasm`, and `zena-run`.

Both `docker:build` and `deploy:image` declare Zebra dependencies on `build`,
`build:server`, and `stage:docker`, so running either one automatically ensures
`_site/`, `server.wasm`, and `zena-run` are fresh before packaging.

Servers in this package:

- [`zena/server.zena`](zena/server.zena) is the `zena:http` static server
  (`./target/release/zena run ./packages/website:serve`), compiled to `server.wasm` and run
  under `zena-run` locally and in the container.
- [`serve-static.js`](serve-static.js) is the standalone Node fallback server
  (`./target/release/zena run ./packages/website:start`).

## Layout

```
lib/                     Build-time modules used by eleventy.config.js
  compress.js              Generates .br and .gz sidecars in _site/ during build
  highlight.js             Shiki, incl. Zena's TextMate grammar
  markdown.js              markdown-it: anchors, custom containers, code groups
  search-index.js          Builds _site/search-index.json from rendered pages
  sidebar.js               Sidebar lookup, flattening, prev/next
  stage-docker.js          Validates/prepares Linux x86_64 zena-run for Docker
  toc.js                   Outline extraction from rendered HTML
scripts/
  scaffold-docs.js         Creates placeholder pages from the sidebar plan
  print-outline.js         Regenerates CONTENT.md from the sidebar plan
  stage-docker.js          Stages zena-run into packages/website for Docker
src/
  _data/                   site, nav, sidebar, eleventyComputed
  _includes/               nav bar, sidebar, outline, doc footer
  _layouts/                base, home, doc, page
  css/                     Stylesheet (see below)
  public/                  Copied verbatim to the site root
  guide/  reference/       Content
zena/
  server.zena              Static HTTP server for _site/ using zena:http
```

## Content

[`src/_data/sidebar.js`](src/_data/sidebar.js) is the source of truth for site
structure. Each leaf carries an `outline` — the sections that page is meant to
cover — which makes the sidebar the content plan as well as the navigation.

To add a page:

1. Add it to the sidebar with an `outline`.
2. `./target/release/zena run ./packages/website:scaffold` — creates the stub and updates
   [`CONTENT.md`](CONTENT.md). Existing files are never modified.
3. Write it, and drop the `status: Draft` front matter when it's real.

Prev/next links, the search index, and the outline rail are all derived, so
none of them need touching.

### Markdown extras

Beyond CommonMark, pages can use:

- `::: tip` / `note` / `info` / `important` / `warning` / `danger` — callouts
- `::: details Summary` — a collapsed block
- ` ```zena ` — highlighted with the same grammar the VS Code extension uses
- ` ```zena [main.zena] ` — the label shows in the corner of the block

Tabbed code groups have no syntax of their own; write the markup, with ordinary
fences inside. Add `vertical` to put the tabs down the left rather than across
the top. The blank lines are load-bearing — they end each HTML block so
markdown-it parses the fence between them:

````md
<zena-code-group class="code-group">

<figure>
<figcaption>zena-js</figcaption>

```bash
zena build main.zena --target zena-js
```

</figure>

</zena-code-group>
````

## Styling

`src/css/theme/` began as the VitePress 1.6.4 default theme and is now ours.
Class names are unprefixed and kebab-case (`button`, `sidebar-item`, `prose`,
`icon-chevron-right`); only the design tokens still carry the upstream `--vp-`
prefix. Zena's own decisions live in `src/css/brand.css` and
`src/css/zena-components.css`.

See [`src/css/theme/README.md`](src/css/theme/README.md) for the file-by-file
provenance, the five renames that needed more than a mechanical strip, and two
caveats worth knowing before editing: base rules must precede their media
queries, and several selectors are deliberate `>` chains so they don't capture a
nested component's `.container` or `.content`.

## Interactivity

Everything interactive is a Lit element in
[`@zena-lang/website-client`](../website-client), bundled by esbuild from an
Eleventy `before` hook so the dev server rebuilds it on change.

All of them render into **light DOM**, so the global stylesheet applies to them
exactly as it does to server-rendered markup. Most only enhance HTML Eleventy
already produced — the sidebar, outline, and nav all work without JavaScript.

The playground is the exception: it is a published package,
[`@zena-lang/playground`](../playground), with its own shadow DOM, imported by
the client bundle. It loads `lsp.wasm` relative to its own module URL, so the
Eleventy passthrough copies that binary to `js/lsp.wasm`, next to the bundle,
and its worker gets a second esbuild entry point at `js/worker/`.
