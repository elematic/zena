# Zena CLI Context (For AI Agents)

This document is to be used by AI agents (and human developers) to understand
the architectural boundaries, design decisions, and debugging expectations for
the `zena` command. The design is in
[docs/design/cli-module.md](../../docs/design/cli-module.md).

## Architecture & Responsibilities

1. **The command is a Zena program: the CLI module**
   - `zena/main.zena` reads the command line (`zena:args`) and dispatches.
     Beside it: `env.zena` (what the registry told the module, shared flags),
     `compile.zena` (compiling, and the compile cache), `check.zena`
     (type-checking files or the current package without emitting), `run.zena`,
     `test-run.zena`, `bench-run.zena`, which hands a suite to
     `zena:bench`'s `runSuite` with a function that compiles its `zena`
     variants, `lsp.zena`, which connects the language server
     (`language-service/server`) to stdin and stdout, `lint.zena`,
     which runs lint's rules (`lint`) over files and
     prints the findings or, with `--fix`, applies them, and
     `verify.zena`, which `check.zena` and `main.zena` (`build`) hand over to
     for `zena check --verify`, `spec` clause enforcement on plain `check`
     and `build`, and `zena build --verify`: it runs `zena-lang:verifier` with
     `--verify=strict` (also enabled by `"verify": "strict"` in `zena-package.json`),
     `--report[=text|json]`, `--trust-spec`, and `--replay`, reads and writes
     source-hashed `zena-proofs.json` files beside `zena-package.json`, and
     passes proved checks into codegen check elimination (`emitChecked` /
     `ProvedChecks`) without stripping dependency runtime checks unless
     `--replay` re-verifies them.
   - `zena/pkg/` holds the `zena pkg` commands. `command.zena` describes
     their options (`describePkg`, which `main.zena`'s description
     includes) and runs the one given (`pkgCommand`). Beside it:
     `fetch.zena`, which fetches the packages `zena-lock.json` pins into
     the package cache with `package-manager/fetch`, `init.zena`, for
     `zena pkg init`, which writes a new package's `zena-package.json`,
     `add.zena`, for `zena pkg add`
     and `zena pkg update`, which change the dependencies in
     `zena-package.json`, select versions (`package-manager/resolve`), pin
     them and fetch them, and `login.zena`, for `zena pkg login` and
     `zena pkg logout`, which sign the maintainer in with OAuth
     (`atproto/oauth`, as the client `package-manager/cli-client`
     describes) or an app password (`atproto/session`), and keep the
     session in the configuration directory, refreshing an OAuth session
     under a lock on its file, and
     `publish.zena`, for `zena pkg publish` and `zena pkg create`, which
     call a registry's `dev.zena-lang.registry.*` methods with service-auth
     tokens from that session, `scope.zena`, for `zena pkg scope create` and
     `zena pkg scope info`, and `members.zena`, for `zena pkg scope add`,
     `remove`, `maintainers`, `settings`, `policy`, `upgrade`, `join` and `leave`,
     `zena pkg org`, `zena pkg team` and `zena pkg owner`, which change who
     belongs through the registry's `put*` methods, `retract.zena`, for
     `zena pkg retract`, `approve.zena`, for `zena pkg approve`, which attests a
     release waiting for its maintainers and asks the registry to complete
     it, `ci.zena`, for `zena pkg ci create`, `token` and `retire`, and
     `admin.zena`, for `zena pkg admin`, the registry admins' list of who
     may create scopes. `versions.zena` holds the versions of the command,
     the compiler and the package manager's libraries, which
     `zena --version` prints and every registry call names in its
     `user-agent`. `npm run versions` (`dev/versions.zena`) writes it from
     their `zena-package.json`, and `tests/versions_test.zena` fails while
     it is out of date: change a version in its manifest, never there.
     `dev/check-release-version.zena` (`dev/release-version.zena`) checks
     `zena-package.json`, `versions.zena`, `CHANGELOG.md` and the version
     increment against existing `v*` tags before `.github/workflows/release.yml`
     builds release archives.
   - It is built to `out/zena.wasm` by `build:module`, with the compiler
     (`compiler/compile-file`), zebra, zenadoc, the language service and
     the formatter linked
     in. Other programs (the VS Code extension's `lsp.wasm`, the
     playground) have their own entry points built from the same
     libraries.

2. **The registry binary: `src/main.rs`**
   - Loads the CLI module and runs its `main`, with WASI preview 1 and the
     `zena-runtime` imports. It has no command-line logic of its own.
   - The repository's binary (`build:cargo`) is built without
     `--features bundled`, so its bundle is a stub. That is all an
     in-repository binary needs: `resolve_stdlib_dir` and `cli_module`
     prefer the repository's own `packages/stdlib/zena` and `out/zena.wasm`
     and reach the embedded copies only when there is no repository. So the
     binary's inputs are Rust alone: cargo builds it while the bootstrap
     builds the compiler, and a change to the standard library or the
     compiler needs no Rust rebuild to take effect.
   - `build:standalone` builds the copy that runs outside a repository.
     `--features bundled` makes `build.rs` require `out/stdlib_bundle.rs`,
     which `build:bundle-assets` generates from the standard library's
     sources and the CLI module. It builds into `target/standalone`, so it
     never replaces the repository's binary, and `build` does not run it,
     since nothing in the repository runs that binary.
   - `zena-run`, `zena` and `zfx` share every compiled dependency,
     wasmtime and Cranelift included, because every crate depends on
     `packages/workspace-hack`, which `cargo hakari` generates with the
     union of the features the workspace turns on for each shared crate.
     Without it each `cargo build -p <binary>` resolves its own features,
     and one feature apart is a separate copy of wasmtime: `log`'s `std`,
     which only `zena-run` turned on, was enough. After changing a Rust dependency, run
     `cargo hakari generate && cargo hakari manage-deps`; CI fails until
     the crate matches. See `packages/workspace-hack/CONTEXT.md`.
   - Preopens the repository root as `.` (first, so relative paths mean the
     repository: the compiler reads the workspace's `zena-package.json` and
     `packages/stdlib/zena` relative to it) and `/` as `/` on Unix; on
     Windows, mounted drive roots are preopened as `/a`..`/z` and `C:\...`
     paths are mapped to `/c/...` (`normalizeHostPath` in `zena/env.zena`).
   - Grants spawning, so zebra can run build commands and the module can run
     other modules with `zena:wasm`, and loading components, so the test
     runner can pass that on to tests. The programs `zena run` starts get
     each grant only with its flag (`--allow-spawn`,
     `--allow-extensions`) or its variable (`ZENA_ALLOW_SPAWN=1`,
     `ZENA_ALLOW_EXTENSIONS=1`); `zena test` gives tests both.
   - Sets `ZENA_WORKSPACE_ROOT`, `ZENA_CWD` (where the user is; user paths are
     resolved against it, see `resolveUserPath`), `ZENA_CLI_MODULE`,
     `ZENA_AVAILABLE_PARALLELISM` and `ZENA_STDLIB_DIR` (`/stdlib`), in
     place of any values the shell has for them
     (`zena_runtime::inherited_env_with`).
   - The workspace's root, preopened as `.` and the workspace the commands
     act on, is found by walking up from where the command runs, as npm
     and Cargo find theirs (`workspace_root_for` in `src/main.rs`): the
     nearest `zena-package.json` is the package, and the nearest manifest
     above it whose `workspace.packages` lists it is the root, else the
     package is a workspace of its own; with no manifest above, the
     current directory. No variable decides it. In this repository the
     walk finds the root's manifest, which lists its packages; a scratch
     directory a test or a script runs `zena` in needs a manifest of its
     own, or `zena pkg add` there changes the repository's. The standard
     library and the CLI module (`packages/cli/out/zena.wasm`, or
     `packages/cli/bootstrap/zena.wasm` before `out/zena.wasm` is
     built) come
     from the workspace when it is a checkout of Zena, as a worktree is,
     and otherwise from the checkout the binary was built in
     (`source_root`, disabled under `--features bundled` so standalone
     binaries extract their embedded `BUNDLED_CLI_VERSION` copy outside a
     Zena workspace), short of `ZENA_STDLIB_DIR` and `ZENA_CLI_MODULE`.

3. **Compiling**
   - In-process by default: the compiler is part of the module. With
     `ZENA_COMPILER_WASM` set, that compiler module is run instead, through
     `zena:wasm`, with the preopens `zc` expects. Build scripts use it to
     pick a compiler (`build:self-hosted` uses stage A, the fixpoint check
     uses stage B).
   - `run`, `test` and `bench` compile through a content-addressed cache
     (`compileCached`): compiled modules live under `blobs/<sha256>.wasm`
     (with Wasmtime's `.cwasm` beside them) and `entries/<stem>_<slot>.deps`
     records the blob hash and SHA-256 of every canonicalized file the
     compile read. Under `ZENA_PROJECT_CACHE` in a Git repository or linked
     worktree, compile and package caches are shared under
     `<git-common-dir>/zena-cache/` (falling back to `.zena/` outside Git;
     `ZENA_LOCAL_CACHE` forces per-checkout `.zena/`). A throttled LRU sweep
     bounds the compile cache to `ZENA_CACHE_MAX_MB` (default 2048 MiB),
     evicting oldest blob groups (`.wasm`, `.cwasm`, `.lock`), dangling
     entries, and legacy flat v1 files. `build` always compiles.
   - `build:module` deletes `out/zena.wasm` before it runs (Zebra's
     default `clean`); while `out/zena.wasm` is absent, `cli_module`
     falls back to `bootstrap/zena.wasm`.
   - `ZENA_CLI_MODULE=<path>` makes the binary run another CLI module
     (`cli_module` in `src/main.rs`). To measure a change to the module,
     keep both builds and alternate runs between them, since machine load
     moves wall time from one run to the next.

4. **Tests**
   - With no paths or filters (`--filter`, `--exclude`), `zena test` runs the
     current package's `test` target with zebra (`zebra.json`,
     `zena-package.json`, or `package.json`), sharing `buildScript` with
     `zena build` and `zena run <target>`. Declarative `"type": "zena:test"`
     steps and zero-config `zena-package.json` packages execute in-process
     through `CliTestStepRunner` (`zena/test-run.zena`), sharing one
     concurrency cap across packages and starting cached `.wasm` test modules
     directly with `startModule`.
   - With paths, globs, `--filter`, or `--exclude`, `zena test` finds files
     with `zena:fs`'s `glob` (defaulting to `.` when only `--filter` or
     `--exclude` is passed), then starts one copy
     of the CLI module per file (`zena test --single <file>`) with
     `zena:wasm`, at most `ZENA_TEST_PARALLELISM` (default: CPUs, up to 8)
     at a time. Each copy compiles its file in test mode and runs it with
     `zena:wasm`, with the repository as `.`, the stdlib as `/stdlib` and a
     temporary directory as `/tmp`. Under `ZENA_PROJECT_CACHE` (which the
     repository's `.envrc` sets) or `ZENA_LOCAL_CACHE`, that directory is
     the repository's `.zena/tmp` (`hostDir` in `zena/run.zena`).
   - Test mode appends a `main` that runs the file's tests unless the
     file's text contains `export function main(`, `export let main ` or
     `export let main=` anywhere, string literals included
     (`compile-file.zena` in the compiler). Some of the compiler's own test
     files hold such text in fixtures (`codegen-wat_test.zena`,
     `zir-backend_test.zena` and a dozen more), so `zena test` and
     `test:quick` fail on them for want of a `main` export; they run under
     `./target/release/zena run ./packages/compiler:test:unit`.
   - When more files are stale in the compile cache than copies run at
     once, they are compiled first, in that many copies
     (`zena test --compile <files...>`), each compiling its share in file
     order on one `CompileSession` (`compiler/compile-file`), so the
     standard library and shared packages are checked once per copy.
     `compileIntoCache` stores each module with the files its program is
     made of (`CompileSession.sources`), not the files its compile read,
     since a shared compiler reads each file once; `tests/test-batch_test.zena`
     checks that an edit still makes such a module stale. A file that did
     not compile is compiled again by its `--single` copy, which reports
     why. With no more stale files than copies, nothing would be shared, and
     the copies compile their own files as before.
   - This package's own tests run the built binary from Zena
     (`tests/*_test.zena`, the `test:zena` script). What they vary is the
     command's environment (the compile cache's directory, the standard
     library it reads, the configuration directory, the PLC directory),
     which a test module cannot change for itself. So each test starts
     the `zena` command with `zena:process`, setting and removing
     variables with `SpawnOptions.env` and `envRemove`
     (`tests/cli-support.zena`). The test runner gives each test
     `ZENA_WORKSPACE_ROOT`, the repository's host path, so a test can name its
     scratch directories, under `.zena/test-scratch`, both ways. Servers a
     test needs, such as the fake PDSes in `tests/fixtures/`, run as
     separate `zena run` processes, since waiting on a process blocks the
     test's event loop. They compile into one cache that every test and
     run shares (`.zena/test-fixture-cache`), so a fixture compiles again
     only when it, its imports or the compiler change; the commands a test
     runs get caches of their own in its scratch directory. A program
     `zena run` starts sees only the directories `--dir` gives it, so a
     fixture that writes, such as `tests/fixtures/fake-browser.zena`, which
     `zena pkg login` opens as `BROWSER`, gets the scratch directory that
     way. `cargo test` (`test:cargo`) covers the Rust
     crates' own unit tests.
   - A spawn whose `cwd` does not exist fails with
     `could not start <program>: … No such file or directory`, and the
     missing file is the directory. `zenaIn` does not create its
     workspace directory, so `ensureDir` it first. A spawn's `cwd` is
     translated through the test's preopens, so a registry path under `/tmp`
     (one `mktemp` printed, say) names a directory under `.zena/tmp`
     that does not exist.
   - `test:pds-js`, which `test` does not run because it needs the
     network, signs in to pds.js, a PDS someone else wrote, with a real
     app password (`tests/pds-js/`). `setup.mjs` fetches pds.js at the
     revision docs/design/pds.md pins into the cache, and runs its server
     on Node.js 24 from nixpkgs, or `PDS_JS_NODE`, since the
     better-sqlite3 it locks does not build on Node.js 26.

5. **The bootstrap and the build order**
   - `zena` (`build:binary`) runs the checked-in CLI module bootstrap
     (`ZENA_CLI_MODULE=packages/cli/bootstrap/zena.wasm`) to build
     Stage A (`compiler:build:cli`), and `zena-run` runs Stage A to
     build `out/zena.wasm` (`build:module`). The language service's
     `lsp.wasm`, which the playground and the VS Code extension load, is
     built from Stage A the same way, so neither waits for `out/zena.wasm`.
   - `build:bundle-assets` keeps that true for the standalone binary:
     `zena-run` compiles `dev/bundle.zena` with the compiler and runs the
     result, so the bundle the binary embeds is produced without a binary.
     Precompiling the module (`precompile:module`) comes after the binary,
     because wasmtime's version is what decides whether a `.cwasm` loads.

6. **Output Standardization (Silent by Default)**
   - Standard output is the program's own output only, so
     `zena run data.zena | grep foo` works. The compiler's output from a
     `run` is held back unless the compile fails; with the in-process
     compiler, diagnostics go to stderr and `--time` reports to stdout.

## Agent Guidelines & Warnings

- **A change to the CLI module needs a rebuild of the module**, not just of
  the binary: `./target/release/zena build ./packages/cli:build` does both.
- **Debugging**: `-g` names functions in compiled modules and turns off
  wasmtime's inlining for the runs the command starts. The CLI module is
  built with its name section, so a trap inside it prints a readable
  backtrace.
- **Workspace Navigation**: The Cargo workspace is the repository root
  (`Cargo.toml` and `Cargo.lock` there); use `cargo build -p zena`,
  `cargo check`, and `cargo clippy` from the root, and
  `cargo test -p zena-runtime -p zena -p zena-run` for all three crates.
  Add `--release` to reuse the artifacts `npm run build` compiled; without
  it cargo builds wasmtime again in the dev profile.
