---
title: 'CLI'
description: 'Reference for the zena command-line interface: building, type-checking, running, testing, verifying, linting, formatting, and package management.'
---

The `zena` command is a single executable containing the compiler, test runner,
static verifier, linter, formatter, documentation extractor, language server,
and package manager. Run `zena --help` or `zena <command> --help` for the live
summary.

```sh
zena [global options] <command> [command options] [arguments...]
```

## Global options

Global options go before `<command>`:

| Flag                | Description                                                                                       |
| :------------------ | :------------------------------------------------------------------------------------------------ |
| `-h`, `--help`      | Print help and exit.                                                                              |
| `-V`, `--version`   | Print the CLI, compiler, and package manager versions.                                            |
| `-v`, `--verbose`   | Print more of what the command is doing.                                                          |
| `-g`, `--debug`     | Emit function names in modules, turn off inlining so traps name them, and enable `debug` clauses. |
| `-O`, `--opt-level` | Optimization level: `0`, `1` (default), `2`, or `s`.                                              |

## zena build

Compile a Zena source file to WebAssembly, or run a zebra build target.

```sh
zena build <file.zena> -o <out.wasm|out.wat> [options]
zena build [target] [options]
```

| Flag                          | Description                                                                                                                                                                             |
| :---------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-o`, `--output <path>`       | Output path. A `.wat` extension emits WebAssembly text format directly.                                                                                                                 |
| `-t`, `--target <name>`       | Compilation target: `zena-component` (default), `component`, `core`, `js`, or `zena-js`.                                                                                                |
| `--wit <path>`                | A `.wit` file or directory declaring a component's world.                                                                                                                               |
| `--world <name>`              | Which world in `--wit` to compile against when the document declares several.                                                                                                           |
| `--extension-wit <path>`      | An extension's WIT; checks the world's views of its interfaces against it (repeatable).                                                                                                 |
| `--imported-string-constants` | Module name string literals are imported from on `js` or `zena-js` (default `_`).                                                                                                       |
| `--compact-imports`           | Group core-module imports by module and type (compact import section proposal).                                                                                                         |
| `--host-refinements <mode>`   | A refinement type in a signature the host sees: `refuse` (default), `check` or `trust`.                                                                                                 |
| `--dispatch <ref\|table>`     | How a method call that is resolved at run time, or a call of a function value, reaches its function: `ref` (default, `call_ref`) or `table` (`call_indirect` through a function table). |
| `--receiver-thunks`           | Reach a method that a class inherits through a function that casts the receiver to the class, which is faster on Wasmtime. Off by default.                                              |
| `--verify[=default\|strict]`  | Verify reached clauses and refinement casts, fail on faults, and omit proved checks; `--verify=strict` also fails on any unproved clause, refinement cast, or provable trap.            |
| `--report[=text\|json]`       | With `--verify`, print a verification coverage report (including runtime checks eliminated vs kept).                                                                                    |
| `--trust-spec`                | Skip the SMT solver on uncached `spec` clauses, assume them, and print skipped items.                                                                                                   |
| `--replay`                    | With `--verify`, ignore `zena-proofs.json` records and re-verify dependencies.                                                                                                          |
| `--time`                      | Print the compiler's phase timings.                                                                                                                                                     |
| `--no-cache`                  | Compile even if the cache has an answer.                                                                                                                                                |
| `--batch`                     | Compile multiple `(entry, output)` pairs on one compiler session.                                                                                                                       |
| `-j`, `--jobs <n>`            | Maximum concurrent target scripts to run (zebra targets).                                                                                                                               |
| `-w`, `--watch`               | Watch target inputs and rebuild incrementally (zebra targets).                                                                                                                          |
| `-f`, `--force`               | Rebuild target scripts even when fresh or cached (zebra targets).                                                                                                                       |
| `-v`, `--verbose`             | List fresh and skipped target steps and print step command output.                                                                                                                      |
| `--migrate`                   | Convert `package.json` wireit scripts into `zena-package.json` or `zebra.json`.                                                                                                         |
| `--dry-run`                   | Preview `--migrate` output without writing files.                                                                                                                                       |

See [Compile Targets](/reference/compile-targets/) for target details.

## zena check

Type-check Zena files, directories, or the current package without lowering or
emitting WebAssembly.

```sh
zena check [paths...] [options]
```

- With one or more files or directories, checks all `.zena` files in those paths
  together; no `main` function is required.
- With no paths, checks the current named package's public libraries and
  everything they import.
- Exits `0` silently on success (`-v` prints what was checked), `1` after
  printing diagnostics to stderr on syntax or type errors, and `2` on usage
  errors.

| Flag                         | Description                                                                                                                                                        |
| :--------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `-t`, `--target <name>`      | Which target decides virtual modules: `zena-component` (default), `component`, `core`, `js`, or `zena-js`.                                                         |
| `--time`                     | Print the compiler's phase timings. Not with `--verify`.                                                                                                           |
| `--verify[=default\|strict]` | Also ask the static verifier whether contract clauses can fail; `--verify=strict` fails if any clause, refinement cast, or provable trap remains unproved (below). |
| `--report[=text\|json]`      | With `--verify`, print a verification coverage report in text or JSON format (below).                                                                              |
| `--trust-spec`               | Skip the SMT solver on uncached `spec` clauses, assume them for this run, and print skipped obligations.                                                           |
| `--replay`                   | With `--verify`, ignore recorded `zena-proofs.json` files and re-run the solver to confirm them.                                                                   |
| `-v`, `--verbose`            | Print what was checked on success. With `--verify`, print proved and unproved clauses as well as faults.                                                           |

### zena check --verify

Type-check as above, then ask the static verifier whether the `ensures` and
`invariant` clauses in the files, or in the current package's public API, can
fail.

```sh
zena check --verify [paths...] [options]
```

- With paths, verifies every function and class member in the named files or
  directories.
- With no paths, verifies the current named package starting from its public
  API and, on success without `--trust-spec`, writes proved verdicts keyed by
  source hash to `zena-proofs.json` beside `zena-package.json`.
- Exits `1` when the files do not check, when a clause is shown to fail, or when
  a `spec` clause cannot be proved.
- With `--verify=strict` (or `"verify": "strict"` in `zena-package.json`), exits `1` if
  any clause, explicit `as` refinement cast, or provable trap (raw array bounds,
  integer division by zero or signed overflow) remains unproved.
- With `--report[=text|json]`, prints a coverage report along separate axes:
  SPARK Silver safety obligations (array bounds, integer division and remainder,
  explicit `as` refinement and template-literal casts, call-site `requires`, and
  declared clauses), prover breakdown (`ValueAnalysis`, SMT solver, proof
  records, `--trust-spec`, unproved, and solver query count), analysis reach
  (functions analyzed vs skipped and clauses waiting on specialization), and
  informational public API specification coverage. Passing `--report` without
  `--verify=strict` still collects trap statistics without turning unproved
  traps into faults. `--report=json` writes machine-readable JSON to stdout.
- Builds and checks trust valid dependency `zena-proofs.json` records for
  `spec` clauses across compiler upgrades without re-running the solver, and
  keep dependency runtime checks by default. Pass `--replay` with `--verify` to
  ignore recorded proofs, re-run the solver to confirm them, and allow
  `zena build --verify --replay` to omit proved dependency runtime checks.
- A clause shown to fail in a private function counts only when a call leads to
  the failure. Private is a top-level function that the package's public
  libraries (or the named files) do not export, and a method, getter or setter
  whose name starts with `#`.

## zena run

Compile and run a `.zena` file through the compile cache, run a compiled `.wasm`
module, or run a package script target. Arguments after the file or script name
are passed to the program.

```sh
zena run [options] <file.zena|file.wasm|target> [args...]
```

| Flag                 | Description                                                               |
| :------------------- | :------------------------------------------------------------------------ |
| `--invoke <fn>`      | Exported function to call (default `main`).                               |
| `--dir <mapping>`    | Pre-open a directory as `HOST` or `HOST::GUEST` (repeatable).             |
| `--allow-spawn`      | Allow the program to spawn processes and run WebAssembly modules.         |
| `--allow-extensions` | Allow the program to load WebAssembly components as extensions.           |
| `--host-refinements` | As for `build`: `refuse` (default), `check` or `trust`.                   |
| `--time`             | Print the compiler's phase timings.                                       |
| `--no-cache`         | Compile even if the cache has an answer.                                  |
| `-j`, `--jobs <n>`   | Maximum concurrent target scripts to run (when running a package script). |
| `-w`, `--watch`      | Watch target inputs and rerun the script incrementally.                   |
| `-f`, `--force`      | Rerun target scripts even when fresh or cached.                           |
| `-v`, `--verbose`    | List fresh and skipped target steps and print step command output.        |

## zena test

Run the current package's `test` target, or discover and run `*_test.zena` files
in parallel. `debug` contract clauses are enabled under `zena test`.

```sh
zena test [paths or globs...] [options]
```

| Flag                    | Description                                                        |
| :---------------------- | :----------------------------------------------------------------- |
| `-f`, `--filter <text>` | Only run test files whose path contains `<text>`.                  |
| `--exclude <glob>`      | Skip files matching `<glob>` (repeatable).                         |
| `-j`, `--jobs <n>`      | Maximum concurrent tests or target scripts to run.                 |
| `-w`, `--watch`         | Watch target inputs and rerun the test script incrementally.       |
| `--force`               | Rerun the test script even when fresh or cached.                   |
| `--no-cache`            | Compile even if the cache has an answer.                           |
| `-v`, `--verbose`       | List fresh and skipped target steps and print step command output. |

## zena lint

Report idiom findings in `.zena` files as `path:line:column: message [rule]`, or
apply fixes with `--fix` (each fix is type-checked before it is kept).

```sh
zena lint [options] <paths...>
```

| Flag             | Description                                                   |
| :--------------- | :------------------------------------------------------------ |
| `--fix`          | Rewrite files in place, keeping each fix the checker accepts. |
| `--only <rules>` | Run only these rules, comma-separated.                        |
| `--skip <rules>` | Run every rule except these, comma-separated.                 |
| `--list-rules`   | Print all available lint rules and exit.                      |

## zena fmt

Format Zena source files.

```sh
zena fmt [--write | --check] <files...>
```

| Flag            | Description                                                   |
| :-------------- | :------------------------------------------------------------ |
| `-w`, `--write` | Rewrite the files in place.                                   |
| `--check`       | List files that are not formatted and exit `1` if any differ. |

## zena doc

Extract a package's public API as JSON.

```sh
zena doc <path> [options]
```

| Flag                    | Description                                                      |
| :---------------------- | :--------------------------------------------------------------- |
| `-o`, `--output <path>` | Write the JSON to `<path>` instead of stdout.                    |
| `--name <name>`         | Override the package name from the manifest.                     |
| `-t`, `--target <name>` | Which target decides virtual modules (default `zena-component`). |
| `--include-private`     | Include non-exported and `#private` members.                     |

## zena bench

Run a benchmark suite JSON file, comparing variants round-robin.

```sh
zena bench <suite.json> [-o <report.json>]
```

| Flag                 | Description                         |
| :------------------- | :---------------------------------- |
| `-o`, `--out <path>` | Write the benchmark report as JSON. |

## zena lsp

Run the Zena language server over stdin and stdout.

```sh
zena lsp
```

## zena precompile

Compile a `.wasm` module to native machine code (`.cwasm`) ahead of its first
run.

```sh
zena precompile <file.wasm>
```

## zena pkg

Manage packages, dependencies, local links, publishing, and registry scopes.

| Subcommand                                                          | Description                                                                                                                    |
| :------------------------------------------------------------------ | :----------------------------------------------------------------------------------------------------------------------------- |
| `pkg init [dir] [--name <name>] [--scope <scope>]`                  | Create a `zena-package.json` in the current directory or `dir`.                                                                |
| `pkg add <package>[@<version>] [--name <local>]`                    | Add a dependency, pin versions in `zena-lock.json`, and fetch it.                                                              |
| `pkg update [<name>...]`                                            | Re-select the latest allowed non-retracted versions, update `zena-lock.json`, and fetch them.                                  |
| `pkg fetch`                                                         | Fetch the packages pinned in `zena-lock.json` into the package cache.                                                          |
| `pkg link <path> [--name <local>] [--all]`                          | Link a local package or workspace into `.zena/links.json` without editing `zena-package.json`.                                 |
| `pkg unlink [<name>...] [--all]`                                    | Remove local package links from `.zena/links.json`.                                                                            |
| `pkg links [--json]` (`pkg list`)                                   | List active local package links.                                                                                               |
| `pkg login <handle or DID> [--no-browser \| --password-stdin]`      | Sign in to your AT Protocol account via OAuth (or app password) to publish.                                                    |
| `pkg logout`                                                        | End the active registry session.                                                                                               |
| `pkg publish [--scope <name> --yes] [--registry <url>]`             | Publish the current package at its manifest's `version` (or via `$ZENA_REGISTRY_TOKEN` in CI).                                 |
| `pkg create --scope <name> --yes [--registry <url>]`                | Create the current package on the registry and record its DID without publishing.                                              |
| `pkg retract <version> [--reason <text>] [--package <pkg>]`         | Mark a published version as retracted.                                                                                         |
| `pkg approve [<package>@]<version> \| <scope> \| <package> [--yes]` | Inspect or approve a pending release or membership change.                                                                     |
| `pkg scope <subcommand>`                                            | Manage scopes (`create`, `info`, `maintainers`, `add`, `remove`, `settings`, `policy`, `profile`, `upgrade`, `join`, `leave`). |
| `pkg org <subcommand>`                                              | Manage organization members (`add`, `remove`, `members`).                                                                      |
| `pkg team <subcommand>`                                             | Manage teams (`create`, `delete`, `members`, `settings`, `add`, `remove`).                                                     |
| `pkg owner <subcommand>`                                            | Manage package maintainers and approval thresholds (`add`, `remove`, `list`, `settings`).                                      |
| `pkg ci <create \| token \| retire> <scope>/<name>`                 | Manage CI automation accounts and tokens.                                                                                      |
| `pkg admin <allow \| deny \| list>`                                 | Manage scope creation allowlists (registry admins only).                                                                       |
