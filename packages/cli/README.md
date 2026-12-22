# Zena CLI (`zena`)

The `zena` command: build, type-check, run, test and verify Zena programs,
run zebra build targets, format and lint source, extract API docs, benchmark,
serve a language server, and manage packages.

The command is a Zena program. `zena/main.zena` and the files beside it
are the **CLI module**, compiled to `out/zena.wasm` with the compiler,
zebra, zenadoc, the verifier, the linter, the language service and the
formatter linked in. `zena` is the Rust binary that runs it on wasmtime. See
[docs/design/cli-module.md](../../docs/design/cli-module.md).

The registry-side pieces (engine configuration, the `.cwasm` cache, the
stack-trace, `zena:process` and `zena:wasm` imports) live in the
[`zena-runtime`](../runtime-wasmtime) crate. [`zena-run`](../zena-run) embeds
the same crate to run any compiled module.

## Building

```bash
./target/release/zena build ./packages/cli:build
```

That builds the Rust binary (`build:cargo` / `build:binary`), then the compiler
from the checked-in bootstrap, then the CLI module with that compiler
(`build:module`). From a clean checkout without `./target/release/zena`, run
`cargo build --release -p zena` first.

## Usage

```bash
zena run examples/hello-world.zena
zena build main.zena -o main.wasm
zena test packages/stdlib/tests
zena build ./packages/zebra:test   # a build target, run with zebra
zena --help
zena <command> --help
```

Global flags go before the command: `-g` / `--debug` names functions in
compiled modules and turns off inlining, so traps name them, and compiles
`debug` contract clauses; `-O <0|1|2|s>`
sets the optimization level (default `1`); `-v` / `--verbose` prints more
of what the command does.

## Commands

| Command                                                                                            | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| -------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `build <file.zena> -o <out.wasm\|.wat>`                                                            | Compiles a file. `--target` (`zena-component`, `component`, `js`, `zena-js`, `core`), `--wit` and `--world` for components, `--extension-wit` to check the world against an extension's WIT, `--verify[=strict]`, `--report[=text\|json]`, `--trust-spec`, `--replay`, `--time`.                                                                                                                                                                                                                                                                                                                                                                                      |
| `build [target]`                                                                                   | Runs a build target with zebra, such as `build`, `build test`, or `build ./packages/zebra:test`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `check [paths...]`                                                                                 | Type-checks files or directories without emitting WebAssembly, or checks the current package when no paths are given. `--target`, `--time`, `--verbose`, `--verify[=strict]`, `--report[=text\|json]`, `--trust-spec`, `--replay`.                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `run <file.zena\|file.wasm\|target> [-- args...]`                                                  | Compiles through the compile cache and runs a file (`--dir HOST[::GUEST]`, `--allow-spawn`, `--allow-extensions`, `--invoke <fn>`, `--no-cache`, `--time`), or runs a script target from `zena-package.json`, `zebra.json`, or `package.json` (`run test`, `run ./packages/zebra:test`).                                                                                                                                                                                                                                                                                                                                                                              |
| `test [paths or globs...]`                                                                         | Runs the current package's `test` target with zebra when no paths or filters are given (running `"type": "zena:test"` steps and zero-config `zena-package.json` packages in-process; `-j`, `-w`, `--force`, `--no-cache`, `-- <args...>`), or runs `*_test.zena` files in parallel (`-f` / `--filter`, `--exclude <glob>`).                                                                                                                                                                                                                                                                                                                                           |
| `fmt [--write \| --check] <files...>`                                                              | Formats Zena files, printing the result, rewriting the files, or failing if any is not formatted.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `lint [--fix] <paths...>`                                                                          | Reports what the lint rules find, or with `--fix` applies the fixes the type checker accepts. `--only`, `--skip`, `--list-rules`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `check --verify[=strict] [--report[=text\|json]] [--trust-spec] [--replay] [--verbose] [paths...]` | Type-checks, then asks the static verifier whether contract clauses can fail, printing each fault with counterexample arguments. With no paths, verifies the current package from its public API and writes `zena-proofs.json` beside `zena-package.json`. `--verify=strict` (or `"verify": "strict"` in `zena-package.json`) fails on any unproved clause, refinement cast, or provable trap. `--report[=text\|json]` prints a verification coverage report (collecting trap stats without failing on unproved traps unless `--verify=strict` is active). `--trust-spec` skips uncached `spec` clauses; `--replay` re-verifies dependency proof records. `--target`. |
| `pkg init [dir] [--name <name>] [--scope <scope>]`                                                 | Writes a `zena-package.json` in the current directory, or `dir`, made if need be: the directory's name or `--name`, version 0.1.0. Refuses an existing manifest.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `pkg add <package>[@<version>] [--name <local>]`                                                   | Adds a published package to the current package's dependencies, pins versions in `zena-lock.json`, and fetches them. `--allow-changed`, `--duplicates allow\|warn\|error`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `pkg update [<name>...]`                                                                           | Selects again, without keeping the pins of the named dependencies or of all, so each gets the latest version its ranges allow that is not retracted. `--allow-changed`, `--duplicates allow\|warn\|error`.                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `pkg fetch`                                                                                        | Fetches the packages `zena-lock.json` pins into the package cache.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `pkg link <path> [--name <local>] [--all]`                                                         | Links a local package or workspace directory into `.zena/links.json` without modifying `zena-package.json`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `pkg unlink [<name>...] [--all]`                                                                   | Removes one or more local package links from `.zena/links.json`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `pkg links [--json]` (`pkg list`)                                                                  | Lists active local package links in `.zena/links.json`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `pkg login <handle or DID> [--no-browser \| --password-stdin]`                                     | Signs in to your atproto account with OAuth in the browser (or with an app password via `--password-stdin`) to publish.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `pkg logout`                                                                                       | Ends the session `pkg login` started.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `pkg publish [--scope <name> --yes] [--registry <url>]`                                            | Publishes the package you are in at its manifest's `version`, creating it on the registry first, in the scope `--scope` names, when it has no `did`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `pkg create --scope <name> --yes [--registry <url>]`                                               | Creates the package you are in on the registry, and writes its DID into `zena-package.json`, without publishing.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `pkg retract <version> [--reason <text>] [--package <pkg>]`                                        | Retracts a published version: builds that pin it keep it, and version selection skips it.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `pkg approve [<package>@]<version> \| <scope> \| <package> [--yes]`                                | Shows a release, or changes to who belongs, waiting for approval, and with `--yes` approves them.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `pkg scope <subcommand>`                                                                           | Manages scopes: `create`, `info`, `maintainers`, `add`, `remove`, `settings`, `policy`, `profile`, `upgrade`, `join`, `leave`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `pkg org <subcommand>`                                                                             | Manages organization members: `add`, `remove`, `members`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `pkg team <subcommand>`                                                                            | Manages teams: `create`, `delete`, `members`, `settings`, `add`, `remove`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `pkg owner <subcommand>`                                                                           | Manages a package's maintainers and approval settings: `add`, `remove`, `list`, `settings`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `pkg ci <create \| token \| retire> <scope>/<name>`                                                | Creates, rotates tokens for, or retires a CI automation account.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `pkg admin <allow \| deny \| list>`                                                                | Manages who may create scopes on a restricted registry (registry admins only).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `doc <path> [-o <out.json>]`                                                                       | Extracts a package's public API as JSON.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `bench <suite.json> [-o <out.json>]`                                                               | Runs a benchmark suite.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `lsp`                                                                                              | Runs the language server over stdin and stdout.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `precompile <file.wasm>`                                                                           | Compiles a module to machine code (`.cwasm`) ahead of its first run.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

## Packages

A workspace is a directory with a `zena-package.json`, and the packages it
lists under `workspace.packages`, with one `zena-lock.json` beside the
root's manifest. See
[docs/design/package-manifest.md](../../docs/design/package-manifest.md)
for the files and
[docs/design/package-manager.md](../../docs/design/package-manager.md) for
how packages are published on atproto.

`zena pkg add` takes a package by DID, by handle, or as `scope:name`, which
means `name.scope.pkg.zena-lang.dev` unless the root manifest's `scopes`
maps the scope to another domain, or `ZENA_REGISTRY` names another
registry, whose domain it then asks for. Without a version it takes the latest
that is not retracted. Without `--name`, a package in a scope is named
`scope:name`, which its imports use (`'acme:router/server'`), and a
package with a handle on its own domain gets the name its profile
suggests (docs/design/import-names.md):

```bash
zena pkg add acme:router@1.4.2           # as "acme:router"
zena pkg add router.acme.com --name routing
zena pkg update                 # every dependency of the current package
zena pkg update acme:router    # only router
zena pkg fetch             # what zena-lock.json pins, e.g. in CI
```

`add` and `update` change the manifest of the package the command is run
in: the workspace package whose directory holds the current directory, or
else the root, whose manifest `add` creates if there is none. They then
select versions for the whole workspace, so every package uses one
version of each package and major version, write `zena-lock.json`, and
fetch what it pins. They print what changed in the lockfile: packages
added and removed, versions upgraded and downgraded. A release the
lockfile pins that now has other CIDs at the same version was changed in
place, which a published version never is, so they refuse and write
nothing, unless you pass `--allow-changed`. `fetch` checks each release
against the CIDs the lockfile pins and the signed proofs its package's PDS
serves.

Publishing acts as you, through your own atproto account: the one you
use for Bluesky or any other app. `zena pkg login` signs in with atproto
OAuth: it opens your browser at your PDS, where you approve, and your PDS
sends the browser on to the registry's sign-in page, which hands the
answer to `zena` on your machine. Where there is no browser to open, as
over SSH, or with `--no-browser`, it prints the address to open in a
browser elsewhere, and you paste the line the page shows into the
terminal. `zena` asks to write release attestations to your repository
and to call the registry as you, and nothing else. A session lasts up to
two weeks, and then `zena` asks you to sign in again.

With `--password-stdin` or `ZENA_APP_PASSWORD`, it signs in with an app
password instead, which your PDS issues and can revoke on its own (on
bsky.social: Settings, Privacy and security, App passwords), for scripts.
Either way it keeps the session in `session.json` in the configuration
directory, readable only by you. `zena pkg logout` revokes the session.

```bash
zena pkg login alice.bsky.social
zena pkg login alice.bsky.social --no-browser
echo "$APP_PASSWORD" | zena pkg login alice.bsky.social --password-stdin
```

Packages on a registry are in scopes: `router.acme.<registry domain>` is
the package `router` in the scope `acme`. `zena pkg scope create acme --yes`
creates a scope, with you as its only owner, and `zena pkg scope info acme`
describes one. Publishing never creates a scope.

`zena pkg publish` publishes the package you are in, at the `version` its
`zena-package.json` gives, which needs a `description` and an SPDX
`license`, such as `"MIT"`. The first time, the package has no `did`, and
`zena pkg publish --yes` creates it on the registry in the scope its
manifest's `name` gives (`"name": "acme:router"`), else `--scope`. It
writes the DID into the manifest, and the scope into the name when only
`--scope` gave it. Later publishes check that the package's handle is still in that
scope.

The release holds the files the manifest's `files` patterns name, such as
`["src", "docs", "!src/internal"]`, or without them every file but tests
(`*_test.zena`, and `test` and `tests` directories). Any file can go in:
documentation, images, demos. The manifest, a README and a license always
do, and hidden files, `node_modules` and the lockfile never do. See
docs/design/package-manifest.md, "files".

The registry holds the package's keys, as a PDS holds its users'. If you keep
a recovery key, a secp256k1 private key in hex in `recovery-key` in the
configuration directory, it is ranked above the registry's, so you can move
the package without the registry. None is made for you. Each publish uploads
the package's source archive, which the registry checks, writes your
attestation of the release to your own repository, and asks the registry to
complete it. The registry writes the release once the attestations meet the
package's maintainers record, its `threshold` of maintainers, of whom
`humans` are people; with one maintainer, that is your own. Until then
the release waits, for seven days, and the other maintainers approve it
with `zena pkg approve <package>@<version>`, which shows the release first and
approves it with `--yes`. Raise `version` to publish again.

```bash
zena pkg scope create acme --yes       # once per scope
zena pkg publish --scope acme --yes    # the first time, or with "name": "acme:router"
zena pkg publish                       # after raising "version"
zena pkg retract 1.4.1 --reason "Routes with a trailing slash matched the wrong handler"
```

To publish from CI, a scope's owner creates an automation account, and a
package's owner adds it as a publisher. CI keeps the account's token as
the secret `ZENA_REGISTRY_TOKEN`, and runs `zena pkg publish`, signed in to
nothing:

```bash
zena pkg ci create acme/ci                          # prints the token, once
zena pkg owner add ci.acme.pkg.zena-lang.dev --automation
zena pkg ci token acme/ci                           # a new token, for one that leaked; the old one stops working
```

The registry holds an automation account and writes its attestations, so
its attestation counts only together with a person's: a release CI
publishes waits until a maintainer approves it.

```bash
zena pkg approve acme:router@1.5.0         # shows the release, and who has approved it
zena pkg approve acme:router@1.5.0 --yes   # approves it
```

`zena pkg retract <version>` marks a release as retracted. Builds whose
lockfiles pin it keep using it, and `zena pkg add` and `zena pkg update` skip it.
Any maintainer may retract a release.

A scope's maintainers are its owners and publishers. Publishers create
packages in it, and start as owners of each; owners also change the scope, its policy
and every package's maintainers in it. A scope upgraded to an organization
has members, and teams of them, which any maintainers record can name. A
package's owners change who maintains it. Each change asks the registry for
the new record, attests it in your own repository, and asks the registry to
write it. The registry writes it once the record before it allows it: with
thresholds of 1, at once, and otherwise once enough of its owners or team
maintainers have approved it with `zena pkg approve <scope>` or
`zena pkg approve <package>`. Who belongs stays private: records list
commitments, and the registry shows the entries behind them only to those
who may see them.

```bash
zena pkg scope add acme bob.example.com --role owner   # publisher or owner
zena pkg scope remove acme bob.example.com
zena pkg scope maintainers acme
zena pkg scope upgrade acme --yes        # acme becomes an organization
zena pkg org add acme bob.example.com
zena pkg org members acme
zena pkg scope join acme-labs acme       # once acme's owners approve too
zena pkg scope leave acme-labs           # an owner of either side, at once
zena pkg team create acme/core
zena pkg team add acme/core bob.example.com --role maintainer   # member or maintainer
zena pkg scope add acme --team acme/core # the team's members create packages
zena pkg owner add --team acme/core      # in a package: the team publishes it
zena pkg owner add carol.example.com --role owner   # publisher or owner
zena pkg owner list

zena pkg owner settings --threshold 2 --humans 1   # releases need 2 approvals, 1 of them a person's
zena pkg owner settings --owner-threshold 2        # changes to the maintainers need 2 owners
zena pkg scope settings acme --owner-threshold 2
zena pkg team settings acme/core --threshold 2
zena pkg scope policy acme --minimum-threshold 2 --default-teams acme/core:publisher --default-threshold 2
zena pkg scope profile acme --name "Acme Corp" --website https://acme.example
```

The `settings` commands change thresholds, and with no flags print them.
`zena pkg scope policy` sets the scope's policy for its packages: minimums
every release in the scope needs at once, and the teams and thresholds new
packages start with. `zena pkg scope profile` sets how the scope presents
itself on the registry's pages.
A change to a threshold is approved under the thresholds it replaces: one
owner raises `--owner-threshold` from 1 to 2, and lowering it again needs
both.

`zena` finds the workspace it acts on by walking up from where it runs, as
npm and Cargo do: the nearest `zena-package.json` is the package, and the
nearest manifest above it whose `workspace.packages` lists it is the
workspace's root, else the package is a workspace of its own. With no
manifest above, the current directory is the workspace. Start a new
project inside another one with a `zena-package.json` of its own.

These are the `zena` command's variables. The registry's servers, the
App View and padstone, read their own, `APP_VIEW_*` and `PDS_*`, which
the configuration reference in
[`packages/registry`'s README](../registry/README.md#configuration-reference)
lists with their values in the demo, staging and production.

| Variable                           | Effect                                                                                                                                                                                                        |
| ---------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `ZENA_CACHE_DIR`                   | The cache directory, holding compiled modules under `wasm_objects/` and fetched packages under `packages/`. Defaults to `$XDG_CACHE_HOME/zena`, or `~/.cache/zena`.                                           |
| `ZENA_PROJECT_CACHE`               | When set in a Git repository or linked worktree, compile and package caches are shared under `<git-common-dir>/zena-cache/` (falling back to `.zena/` outside Git); `/tmp` stays per-checkout in `.zena/tmp`. |
| `ZENA_LOCAL_CACHE`                 | When set, keeps compile and package caches strictly inside `.zena/` in the current checkout.                                                                                                                  |
| `ZENA_CACHE_MAX_MB`                | Maximum size in MiB for the compile cache (`wasm_objects/blobs/`) before LRU eviction prunes oldest entries down to 75%. Defaults to `2048`; set to `0` to disable pruning.                                   |
| `ZENA_PLC_DIRECTORY`               | The PLC directory DIDs are resolved with, in place of `https://plc.directory`, for mirrors and tests.                                                                                                         |
| `ZENA_DNS_OVER_HTTPS`              | The DNS-over-HTTPS endpoint handles are resolved with, in place of Cloudflare's.                                                                                                                              |
| `ZENA_CONFIG_DIR`                  | Where `login` keeps the session. Defaults to `$XDG_CONFIG_HOME/zena`, or `~/.config/zena`.                                                                                                                    |
| `ZENA_APP_PASSWORD`                | The app password `login` uses when `--password-stdin` is not given.                                                                                                                                           |
| `ZENA_REGISTRY_TOKEN`              | An automation account's token, from `zena pkg ci create`, which `publish` calls the registry with, as CI, in place of a session.                                                                              |
| `ZENA_DENY_PRIVATE_EGRESS`         | `1`: outgoing requests, the command's and those of the programs it runs, connect only to public addresses.                                                                                                    |
| `ZENA_ALLOW_EGRESS`                | Host names exempt from `ZENA_DENY_PRIVATE_EGRESS`, separated by commas.                                                                                                                                       |
| `ZENA_HTTP_HEADER_TIMEOUT_SECONDS` | How long a connection to a server a program runs may take to send a request's headers before it is closed. 30 by default.                                                                                     |
| `ZENA_HTTP_MAX_CONNECTIONS`        | How many connections such a server keeps open at once; the next waits. 1024 by default.                                                                                                                       |
| `ZENA_REGISTRY`                    | The registry the `zena pkg` commands call, in place of the Zena project's App View, `https://pkg.zena-lang.dev`.                                                                                              |

## Development and Architecture

For architectural insights, design constraints, and AI agent instructions
regarding this application, please refer to [CONTEXT.md](./CONTEXT.md).
