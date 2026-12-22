---
title: 'Status and Roadmap'
description: 'What works in Zena today, what is being built now, and what is deliberately not planned.'
---

Zena is **not ready for production use**. The compiler works and compiles itself,
but the language is still changing and will keep changing while
[nothing depends on it](/guide/why-zena/#no-users-is-a-superpower).

The repository's
[`PLAN.md`](https://github.com/elematic/zena/blob/main/PLAN.md) is the roadmap,
with links to the issue and the design document for each area. This page is a
summary of it.

## Where things stand

| Area                                   | Status                                         |
| -------------------------------------- | ---------------------------------------------- |
| Wasm GC code generation                | <span class="badge tip">Working</span>         |
| Self-hosted compiler                   | <span class="badge tip">Working</span>         |
| ZIR optimizing backend                 | <span class="badge tip">Working</span>         |
| Async functions and cancellation       | <span class="badge tip">Working</span>         |
| Components and WIT, on WASI 0.3        | <span class="badge tip">Working</span>         |
| Ownership and resources                | <span class="badge warning">In progress</span> |
| Static verification of contracts       | <span class="badge warning">In progress</span> |
| Package manager and registry           | <span class="badge warning">In progress</span> |
| Workers                                | <span class="badge warning">In progress</span> |
| Units of measure, n-dimensional arrays | <span class="badge info">Planned</span>        |

Working today: classes, mixins, interfaces, sealed classes and case classes;
records and tuples as values, with unboxed multi-value returns; generics
compiled once per type argument, with no boxing; exhaustive pattern matching;
exceptions; generators; `async`/`await` with structured cancellation; runtime
contracts (`requires`, `ensures` and loop `invariant`); refinement, distinct and
template literal types; `using`, `Own<T>` and `Borrow<T>` for resources; SIMD
and tail calls; and a standard library covering strings, collections, math,
time, JSON, regular expressions, files, HTTP and streams.

The compiler is written in Zena and compiles itself. Its backend, ZIR, inlines,
replaces virtual calls with direct ones, and removes functions, types and fields
that nothing reaches.
→ [ZIR: an optimizing IR](https://github.com/elematic/zena/blob/main/docs/design/ir.md) ·
[Bootstrapping](https://github.com/elematic/zena/blob/main/docs/design/bootstrapping.md)

## What is being built

**Value types.** Records and tuples that never allocate where the program does
not need an object, and value types with a name.
→ [Records and tuples](https://github.com/elematic/zena/blob/main/docs/design/records-and-tuples.md)

**Ownership.** Collections that hold owned resources, and the cases where a
resource is not yet released.
→ [Ownership](https://github.com/elematic/zena/blob/main/docs/design/ownership.md)

**Verification.** A verifier that proves contract clauses at compile time, with
class invariants and refinement types.
→ [Contracts guide](/guide/contracts/) · [Checks, analysis and proof](https://github.com/elematic/zena/blob/main/docs/design/checks-and-proofs.md)

**Numeric computing.** Operators and literals for every numeric type,
n-dimensional arrays and linear algebra, decimals, and units of measure, so
adding meters to feet is a compile error.
→ [Scientific computing](https://github.com/elematic/zena/blob/main/docs/design/scientific-computing.md)

**Workers.** Parallel execution in other instances of the program's own module,
with typed channels between them.
→ [Concurrency](https://github.com/elematic/zena/blob/main/docs/design/concurrency.md)

**Components.** Writing a component from WIT or from Zena with fewer wrapper
layers, and loading components into a running program.
→ [Components](https://github.com/elematic/zena/blob/main/docs/design/components/README.md)

**Packages and tools.** A package manager and a registry, installers for the
`zena` command, and the playground as a package.
→ [Package manager](https://github.com/elematic/zena/blob/main/docs/design/package-manager.md)

**Decorators and macros.** Decorators with arguments, on methods and classes, and
macros applied to expressions.
→ [Macros](https://github.com/elematic/zena/blob/main/docs/design/macros.md) · [Decorators](https://github.com/elematic/zena/blob/main/docs/design/decorators.md)

## What is not planned

Worth stating, because their absence is a design decision rather than a gap:

- **Automatic boxing of primitives**, or an `any` type that would require it.
  → [why](/development/design/automatic-boxing/)
- **Unions mixing primitives with references.**
  → [why](/development/design/unions/)
- **A garbage collector of our own.** The host's collector is the point.
- **Linear-memory-only builds.** Zena targets Wasm GC and assumes it.
- **Implicit numeric coercion, or truthiness.**

## Following along

Development happens in the open at
[github.com/elematic/zena](https://github.com/elematic/zena).
[GitHub issues](https://github.com/elematic/zena/issues) track known
defects, including ones the compiler currently has against itself.
