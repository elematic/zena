# zebra

An incremental script and service runner for Zena (`zena-package.json`), standalone Zebra (`zebra.json`), and [Wireit](https://github.com/google/wireit) (`package.json`) workspaces, built on `zena-lang:workflow`.

Zebra runs a dependency graph of scripts and long-running services with declared inputs, outputs, and dependencies, rerunning only what changed. For each script, Zebra content-hashes the declared inputs and asks the workflow engine what to do: nothing (when the previous run recorded the same fingerprints and declared outputs are intact), restore from the local content-addressed cache, or execute the command (`sh -c` in the package directory with `node_modules/.bin` on `PATH`).

## Installation

`zebra` is built into the `zena` CLI (`zena build <target>`). To use it as a library or standalone runner:

```sh
zena pkg add zena-lang:zebra
```

## CLI Usage

```sh
zena build [-j <jobs>] [-w|--watch] [-f|--force] [--no-cache] [-v|--verbose] [<target>] [-- <args>...]
zena run [-j <jobs>] [-w|--watch] [-f|--force] [--no-cache] [-v|--verbose] <target> [-- <args>...]
zena test [-j <jobs>] [-w|--watch] [--force] [--no-cache] [-v|--verbose] [-- <args>...]
zena build --migrate [--dry-run] [-f|--force] [<package-dir>...]
```

- `<target>` can be a script name in the current package (`zena build test`, `zena run check`), a package directory (`zena build ./packages/app`, which runs `build`), or `<package-dir>:<script>` (`zena build ./packages/app:test`). With no `<target>`, `zena build` runs the current package's `build` script and `zena test` runs its `test` script.
- `-- <args>...` appends shell-quoted arguments to the entry target's command only, running that entry step uncached without overwriting its saved freshness record.
- `-j` / `--jobs <n>` bounds parallel command execution (defaulting to `ZEBRA_PARALLEL`, `WIREIT_PARALLEL`, or `ZENA_AVAILABLE_PARALLELISM`).
- `-w` / `--watch` watches input globs, lockfiles, and package manifests for changes, re-running affected steps incrementally while keeping unchanged services alive in a `ServicePool` across rebuilds.
- `-f` / `--force` bypasses freshness and cached outputs to rerun scripts unconditionally.
- `--no-cache` disables restoring outputs from `.zebra/blobs/` when a step is not fresh.
- `-v` / `--verbose` prints every step (including `fresh` and `skipped`) and any captured stdout/stderr on the rail.
- `--migrate` converts Wireit blocks in `package.json` into `zena-package.json` (when present) or `zebra.json`.

## Programmatic Usage

```zena
import { buildTarget, reportBuild } from 'zena-lang:zebra/runner';
import { ScriptRef } from 'zena-lang:zebra/wireit-config';

let outcome = await buildTarget('.', new ScriptRef('packages/app', 'build'), {
  parallelism: 4,
});
let exitCode = reportBuild(outcome);
```

## Configuration (`zena-package.json` and `zebra.json`)

Zena packages configure scripts and filesets directly in `zena-package.json`. Non-Zena projects can use a standalone `zebra.json` (with an optional `"workspace": {"packages": [...]}` at the workspace root). Both support `//` and `/* ... */` comments:

```jsonc
{
  "name": "app",
  "dependencies": {
    "lib": {"path": "../lib"},
  },
  "filesets": {
    "assets": ["assets/**"],
  },
  "scripts": {
    "build": {
      "command": "zena build src/main.zena -o out/app.wasm",
      "output": ["out/app.wasm"],
      "dependencies": ["source", "assets"],
    },
    "test": {
      "type": "zena:test",
      "tests": "test/*_test.zena",
    },
    "fmt": "zena fmt --check .",
  },
}
```

- **Declarative `zena:build` steps**: Scripts in `zena-package.json` and `zebra.json` can set `"type": "zena:build"` with either `"entry"` + `"output"` or `"entries": [{entry, output, ...}]` (supporting `target`, `opt`, `debug`, `wit`, `world`, `extensionWit`, `importedStringConstants`, `compactImports`, and optional `compiler`) to compile Zena targets in-process through `BuildStepRunner`. Compatible entries in a step share one `CompileSession` (`zena build --batch`), incompatible entries run concurrently under the `compile` concurrency group, and `files`, `output`, and `source` dependencies are derived automatically.
- **Declarative `zena:package` targets**: Targets in `zena-package.json` and `zebra.json` can set `"type": "zena:package"` (conventionally named as a noun such as `"package"` or a sub-package name like `"json"`, with optional `"entries"`, `"target"` / `"targets"`, `"compiler"`, `"emitZir"`, `"tests"`, `"debug"`, `"testFiles"`, and `"testDependencies"`). A single `zena:package` target macro-expands into `<name>` (type-checks and warms `.zir` via `zena check --emit-zir`), `<name>:check` (type-checks without emitting `.zir`), and `<name>:test` (when `"tests"` is set, depends on `<name>` and runs tests via `TestStepRunner`), skipping any sibling explicitly overridden in `scripts`. `zena build <pkg>`, `zena check <pkg>:<noun>`, and `zena test <pkg>` dispatch to these actions automatically.
- **Declarative `ts:build` steps**: Scripts can set `"type": "ts:build"` (with optional `"tsconfig"`, `"output"`, and `"args"`) to derive `tsc` command, `files`, `output`, and `clean` directly from `tsconfig.json` and any workspace-relative `"extends"` chain. Every read tsconfig file is automatically tracked by Zebra's plan cache and `--watch` mode.
- **Declarative `rust:build` steps**: Scripts can set `"type": "rust:build"` (with optional `manifest`, `package`, `profile`, `target`, `targetDir`, `features`, `noDefaultFeatures`, `allFeatures`, `bins`, `output`, and `args`) to parse `Cargo.toml`, locate the enclosing Cargo workspace, follow transitive `path` dependencies, and derive `cargo build`, `files`, `output`, `clean: "false"`, and `concurrencyGroup: "cargo"`. Every read `Cargo.toml` is tracked automatically by Zebra's plan cache and `--watch` mode.
- **Declarative `zena:test` steps and default `test` target**: Scripts in `zena-package.json` and `zebra.json` can set `"type": "zena:test"` (with optional `"tests": true`, `"tests": "test/*_test.zena"`, or `"tests": ["test/*_test.zena", ...]` — defaulting to `["test/**/*_test.zena", "tests/**/*_test.zena"]` when omitted — and optional `"debug": true` for `-g`) to run Zena tests in-process through `TestStepRunner`. Test pattern globs merge into `files`, and `zena-package.json` `"zena:test"` steps automatically depend on `source`. When a `zena-package.json` omits a `test` script (and no fallback `package.json` defines `test`), Zebra synthesizes a `"type": "zena:test"` target over `test/**/*_test.zena` and `tests/**/*_test.zena`.
- **Automatic `source` fileset**: Every package with `zena-package.json` exposes an automatic `source` fileset covering its library `.zena` files (from `"source"`, defaulting to `"src"` and excluding `*_test.zena`, `test/**`, and `tests/**`), `zena-package.json`, any `"wit"` dependencies, and the `source` filesets of all `"path"` dependencies. Scripts opt into it via `"dependencies": ["source"]` (or `"../pkg:source"`).
- **Named `filesets`**: Entries accept either a glob array shorthand (`"wit": ["wit/**/*.wit"]`) or `{"files": [...], "dependencies": [...]}` and compose transitively without spawning commands.
- **Caching and tracking**: Task scripts cache automatically whenever `files`, `output`, or a fileset dependency is declared, defaulting `output` to `[]` when omitted. Setting `"cache": "local"` caches outputs in the local (or shared worktree) `DiskCache` while skipping remote caches such as GitHub Actions Cache. Setting `"cache": false` opts a step out of freshness and caching while keeping its `files` globs active in `--watch` mode. Omitting `files`, `output`, and fileset dependencies on a command step leaves it untracked so it runs every time. String entries (`"fmt": "zena fmt --check ."`) are shorthands for always-run commands.
- **Locks**: `locks` defaults to `["zena-lock.json"]` and may be set at the package root or overridden per script (`"locks": []` disables lockfile hashing).
- **Services**: Scripts with `"service": true` or `"service": {"readyWhen": {"lineMatches": "..."}}` start on demand when a dependent executes, wait for readiness when configured, are shared across dependents, and are stopped as a Unix process group (`SIGTERM` then `SIGKILL`) when dependents finish. Invoking a service directly as the top-level target runs its dependencies and streams the service in the foreground.
- **Wireit fallback**: When a package directory has no `zebra.json` and no `"scripts"` block in `zena-package.json`, Zebra falls back to `package.json` Wireit scripts while still serving filesets from `zena-package.json`. Dependencies can cross freely between `zena-package.json`, `zebra.json`, and `package.json` packages.

## Cache Layout (`.zebra/` and Shared Worktree Cache)

Per-checkout state stays inside the workspace so each checkout or Git worktree tracks its own working tree independently:

- `<pkg>/.zebra/state.json` — freshness records for that package's scripts (the last cache key and output manifest). A run that finds one it cannot read prints a warning naming it and goes on without its records, so those scripts are restored from the cache or run again.
- `<root>/.zebra/hashes.json` — the `(mtime, size)` to `sha256` file hash memo shared across packages (with a 20ms racy-timestamp guard).
- `<root>/.zebra/plans/<hash>.plan` — `stat`-verified cached `ScriptConfig` closures keyed by target entry.

Content-addressed cache entries (`blobs/sha256-<hex>` and per-step manifests `steps/<sha256(step)>/cache/<key>.json`) are shared across linked Git worktrees automatically:

1. If `ZEBRA_CACHE_DIR` is set, Zebra stores shared blobs and manifests there.
2. Otherwise, in a Git repository or linked worktree, Zebra resolves the Git common directory (`<root>/.git` or `<gitdir>/commondir`) and uses `<git-common-dir>/zebra-cache/`.
3. Outside Git (or when the common directory is inaccessible), Zebra falls back to per-package `<pkg>/.zebra/cache/<key>.json` and `<pkg>/.zebra/blobs/`.

Executable permissions on cached output files are recorded in the manifest and restored atomically before renaming into the workspace.

A dependency contributes the digest of its _outputs_ to dependents' cache keys rather than its input fingerprint, giving early cutoff when a dependency reruns and produces identical outputs.

### Caching Native Binaries Across Worktrees

Zebra can cache compiled Rust and other native binaries across linked Git worktrees through `<git-common-dir>/zebra-cache/` so worktrees with unchanged sources restore the binary without running Cargo or populating `target/<profile>/deps/`.

Sharing Cargo's own `target/` directory (`CARGO_TARGET_DIR` or `CARGO_BUILD_BUILD_DIR`) across worktrees is unsafe under Cargo's default modification-time freshness checks. Cargo writes workspace-relative source paths into `.fingerprint` files and treats an artifact as fresh when `mtime(source) <= mtime(invoked.timestamp)`. Suppose Worktree A builds at `t = 10` and Worktree B has a different version of `src/main.rs` whose modification time is `t = 5` (common after `git worktree add` or switching branches). Cargo in Worktree B sees `5 <= 10` and serves Worktree A's binary without recompiling. Compiler wrappers such as `sccache` share compiled crate artifacts safely across worktrees, while each worktree that invokes `cargo build` still writes its own `target/<profile>/deps/` tree on disk.

Three mechanisms make Zebra-cached native binaries work across worktrees:

- **Executable permissions**: Output manifests record `"executable": true` for executable files (via `zena:host/permissions`), `DiskCache` sets the executable bit on the temporary file before renaming it into place, and freshness verification checks that the permission bit still matches on disk.
- **Local-only caching (`"cache": "local"`)**: Large native binaries can set `"cache": "local"` on a script or declarative rule (such as `"type": "rust:build"`) so `TieredCache` stores and restores them through the local or shared-worktree `DiskCache` while skipping remote caches such as GitHub Actions Cache.
- **Relocatable asset lookup**: Because a binary built in Worktree A can be restored into Worktree B, host binaries cached this way should resolve checkout paths from the running executable's location (`current_exe()`) before falling back to compile-time paths such as `CARGO_MANIFEST_DIR`.

### GitHub Actions Remote Cache

Setting `ZEBRA_CACHE=github` layers `GitHubActionsCache` behind the local `.zebra/` `DiskCache` (`TieredCache`). On a local cache miss, Zebra queries the GitHub Actions v2 `CacheService` Twirp JSON API, verifies downloaded blob `sha256` digests, populates `<pkg>/.zebra/`, and materializes outputs into the workspace. On a build step execution, Zebra writes `<pkg>/.zebra/` first and uploads the step's entry to GitHub Actions Cache (`ZEBRA_CACHE_READ_ONLY=1` disables uploads; `ZEBRA_CACHE=none` disables both local and remote caching).

In GitHub Actions workflows, run `.github/actions/setup-zebra-cache` before build steps so `ACTIONS_RESULTS_URL` and `ACTIONS_RUNTIME_TOKEN` are served to `run:` steps over a `127.0.0.1` token custodian (`ZEBRA_GITHUB_CUSTODIAN_URL`).

### Build Timings

Setting `ZEBRA_TIMINGS=<file>` makes a build write what each of its steps took to that file, as JSON, whether the build succeeded or failed. A relative path is resolved against the workspace root.

```json
{
  "version": 1,
  "target": "packages/app:test",
  "durationMs": 23675,
  "steps": [
    {
      "step": "packages/app:build",
      "result": "ran",
      "startMs": 180,
      "durationMs": 626,
      "workMs": 626
    },
    {
      "step": "packages/app:test",
      "result": "ran",
      "startMs": 3299,
      "durationMs": 20073,
      "workMs": 39000
    }
  ]
}
```

A step's `result` is `ran`, `restored` (its outputs came from the cache), `fresh`, `failed` or `skipped`. `startMs` counts from the start of the build, and `durationMs` is the time from the step's start to its end. `workMs` is the time spent on the step's own work. For a command the two are the same. For a `zena:test` step, `workMs` is the time its test files took to compile plus the time their tests ran, summed over the files: it leaves out the time the step waited for a turn to compile or run, and it exceeds `durationMs` when files ran at the same time. A step that did not run has 0 for both.

`dev/timings-summary.zena` prints a timings file as Markdown, with each step beside the median `workMs` of the same step in earlier files, counting only the builds in which the step ran:

```sh
ZEBRA_TIMINGS=out/timings.json zena build test
zena run --dir . packages/zebra/dev/timings-summary.zena out/timings.json [earlier.json ...]
```

Machines differ in speed, so the summary first takes the median, over the steps with an earlier time of 5 s or more, of this build's time divided by the earlier one, and calls it the build's pace. The earlier time multiplied by the pace is what a step would take had it only followed the build. The summary names a step when its time is more than 1.5 times that, or less than that divided by 1.5, and 10 s or more away from it. The repository's CI writes this summary to each run's summary page, with the last five builds of `main` as the earlier files (`.github/workflows/test.yml`).

## Libraries

- `zebra` (`zebra/main`) — CLI entry point (`main`).
- `zebra/runner` — `buildTarget`, `watchTarget`, `BuildOptions`, `WatchOptions`, `BuildStepRunner`, `TestStepRunner`, `reportBuild`, `reportMigration`, `formatBuildReport`, and `BuildOutcome`.
- `zebra/rules` — Pluggable declarative rule resolution (`RuleResolver`, `RuleResolveContext`, `RuleRegistry`, `ZenaTestRuleResolver`, `ZenaBuildRuleResolver`, `TsBuildRuleResolver`, `RustBuildRuleResolver`, `defaultRuleRegistry`).
- `zebra/ts-rule` — TypeScript `ts:build` rule (`TsBuildRuleResolver`, `TS_BUILD_RULE_TYPE`).
- `zebra/rust-rule` — Rust `rust:build` rule (`RustBuildRuleResolver`, `RUST_BUILD_RULE_TYPE`, `CARGO_CONCURRENCY_GROUP`).
- `zebra/zebra-config` — `zena-package.json` and `zebra.json` parsing (`ZebraWorkspace`), synthesized `source` filesets, and Wireit migration (`migrateWorkspaceToZebra`, `convertPackageJsonToZebraJson`, `mergeWireitIntoZenaPackageJson`).
- `zebra/wireit-config` — `package.json` Wireit parsing (`WireitWorkspace`) and shared script configuration types (`ScriptConfig`, `ScriptRef`, `DependencySpec`, `ServiceConfig`, `EnvBinding`, `ConfigError`, `refKey`, `resolveDependency`).
- `zebra/plan-cache` — `.zebra/plans/` snapshot serialization and `stat`-verified warm plan loading (`loadOrCollectConfigs`, `PlanLoadStats`, `ConfigProbe`).
- `zebra/timings` — What each step of a build took (`BuildTimings`, `StepTiming`, `StepResult`), the `ZEBRA_TIMINGS` file's JSON, and `summarizeTimings`, which sets one build beside earlier ones.
- `zebra/builder` — Translates `ScriptConfig` closures into `workflow` steps and execution callbacks (`planScripts`, `StepExecution`, `lockfileCandidates`).
- `zebra/disk-cache`, `zebra/github-cache`, and `zebra/state-json` — `.zebra/` blob/manifest storage (`DiskCache`, `TieredCache`, `stateDirOf`), GitHub Actions remote caching (`GitHubActionsCache`, `GitHubCacheConfig`, `CacheMode`, `resolveCacheMode`, `resolveGitHubCacheConfig`), and JSON serialization for state, manifests, and hash memos.
- `zebra/fs-walk` and `zebra/fs-util` — Input glob discovery (`FileHasher`, `expandGlobs`, `hashFile`, `validateGlobs`, `splitBase`) and workspace path utilities.
- `zebra/shell` — POSIX shell argument quoting (`shellQuote`, `appendShellArgs`). Zebra's terminal output uses `zena-lang:terminal` (`packages/terminal`): colors, the Clack-style rail layout and the spinner.

## License

MIT
