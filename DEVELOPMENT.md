# Developing Zena

How the repository builds, tests, and bootstraps. For what Zena _is_,
see [README.md](./README.md); for agent-focused rules, see
[AGENTS.md](./AGENTS.md).

## Prerequisites

The supported environment is the **Nix flake**: `nix develop` (or
`direnv allow`) provides Node.js, Rust/cargo, `lld`, `wasmtime`, and
`wasm-tools` at pinned versions.

Without Nix, you will need:

- Latest stable [Rust](https://www.rust-lang.org/) via
  [rustup](https://rustup.rs/), with the Wasm target installed
  (`rustup target add wasm32-unknown-unknown`) and `lld` (for `zenafx-web`)
- Node.js 25+ and npm
- [wasmtime](https://wasmtime.dev/) (for running standalone WASI binaries
  and WASI tests)
- [wasm-tools](https://github.com/bytecodealliance/wasm-tools) (for
  WebAssembly validation, component tooling, and debugging)
- `pkg-config` and `fontconfig` development headers on Linux (for `zfx`)

```bash
nix develop          # or: direnv allow
npm ci
cargo build --release -p zena
./target/release/zena build
./target/release/zena test
```

`npm ci` installs what `package-lock.json` pins and never rewrites it.
Zebra counts the lockfile as an input of scripts, so an `npm install` that
changes it reruns the whole build. To add or change a dependency, use
`npm i <package>` and commit the lockfile it writes.

Always drive builds and tests through Zebra (`./target/release/zena build`,
`./target/release/zena test`, or `./target/release/zena run <target>`),
which builds dependencies in the right order and caches by input content.
Never run `node`/`npx`/`tsx` against sources directly, and trust fresh/cached
hits.

## How the build bootstraps

The Zena compiler and CLI are written in Zena, so a fresh checkout
builds from **the bootstrap**: `packages/cli/bootstrap/zena.wasm`,
a prebuilt, checked-in build of the CLI module and the only prebuilt
artifact in the repository.

```
cargo build                   → target/release/zena, zena-run   (Rust/wasmtime hosts, from source)
zena + bootstrap              → packages/compiler/out/cli.wasm  (Stage A: the working compiler)
packages/compiler/out/cli.wasm → packages/cli/out/zena.wasm, …  (CLI module, stdlib tests, LSP, …)
```

Before `packages/cli/out/zena.wasm` is built, `zena` falls back
to `bootstrap/zena.wasm`, so `zena build`, `zena fmt` and `zena lint`
work immediately after `cargo build --release -p zena`.

The invariant, enforced by `./target/release/zena test` and CI on every
change: **the bootstrap must build a HEAD that passes the test suite**,
including `test:fixpoint` — the compiler compiled by itself must byte-match
the compiler compiled by _that_ compiler, so a compiler that miscompiles
itself cannot land.

Re-baselining the bootstrap (rare, on demand):

```bash
./target/release/zena run reseed   # gated on the full suite + fixpoint + byte-for-byte self-audit
./target/release/zena test         # rebuild + retest from the new bootstrap
```

Full design: [docs/design/bootstrapping.md](./docs/design/bootstrapping.md).

## Rust dependencies

The Rust crates (`zena-runtime`, and the `zena-run`, `zena` and `zfx`
binaries) each depend on `packages/workspace-hack`, which
[cargo hakari](https://docs.rs/cargo-hakari) generates so that every
crate resolves the same features for the dependencies they share. Without
it, building one binary compiles its own copy of wasmtime and Cranelift
when its features differ from another's by one. After adding, removing or
changing a dependency:

```bash
cargo hakari generate      # rewrite workspace-hack/Cargo.toml
cargo hakari manage-deps   # add workspace-hack to a new crate
```

CI runs both with `--diff`/`--dry-run` and fails when either would change
something. [packages/workspace-hack/README.md](./packages/workspace-hack/README.md)
has more, including how to check that the binaries share their build.

The flake's `wasmtime` command has the version that `Cargo.lock` pins for
the `wasmtime` crate, and `flake.nix` has a hash of that release's archive
for each platform. After updating the crate, run this for each platform in
`flake.nix` and put in the new hash; until then the dev shell does not
build:

```bash
nix store prefetch-file https://github.com/bytecodealliance/wasmtime/releases/download/v52.0.1/wasmtime-v52.0.1-x86_64-linux.tar.xz
```

An update of nixpkgs that changes `rustc` also needs a new hash for
`darwinLinuxStd` in `flake.nix`, which only a Mac builds, so CI does not
notice a stale one.

## CI

The GitHub workflow (`.github/workflows/test.yml`) runs
`./target/release/zena build test` in the dev shell. It restores three
caches, so a run rebuilds only what its change reaches: the Rust
dependencies (rust-cache), the workspace crates' own build, which
`scripts/ci-cargo-freshness.py` lets cargo reuse, and Zebra's remote cache
(`ZEBRA_CACHE=github`).

`nix flake check` builds the whole monorepo hermetically in the Nix
sandbox — cargo compiles `zena`, the bootstrap compiles the
compiler, and the entire `./target/release/zena test` suite runs offline —
so it shows that a clean checkout bootstraps, which a cached run does not.

### Known CI flakes

Rerun the failed jobs (`gh run rerun <run> --failed`) when a failure
matches one of these:

- **Out of memory.** Scripts end `killed` and the job ends with
  "The operation was canceled", with no failing test. The runner has
  16 GB, and a change to the compiler reruns every script. The `mem`
  lines the test step prints every 30 seconds show `available=` falling
  below 1 GiB just before.
- **The `http-service` component test** (`test:component` in
  `packages/compiler`) gets empty bodies for its four concurrent
  requests under load (#449).
- **A script's output missing after a cache restore.** A script fails
  because a file another script declares as its output is not there,
  although that script's result was restored from Zebra's cache: for
  example `zenafx:test` reporting `out/cards.wasm is missing`. Rerun
  when the change touches none of the missing file's inputs.

`WARNING: recompiling … deserialization failed` is not a failure: a
`.cwasm` built on another machine is compiled again in place.

## Where things live

- `packages/compiler` — the compiler (Zena). `src/lib/codegen/`
  has its own CONTEXT.md files.
- `packages/runtime-wasmtime` — Rust library: what a compiled Zena module
  needs from its wasmtime host (engine flags, `.cwasm` cache, the
  stack-trace and `zena:process` imports). The Rust counterpart of
  `packages/runtime-js`.
- `packages/cli` — Rust host that executes the compiler and Zena
  programs under wasmtime; also the test, bench and doc runners.
- `packages/zena-run` — Rust host that runs one compiled module and
  nothing else.
- `packages/stdlib` — the standard library.
- `tests/language/` — portable language tests (syntax / semantics /
  execution) shared by all compiler implementations.
- `docs/language-reference.md` — the language reference;
  `docs/design/` — design docs; `PLAN.md` — roadmap. Known bugs are
  [GitHub issues](https://github.com/elematic/zena/issues).
