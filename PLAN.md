# Zena Roadmap

Zena is a statically typed language for WebAssembly GC, with TypeScript's
syntax, a sound type system and no implicit coercion. This page says where
the project is and what is being built next, one paragraph per area.

It does not track tasks. Tasks and bugs are
[GitHub issues](https://github.com/elematic/zena/issues), and designs are
in [docs/design/](docs/design/). Each area below links to the issue and the
document to start from. Project instructions and coding standards are in
[AGENTS.md](AGENTS.md).

## Where Zena is today

- **The compiler is written in Zena and compiles itself.** A fresh checkout
  builds from a compiler module kept in the repository, and a test checks
  that the compiler reproduces itself byte for byte
  ([bootstrapping.md](docs/design/bootstrapping.md)). Code generation goes
  through ZIR, an SSA intermediate representation with an optimizer:
  inlining, direct calls in place of virtual ones, scalar replacement, and
  removal of unreached functions, types and fields
  ([ir.md](docs/design/ir.md)).
- **The language.** Classes, mixins, interfaces, sealed classes and case
  classes. Records and tuples as values. Generics compiled once per type
  argument, with no boxing. Pattern matching, exceptions, generators, and
  `async`/`await` with structured cancellation. Contracts checked at run
  time, and refinement, distinct and template literal types. Ownership for
  resources: `using`, `Own<T>` and `Borrow<T>`. SIMD, tail calls and field
  decorators. The [language reference](docs/language-reference.md)
  describes all of it.
- **Targets.** A program compiles to a Wasm GC module for a JavaScript
  host, or to a WebAssembly component for a WASI 0.3 host
  ([targets.md](docs/design/targets.md)). Zena imports and exports WIT
  interfaces directly, with no separate bindings generator
  ([components](docs/design/components/README.md)).
- **The standard library.** Strings, collections, math, time, JSON, regular
  expressions, files, HTTP, streams, signals and testing
  ([standard-library.md](docs/design/standard-library.md)).
- **Tools.** One `zena` command builds, runs, tests, formats, lints,
  type-checks and documents a package. With it come a build system, a
  language server with a VS Code extension, and a playground that runs in
  the browser.
- **ZenaFX**, a UI system for graphical applications written in Zena, with
  a native runtime and a browser runtime
  ([zenafx-ui.md](docs/design/zenafx-ui.md)).

## What is being built

### Language

- **Value types.** Records and tuples that never allocate where the
  program does not need an object: the remaining lowerings, `inline` in
  more positions, and value types with a name.
  [#140](https://github.com/elematic/zena/issues/140) ·
  [records-and-tuples.md](docs/design/records-and-tuples.md) ·
  [row-types.md](docs/design/row-types.md)
- **Ownership.** Collections that hold owners, owners captured by closures,
  and the cases where a resource is still not released.
  [#1858](https://github.com/elematic/zena/issues/1858) ·
  [ownership.md](docs/design/ownership.md)
- **Verification.** A verifier that proves contract clauses at compile
  time, so a proved clause needs no check at run time. With it: class
  invariants, refinement types, and proofs that hold for every program
  that uses a library.
  [#1605](https://github.com/elematic/zena/issues/1605) ·
  [#1608](https://github.com/elematic/zena/issues/1608) ·
  [#1464](https://github.com/elematic/zena/issues/1464) ·
  [verifier.md](docs/design/verifier.md) ·
  [checks-and-proofs.md](docs/design/checks-and-proofs.md)
- **Numeric computing.** Operators and literals for every numeric type,
  n-dimensional arrays and linear algebra, decimals, and units of measure.
  [#894](https://github.com/elematic/zena/issues/894) ·
  [#893](https://github.com/elematic/zena/issues/893) ·
  [scientific-computing.md](docs/design/scientific-computing.md) ·
  [units-of-measure.md](docs/design/units-of-measure.md)
- **Async and generators.** `await` on several futures at once, `async`
  blocks, reports of failures nothing observed, promises and abort signals
  on JavaScript hosts, and generators that cost what a hand-written
  iterator costs.
  [#1863](https://github.com/elematic/zena/issues/1863) ·
  [#1864](https://github.com/elematic/zena/issues/1864) ·
  [#1865](https://github.com/elematic/zena/issues/1865) ·
  [#1866](https://github.com/elematic/zena/issues/1866) ·
  [#268](https://github.com/elematic/zena/issues/268) ·
  [async.md](docs/design/async.md) ·
  [generators.md](docs/design/generators.md)
- **Workers.** Parallel execution in other instances of the program's own
  module, with typed channels between them. The first stage runs on
  wasmtime: a worker started at a top-level function, exchanging byte
  messages. [concurrency.md](docs/design/concurrency.md)
- **Decorators and macros.** Decorators with arguments, on methods and
  classes, and macros applied to expressions.
  [#1871](https://github.com/elematic/zena/issues/1871) ·
  [decorators.md](docs/design/decorators.md) ·
  [macros.md](docs/design/macros.md)

### Compiler

- **Smaller and faster output.** More of the optimizer, sharing code
  between instantiations of a generic, and a size mode.
  [#314](https://github.com/elematic/zena/issues/314) ·
  [#428](https://github.com/elematic/zena/issues/428) ·
  [optimization-pipeline.md](docs/design/optimization-pipeline.md)
- **Faster compiles.** Lowering a generic function once for all its type
  arguments, lowering a file once for every program that uses it, and a
  compiler that allocates less.
  [#410](https://github.com/elematic/zena/issues/410) ·
  [#199](https://github.com/elematic/zena/issues/199) ·
  [template-zir.md](docs/design/template-zir.md) ·
  [open-zir.md](docs/design/open-zir.md)

### Platform

- **Components.** Writing a component from WIT or from Zena, with fewer
  wrapper layers, and loading components into a running program as
  extensions.
  [#1750](https://github.com/elematic/zena/issues/1750) ·
  [#593](https://github.com/elematic/zena/issues/593) ·
  [wit-interop.md](docs/design/components/wit-interop.md)
- **Packages.** A package manager, and a registry that hosts packages.
  [#684](https://github.com/elematic/zena/issues/684) ·
  [#590](https://github.com/elematic/zena/issues/590) ·
  [package-manager.md](docs/design/package-manager.md)
- **Distribution.** Installers for the `zena` command, the compiler as a
  component, and the playground as a package.
  [#150](https://github.com/elematic/zena/issues/150)
- **ZenaFX.** Rendering on the GPU, developer tools, and audio and video.
  [#1502](https://github.com/elematic/zena/issues/1502) ·
  [#1503](https://github.com/elematic/zena/issues/1503) ·
  [#1504](https://github.com/elematic/zena/issues/1504) ·
  [#1872](https://github.com/elematic/zena/issues/1872)
