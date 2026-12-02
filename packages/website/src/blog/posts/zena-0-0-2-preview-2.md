---
title: 'Zena 0.0.2-preview.2: Faster Compiles, Zebra, and Stdlib Additions'
description: 'Our second CLI and package preview release brings faster compiles and lower memory usage, a full move to Zebra, new standard library APIs, an in-browser CLI shell, and an early preview of zena verify.'
date: 2026-12-02T18:30:00Z
author: justinfagnani
tags:
  - announcements
hero:
  image: '/images/blog/zena-0-0-2-preview-2.svg'
  alt: 'Terminal preview for Zena 0.0.2-preview.2 showing Zebra builds and an early zena verify preview'
---

Today we're publishing **Zena 0.0.2-preview.2**, our second prebuilt release of
the `zena` CLI and its companion packages, two weeks after our
[first preview release](/blog/2026/11/cli-and-package-manager/).

This release cuts compile and test times roughly in half with GC heap
reservation and compiler speedups, expands the standard library, finishes moving
the entire Zena repository onto Zebra for builds and scripts, and includes an
early preview of static contract verification (`zena verify`).

## Installing or updating

Run the install script to install or update to the latest preview release:

<zena-code-group class="code-group">

<figure>
<figcaption>macOS &amp; Linux</figcaption>

```sh
curl -fsSL https://zena-lang.dev/install.sh | sh
```

</figure>

<figure>
<figcaption>Windows (PowerShell)</figcaption>

```powershell
irm https://zena-lang.dev/install.ps1 | iex
```

</figure>

</zena-code-group>

Prebuilt archives for macOS (Apple Silicon), Linux (x86_64 and ARM64), and
Windows (x86_64) are also available on
[GitHub Releases](https://github.com/elematic/zena/releases) and the
[Releases page](/reference/releases/). See the [Install guide](/guide/install/)
for options and VS Code extension setup.

## Try the CLI in your browser

If you want to try the `zena` CLI without installing anything, we published an
experimental ZenaFX-based terminal shell at [/demos/shell/](/demos/shell/).

The shell runs unmodified Zena-compiled WebAssembly components—including `zena`,
`zenadoc`, `changes`, and `prompts`—inside Web Workers over an in-memory
`VirtualFilesystem` and WASI 0.3, rendered by ZenaFX onto a `<canvas>`. You can
compile and run a Zena file directly inside the browser shell:

```sh
zena build hello.zena -o /bin/hello.wasm && hello ZenaFX
zena run hello.zena
```

ZenaFX itself is still experimental and is held out of this release, so treat
`/demos/shell/` as an early look at both the CLI and our work on browser-hosted
Wasm components.

## Faster compiles and lower memory usage

Several runtime and compiler improvements landed together in this release:

- **Default GC heap reserve**: `zena` now reserves 192 MiB of garbage-collected
  heap address space for compiles via Wasmtime's `Store::gc_heap_grow`, leaving
  pages untouched until allocated. Small builds and package test suites run in
  roughly half the time. `ZENA_GC_RESERVE_MB` overrides the size (`0` disables
  it); programs started by `zena run` still default to no reserve.
- **Linux memory trimming**: `zena-runtime` trims glibc malloc arenas after
  Cranelift compilation and after nested component or core-module stores drop,
  returning gigabytes of freed compilation memory to the OS immediately.
- **Compiler speedups**: Reachability analysis, flow-analysis joins, the
  inliner, copy-coalescing liveness, and short string literal interning now skip
  redundant work across large builds.
- **Batched test compilation**: `zena test` caps and pools `CompileSession`
  batches across concurrent test steps (`ZENA_TEST_COMPILE_BATCH`, default 10),
  pipelining test execution as each batch finishes.

## Language, standard library, and tooling

- **Signals and async**: Added the `@signal` field decorator in `zena:signals`,
  decorator support for private (`var #x: T`) and split-visibility
  (`var(#x) x: T`) fields, and `AsyncComputed<T>` with `isPending(signal)` so
  async derived values track signal reads across `await` boundaries and cancel
  in-flight runs when dependencies change. (`CancelScope` in `zena:async` was
  renamed to `AsyncScope`, a breaking change.)
- **Collections and JSONC**: Added `Array.filterMap(f)`, `Array.sorted(compare)`,
  `Map.update(key, updater, ifAbsent)`, `Iterable.toArray()`, widened
  `Array.from` / `GrowableArray.from` / `FixedArray.from` to accept any
  `Iterable<T>`, and added `parseJsonc` plus optional `allowTrailingCommas` on
  `JsonOptions` in `zena:json`.
- **Virtual filesystems and interactive Wasm**: Added the `Filesystem`
  interface, `HostFilesystem`, `VirtualFilesystem`, and a sealed `FsError`
  hierarchy in `zena:fs`; WASI 0.3 filesystem interposition via `zena:wasm/vfs`;
  and interactive Wasm component sessions (`zena:wasm/run-interactive`) with
  streaming stdio, virtual terminal sizing, and cancellation.
- **WIT and Component Model**: `--wit <directory>` automatically loads packages
  from `deps/`, components built against a declared `--world` import only the
  interfaces the program reaches, and nested `result<T, E>` types and nested
  package sibling `use` paths are fixed.
- **Node literals and bug fixes**: Added syntax, formatting, and lowering for
  node literals (`Type<T>(args) { ... }`), binding expressions (`$(expr)`), and
  decorated expressions (`@tag expr`) via `Builder.construct` and
  `Builder.entry` in `zena:core`. Fixed extension-class `==`/`!=` lowering,
  `try` blocks whose branches all return or throw, generic inference for unions
  and extended interfaces, and formatter handling of destructured parameters and
  `for await`.

## Whole repository moved to Zebra

We retired Wireit and moved the entire Zena repository—local builds, test
suites, and GitHub Actions CI—onto **Zebra**, our own build orchestrator built
into `zena` (`zena build`, `zena test`, `zena run`).

Alongside the migration, Zebra gained:

- An extensible `RuleRegistry` with declarative `zena:build`, `ts:build`
  (deriving inputs and outputs from `tsconfig.json`), and `rust:build` (deriving
  inputs, workspace roots, and artifacts from `Cargo.toml`) rules.
- Tree-structured `concurrencyGroups` in `zena-lang:workflow` and
  `zena-lang:zebra`, with `ZEBRA_GROUP_<NAME>` environment overrides.
- Atomic `.zebra/state.json` writes so interrupted writes never corrupt local
  build state.
- A new **`zena-lang:toml`** package providing a TOML 1.0 parser and data model,
  used by `rust:build` and available on its own.

## Advent of Code 2026

We also kicked off [Advent of Code 2026 in Zena](/blog/2026/12/advent-of-code-2026/)
with a dedicated browser playground at
[/advent-of-code/2026/](/advent-of-code/2026/) featuring preloaded `input.txt`
files and toggleable solutions. Solving the daily puzzles has already paid off
in this release—`Array.filterMap`, `Array.sorted`, `Map.update`,
`Iterable.toArray()`, and several inference and formatter fixes all came
directly from writing Days 1 and 2.

## Early preview: static verification (`zena verify`)

Zena's **runtime and `debug` contracts** (`requires`, `ensures`, and loop
`invariant`s) are usable today: unmarked clauses are checked at runtime, and
`debug` clauses run in tests and debug builds.

This release also includes the first version of **`zena verify`**, our static
contract verifier. **It is still very early and not ready for real-world use**,
since it currently models integer (`i32`/`i64`) arithmetic, bit operations,
branches, and loop invariants, while treating function calls, mutable fields,
and arrays as unknown values. Even so, you can try it out today on small
self-contained functions.

For example, take the classic integer-overflow midpoint bug:

```zena
export function midpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  ensures (lo <= result && result <= hi)
{
  return lo + ((hi - lo) >> 1);
}

export function naiveMidpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  ensures (lo <= result && result <= hi)
{
  return (lo + hi) >> 1;
}
```

Running `zena verify --verbose` proves `midpoint`'s postcondition for every
32-bit integer input and catches the overflow in `naiveMidpoint`:

```text
midpoint.zena:3:3: midpoint: 'ensures (lo <= result && result <= hi)' is proved.
midpoint.zena:11:3: naiveMidpoint: 'ensures (lo <= result && result <= hi)' is not proved. It fails for lo = 2, hi = 2147483646, where result = -1073741824.
```

An unproved `static` clause fails verification, while an unproved runtime clause
falls back to its runtime check (and a clause shown to fail on concrete inputs
always fails verification).

Under the hood, the verifier is built on three new packages written in Zena:

- **`zena-lang:sat`**: A conflict-driven clause-learning SAT solver in the shape
  of MiniSat 2.2, with assumptions, conflict budgets, DIMACS I/O, and checked
  DRAT proofs.
- **`zena-lang:smt`**: A solver for boolean and bit-vector formulas (up to 64
  bits) with algebraic and polynomial rewriting, SMT-LIB 2 output, and checked
  answers.
- **`zena-lang:verifier`**: Translates a function's lowered ZIR into formulas
  and queries `zena-lang:smt`.

This is the first piece of a larger formal verification roadmap. Ahead on that
plan are **refinement types** (`type Positive = i32 where (self > 0)`) so
invariants travel with types across calls and collections, call-site contract
checking, interval analysis, models for mutable fields and arrays, library-level
proofs, and eventually **lemmas**, termination (`decreases`), and bounded
quantifiers. We hope to have formal verification much more ready to try very
early next year.

## Get started

- Update or install `zena` from the [Install guide](/guide/install/).
- Try `zena` directly in your browser at [/demos/shell/](/demos/shell/) or solve
  a puzzle in the [Advent of Code 2026 playground](/advent-of-code/2026/).
- Browse packages at [pkg.zena-lang.dev](https://pkg.zena-lang.dev) and the full
  changelog on [GitHub Releases](https://github.com/elematic/zena/releases).
- Share feedback or questions in the
  [Zena Discord](https://discord.gg/ucRZz8VHy), on
  [Bluesky](https://bsky.app/profile/zena-lang.dev), or on
  [GitHub](https://github.com/elematic/zena).
