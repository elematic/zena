---
layout: home.njk
title: Home
---

<!--
  The hero heading breaks exactly where this markup breaks: `.name` and `.text`
  are `white-space: pre-wrap`, so the newlines below are the ones you see
  rendered.

  Keep each block free of blank lines — markdown ends an HTML block at the first
  blank line, and everything after it would be parsed as markdown.
-->
<div class="hero">
  <div class="container">
    <div class="hero-warning-banner">
      <span class="badge danger">Warning</span>
      <span>Zena is under active development, changing rapidly, full of bugs, and not ready for use.</span>
      <a href="#project-status">See Project Status &darr;</a>
    </div>
    <div class="hero-grid">
      <div class="main">
        <div class="text">
          <h1>Zena</h1>
          <p class="title">A fast, familiar, modern, safe language for WebAssembly GC</p>
          <p class="tagline">TypeScript-like syntax with sound types, expressive data modeling, formal verification, and structured concurrency—compiling directly to tiny Wasm binaries with no bundled runtime.</p>
        </div>
        <div class="actions">
          <div class="action">
            <a class="button medium brand" href="/guide/getting-started/">Get started</a>
          </div>
          <div class="action">
            <a class="button medium alt" href="/guide/why-zena/">Why Zena?</a>
          </div>
          <div class="action">
            <a class="button medium alt" href="https://github.com/elematic/zena" target="_blank" rel="noreferrer">View on GitHub</a>
          </div>
        </div>
      </div>
      <div class="hero-code">
        <zena-code-carousel>

<figure>
<figcaption>Arrays &amp; records</figcaption>

```zena
let user = {
  name: 'Ada',
  roles: ['admin', 'developer', 'guest'],
};

let activeRoles = user.roles
  .filter((r) => r != 'guest')
  .map((r) => r.toUpperCase());

for (let role in activeRoles) {
  console.log(`${user.name}: ${role}`);
}
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; Ada: ADMIN
&rarr; Ada: DEVELOPER</code></pre>
</div>
</figure>

<figure>
<figcaption>Classes</figcaption>

```zena
class Counter {
  var count: i32 = 0;
  #step: i32;

  new(this.#step);

  increment() {
    this.count += this.#step;
  }
}

let c = new Counter(5);
c.increment();
console.log(`Count: ${c.count}`);
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; Count: 5</code></pre>
</div>
</figure>

<figure>
<figcaption>Pattern matching</figcaption>

```zena
sealed class Shape {
  case Circle(radius: f64)
  case Rect(width: f64, height: f64)
}

let area = (shape: Shape): f64 => match (shape) {
  case Circle {radius}: 3.14159 * radius * radius
  case Rect {width, height}: width * height
};

let shape = new Circle(10.0);
console.log(`Area: ${area(shape)}`);
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; Area: 314.159</code></pre>
</div>
</figure>

<figure>
<figcaption>Pipelines</figcaption>

```zena
"Echo!"
  |> shout($)
  |> repeat($, 2)
  |> console.log($);
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; ECHO!ECHO!</code></pre>
</div>
</figure>

<figure>
<figcaption>Maps</figcaption>

```zena
let scores = {'José' => 99, 'Kim' => 97};
scores['Xavier'] = 98;

if (let (true, score) = scores.get('Xavier')) {
  console.log(`Xavier scored ${score}`);
} else {
  console.log(`No score for Xavier`);
}
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; Xavier scored 98</code></pre>
</div>
</figure>

<figure>
<figcaption>Expressions</figcaption>

```zena
let count = try { parseI32(input) } catch (e) { 0 };
console.log(
  if (count == 1) { '1 item' } else { `${count} items`}
)
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; 5 items</code></pre>
</div>
</figure>

<figure>
<figcaption>Contracts &amp; verification</figcaption>

```zena
type Port = i32 where (self > 0 && self < 65536);

class Account {
  var balance: i32;
  new(this.balance) requires (balance >= 0);

  withdraw(amount: i32): i32
    requires (amount > 0 && this.balance >= amount)
    ensures (this.balance == old(this.balance) - amount)
  {
    this.balance -= amount;
    return this.balance;
  }
}

let port: Port = 8080; // verified at compile time
let acct = new Account(100);
console.log(`Port ${port}, remaining: ${acct.withdraw(35)}`);
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; Port 8080, remaining: 65</code></pre>
</div>
</figure>

<figure>
<figcaption>Parallel workers</figcaption>

```zena
import {WorkerPool, parallelism} from 'zena:worker';

function square(n: i32): i32 {
  return n * n;
}

using pool = WorkerPool.create(parallelism());
let factor = 3;
let results = await pool.map([1, 2, 3, 4], (n) => square(n) * factor);
for (let r in results) {
  console.log(`${r}`);
}
```

<div class="carousel-output">
  <div class="output-label">Output</div>
  <pre><code>&rarr; 3
&rarr; 12
&rarr; 27
&rarr; 48</code></pre>
</div>
</figure>

        </zena-code-carousel>
      </div>
    </div>

  </div>
</div>

<div class="home-section home-news">
  <div class="container prose">

## News

<div class="news-cards">
  <article class="news-card">
    <div class="news-card-box">
      <div class="news-card-header">
        <div class="news-card-icon" aria-hidden="true">📦</div>
        <div class="news-card-heading">
          <span class="news-card-date">December 2026</span>
          <h3 class="news-card-title"><a class="news-card-title-link" href="/blog/2026/12/zena-0-0-2-preview-2/">Zena 0.0.2-preview.2</a></h3>
        </div>
      </div>
      <p class="news-card-desc">Our second preview release brings faster compiles, a full move to Zebra, new standard library APIs, and an early preview of zena verify.</p>
      <div class="news-card-links">
        <a class="news-card-link-value" href="/blog/2026/12/zena-0-0-2-preview-2/">Read the post <span class="icon-arrow-right news-card-link-icon"></span></a>
        <a class="news-card-link-value" href="/guide/install/">Install Zena <span class="icon-arrow-right news-card-link-icon"></span></a>
      </div>
    </div>
  </article>
  <article class="news-card">
    <div class="news-card-box">
      <div class="news-card-header">
        <div class="news-card-icon" aria-hidden="true">🎄</div>
        <div class="news-card-heading">
          <span class="news-card-date">December 2026</span>
          <h3 class="news-card-title"><a class="news-card-title-link" href="/blog/2026/12/advent-of-code-2026/">Advent of Code 2026</a></h3>
        </div>
      </div>
      <p class="news-card-desc">Solve this year's Advent of Code puzzles in Zena right in the browser, with starter files, sample inputs, and our solutions when you want a peek.</p>
      <div class="news-card-links">
        <a class="news-card-link-value" href="/blog/2026/12/advent-of-code-2026/">Read the post <span class="icon-arrow-right news-card-link-icon"></span></a>
        <a class="news-card-link-value" href="/advent-of-code/2026/">Open the playground <span class="icon-arrow-right news-card-link-icon"></span></a>
      </div>
    </div>
  </article>
</div>

  </div>
</div>

<!-- `grid-4` on each item gives four across on desktop, two on tablet. -->
<div class="features">
  <div class="container">
    <div class="items">
      <div class="item grid-4">
        <a class="feature link" href="/guide/web-assembly/">
          <article class="box">
            <div class="header">
              <div class="icon">🎯</div>
              <h2 class="title">WebAssembly GC native</h2>
            </div>
            <p class="details">Primitives, references, records, tuples, and arrays map directly to Wasm GC types, with direct WIT component integration. No allocator, garbage collector, or runtime bundled in your module.</p>
            <div class="link-text">
              <p class="link-text-value">WebAssembly <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/guide/performance/">
          <article class="box">
            <div class="header">
              <div class="icon">⚡</div>
              <h2 class="title">Fast, tiny binaries</h2>
            </div>
            <p class="details">Direct Wasm mapping, monomorphized generics, SRoA, argument explosion, and multi-value returns eliminate allocations and produce some of the smallest, fastest Wasm modules available.</p>
            <div class="link-text">
              <p class="link-text-value">Performance <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/guide/correctness/">
          <article class="box">
            <div class="header">
              <div class="icon">🔐</div>
              <h2 class="title">Sound &amp; predictable</h2>
            </div>
            <p class="details">A sound type system with non-nullable references, guaranteed initialization, exhaustive pattern matching, refinement and template literal types, and zero implicit coercion.</p>
            <div class="link-text">
              <p class="link-text-value">Correctness <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/guide/verification/">
          <article class="box">
            <div class="header">
              <div class="icon">✓</div>
              <h2 class="title">Formal verification</h2>
            </div>
            <p class="details">Built-in contracts and refinement types combine always-on local flow verification with a self-hosted SMT solver that proves <code>spec</code> clauses, strips proved runtime checks, and caches proofs.</p>
            <div class="link-text">
              <p class="link-text-value">Verification <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/guide/workers/">
          <article class="box">
            <div class="header">
              <div class="icon">🧵</div>
              <h2 class="title">Structured concurrency &amp; workers</h2>
            </div>
            <p class="details"><code>async</code>/<code>await</code> with structured <code>TaskGroup</code> cancellation, paired with multi-core <code>WorkerPool</code>s and typed channels whose codecs are generated by the compiler.</p>
            <div class="link-text">
              <p class="link-text-value">Workers <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/guide/overview/">
          <article class="box">
            <div class="header">
              <div class="icon">🧘</div>
              <h2 class="title">Familiar syntax</h2>
            </div>
            <p class="details">TypeScript-like syntax combined with proven ideas from Rust, Swift, Dart, Scala, and Kotlin. Easy to read and write for both human developers and AI coding agents.</p>
            <div class="link-text">
              <p class="link-text-value">Language overview <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/guide/overview/#borrowed-from-other-languages">
          <article class="box">
            <div class="header">
              <div class="icon">🦾</div>
              <h2 class="title">Modern ergonomics</h2>
            </div>
            <p class="details">Expression-oriented control flow, pattern matching, sealed classes, pipelines, builder syntax, signals, tail calls, and deterministic <code>using</code> resource cleanup.</p>
            <div class="link-text">
              <p class="link-text-value">Inspiration <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
      <div class="item grid-4">
        <a class="feature link" href="/reference/cli/">
          <article class="box">
            <div class="header">
              <div class="icon">🛠️</div>
              <h2 class="title">Self-hosted toolchain</h2>
            </div>
            <p class="details">Compiler, verifier, formatter, linter, test and benchmark runners, build system, WIT parser, LSP, and this site's server—all written in Zena and running on WebAssembly.</p>
            <div class="link-text">
              <p class="link-text-value">Zena CLI <span class="icon-arrow-right link-text-icon"></span></p>
            </div>
          </article>
        </a>
      </div>
    </div>
  </div>
</div>

<div class="home-section home-install">
  <div class="container prose">

## Install

One command installs the `zena` CLI, with the compiler, standard library,
test runner, formatter, linter, package manager and language server in it:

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

[More ways to install](/guide/install/), including the VS Code extension, or
[get started](/guide/getting-started/).

  </div>
</div>

<div class="home-section">
  <div class="container prose">

## Beyond TypeScript

While Zena's syntax is inspired by TypeScript, it goes beyond with features
that elevate everyday safety, performance, and developer ergonomics:

<div class="differentiators-list">
  <div class="differentiator-item">
    <div class="differentiator-icon" aria-hidden="true">🔀</div>
    <div class="differentiator-content">
      <div class="differentiator-header">
        <h3 class="differentiator-title">Algebraic Data Types &amp; Pattern Matching</h3>
        <span class="badge success">Complete</span>
      </div>
      <p class="differentiator-contrast">Replace boilerplate discriminant tags and switch-case with first-class sealed classes and compiler-enforced pattern matching.</p>
      <p class="differentiator-desc">Deep destructuring and exhaustive <code>match</code> expressions guarantee at compile time that every case is handled—with zero runtime overhead and no <code>assertNever</code> workarounds. <a href="#pattern-matching">Learn more &darr;</a></p>
    </div>
  </div>
  <div class="differentiator-item">
    <div class="differentiator-icon" aria-hidden="true">✓</div>
    <div class="differentiator-content">
      <div class="differentiator-header">
        <h3 class="differentiator-title">Contracts, Refinement Types &amp; Formal Verification</h3>
        <span class="badge warning">In progress</span>
      </div>
      <p class="differentiator-contrast">Preconditions, postconditions, loop invariants, and <code>where</code> refinements checked by local flow rules and an integrated SMT solver.</p>
      <p class="differentiator-desc">Literals and local flow rules verify at check time with zero solver overhead. <code>zena check --verify</code> and <code>zena build --verify</code> prove <code>spec</code> clauses, strip proved runtime checks, enforce zero-runtime-error strict mode, and cache proofs in <code>zena-proofs.json</code>. <a href="/guide/verification/">Read the guide &rarr;</a></p>
    </div>
  </div>
  <div class="differentiator-item">
    <div class="differentiator-icon" aria-hidden="true">🧵</div>
    <div class="differentiator-content">
      <div class="differentiator-header">
        <h3 class="differentiator-title">Structured Concurrency &amp; Multi-Core Workers</h3>
        <span class="badge warning">In progress</span>
      </div>
      <p class="differentiator-contrast">First-class async cancellation plus isolated multi-threaded workers running the same compiled program.</p>
      <p class="differentiator-desc"><code>TaskGroup</code> cancellation flows through a dedicated language channel with <code>cancel</code> and <code>shielded</code> blocks—and propagates into OS-thread workers. <code>WorkerPool</code> and typed channels exchange <code>Sendable</code> classes and closures with compiler-generated codecs and zero shared-memory data races. <a href="/guide/workers/">Read the guide &rarr;</a></p>
    </div>
  </div>
  <div class="differentiator-item">
    <div class="differentiator-icon" aria-hidden="true">⚡</div>
    <div class="differentiator-content">
      <div class="differentiator-header">
        <h3 class="differentiator-title">Value Types &amp; Zero-Allocation Optimizations</h3>
        <span class="badge success">Complete</span>
      </div>
      <p class="differentiator-contrast">Records, tuples, and multi-value returns without heap allocation overhead.</p>
      <p class="differentiator-desc">Records and tuples have value semantics, and ZIR optimizations—scalar replacement of aggregates (SRoA), argument explosion, and WebAssembly multi-value returns—eliminate allocations across calls and loops. Unboxed value classes are next. <a href="#value-types">Learn more &darr;</a></p>
    </div>
  </div>
  <div class="differentiator-item">
    <div class="differentiator-icon" aria-hidden="true">📦</div>
    <div class="differentiator-content">
      <div class="differentiator-header">
        <h3 class="differentiator-title">Affine Ownership &amp; Resource Management</h3>
        <span class="badge warning">In progress</span>
      </div>
      <p class="differentiator-contrast">Safe, deterministic lifecycle tracking for native handles, WASI files, workers, and linear memory.</p>
      <p class="differentiator-desc">Unlike JavaScript’s purely runtime <code>using</code>, Zena's static <code>Own&lt;T&gt;</code> and <code>Borrow&lt;T&gt;</code> types enforce move semantics at compile time to prevent use-after-free and double-free bugs—without Rust's complex lifetime annotations. <a href="#ownership">Learn more &darr;</a></p>
    </div>
  </div>
  <div class="differentiator-item">
    <div class="differentiator-icon" aria-hidden="true">🧩</div>
    <div class="differentiator-content">
      <div class="differentiator-header">
        <h3 class="differentiator-title">Native WIT &amp; WebAssembly Components</h3>
        <span class="badge warning">In progress</span>
      </div>
      <p class="differentiator-contrast">Direct compiler integration with the WebAssembly Component Model.</p>
      <p class="differentiator-desc">Import and export <code>.wit</code> world interfaces directly as native Zena types and functions. Eliminates external code-generation steps and serialization glue for composability across the Wasm ecosystem. <a href="#wit-integration">Learn more &darr;</a></p>
    </div>
  </div>
</div>

## Examples

Explore Zena's features through interactive examples. Zena's compiler and
language service are written in Zena and run in the browser via WebAssembly.
See more examples in the [Playground &rarr;](./playground/).

<zena-example-playground>
{% include "playground-examples.njk" %}
</zena-example-playground>

## Language features

<details id="syntax">
  <summary>TypeScript-inspired syntax</summary>

Zena's syntax is directly inspired by TypeScript, with familiar expressions,
functions, object literals (records in Zena), classes, type annotations, strings,
template literals, destructuring/spread, enums, imports/exports, and more nearly identical to TypeScript.

This familiarity makes Zena code intuitive to read and write for humans and
AI tools alike, with virtually no ramp-up time for syntax.

However, Zena deliberately diverges from JavaScript to avoid historical baggage
and add ergonomic improvements:

- `var` is block scoped, `let` is immutable.
- Pattern-matching `match` replaces `switch`.
- `if`, `match`, `try`, `throw`, `return`, `continue`, and `break` are
  expressions.
- `if/let` and `while/let` allow local declarations, and
  along with `for/let`, allow patterns in their conditions.
- Map literals with `{key1 => value1, key2 => value2}` syntax.
- No ternary operator so there's no ambiguity with optional chaining or
  nullable type shorthand. Use `if` expressions instead.
- No `++` or `--` operators. Use `+=` and `-=` instead.
- Class accessors are grouped, forcing consistent types.
- Optional chaining doesn't require a `.`: `o?.x`, `o?()`, and `o?[k]` are all valid.
- `as` is used to rename destructured object properties, matching `import`.
  This is more clear than `:` and resolves ambiguities with pattern matching.
- No `for-of` loops. `for-in` is the iterator protocol loop.
- `from 'path' import {...};` syntax.
- Semicolons are required.

This syntax evolution helps Zena be pleasant and consistent, while still being easy to adopt.

</details>

<details id="type-system">
  <summary>Sound, static, & expressive type system</summary>

Zena is statically, strictly, and soundly typed from the ground up. Type safety
is guaranteed at compile time, and there are no runtime type errors.

Much of this is required for Zena to compile to efficient Wasm, but Zena goes
further to close common soundness holes:

- **Non-nullable references**: References are non-nullable by default. `null` is
  added to types via standard unions.
- **No implicit type coercion**: Zena does not perform implicit type coercion.
- **No unchecked casts**: Downcasts are checked at runtime. This ensures runtime
  soundness.
- **No `any` type**: Because there is no Wasm GC `any` type, Zena doesn't
  include it, and never has to automatically box primitive values. Zena
  includes Wasm's `anyref` instead.
- **Restrictions on unions**: Union types cannot mix primitives, or contain
  primitives and references, to ensure that types are always runtime
  distinguishable. Unions cannot be cast to to keep casts a single runtime
  operation.
- **Generics are reified**: `Array<Foo>` and `Array<Bar>` compile to different
  types in Wasm, and type checks work with generics, like `is Array<Foo>`.
- **Guaranteed class initialization**: Zena adopts Dart-style initializer lists
  so that `this` references never escape a constructor before being fully
  initialized, so classes never lie about the types of their fields.

On top of this, Zena adds powerful and ergonomic type system features:

- **Nominal and structural typing**: Classes, interfaces, and mixins are
  nominal, while records, tuples, and functions are structural.
- **Affine types**: `Own<>` and `Borrow<>` types provide compile-time
  control over ownership and borrowing without complex lifetime annotations.
- **Distinct and opaque types**: `distinct` and `opaque` type aliases create
  new nominal names for existing types to help avoid accidentally mixing
  values that happen to share the same underlying type.
- **Refinement and template literal types**: `where` predicates
  (`type Port = i32 where (self > 0 && self < 65536)`) and template literal
  types (``type Route = `${'GET' | 'POST'} /${String}` ``) constrain values
  with zero wrapper allocation, verified by check-time flow rules or checked
  at explicit `is`/`as` boundaries.
- **Extension classes**: Extension classes provide zero-cost compile-time
  wrapping for existing types.
- **Contextual inference**: Local variables and closures benefit from
  bidirectional contextual inference, reducing the need for explicit type
  annotations.
- **Unions**: Zena provides convenient union types.
- **Literal types**: Literal types allow you to write specific primitive
  values as a type, and closed sets of them as unions.
- **`this` type**: The `this` type refers to the current instance of the class,
  allowing base classes, interfaces, and mixins to refer to the current class
  without complicated f-bounded polymorphism.

This combination of type system features makes Zena safe and accurate, but also
flexible enough to feel more like a dynamic language.

</details>

<details id="garbage-collection">
  <summary>Garbage collection</summary>

Zena is a garbage-collected language, providing memory safety and developer
convenience for everyday programming. Zena compiles directly to WebAssembly GC,
so no garbage collector is bundled with your binary.

Uniquely, Zena pairs its garbage collector with an affine ownership system
(`Own<T>`, `Borrow<T>`), allowing safe, automatic management of foreign handles
and non-GC resources alongside standard managed objects. Zena also allows direct
WebAssembly linear memory access with the `zena:memory` library for integration
with WASI and other systems.

In the near future Zena-allocated linear memory will be automatically managed by
the affine type system, and value types will allow declaring structured data
that can live in linear memory or in the GC heap, freely mixed.

</details>

<details id="functional-programming">
  <summary>Functional programming</summary>

Zena supports many functional programming patterns, including:

- Closures and higher-order functions
- Immutable by default
- Expression-oriented control flow
- Pattern matching
- Pipelines

Lightweight, shallowly immutable data structures like records and tuples let you
write complex programs without defining classes. Inline value types, like inline
tuples, let you represent concepts like `Result<>` and `Option<>` with guaranteed
no heap allocations. The `Iterable` interface includes powerful methods like
`map`, `filter`, and `fold` so you can write declarative data transforms on
any collection, and generators make it trivial to build iterators.

Explicit tail calls (`tail return`) compile directly to WebAssembly tail-call
instructions, running recursive algorithms in constant stack space, and adopt
futures without allocating intermediate frames in `async` functions.

Control flow like `if`, `match`, `try-catch`, `return`, `throw`, `continue`, and `break` are all expressions, making it easy to compose functions and control flow.

</details>

<details id="object-oriented-programming">
  <summary>Powerful object-oriented programming</summary>

- **Classes**: Zena classes are static, and have no common base class.
- **Mixins**: Zena allows composition of classes with linearizable mixins. You
  don't need deep class hierarchies to share implementation, and there is no
  confusing multiple-inheritance resolution.
- **Sound constructors**: Zena ensures that constructors initialize all fields
  before constructor bodies run, so that partially initialized `this`
  references are never possible.
- **Immutable-by-default fields**: Fields are immutable by default. They can be
  marked as mutable with the `var` keyword.
- **Operator overloading**: Classes and extension classes can define arithmetic,
  bitwise, equality, and indexing operators with static dispatch and no boxing.
- **Lexical private fields**: Private fields are lexical, and cannot be accessed
  from outside the class. The JavaScript-style `#` prefix means they never collide with public fields, and direct dispatch means they're always fast.
- **Sealed and case classes (sum types)** Sealed class hierarchies enable
  powerful pattern matching and exhaustive checking. Concise case classes let
  you define your cases with minimum boilerplate, emulating tagged enums without a different basic data structure type.
- **Extension classes** Extension classes provide zero-cost compile-time
  wrapping for existing types.
- **Symbol-keyed members** Instead of a rigid public/protected/private access
  control hierarchy, Zena allows class members to be named by symbols, which
  can be shared in any number of ways. Implement protected or friend access.

</details>

<details id="pattern-matching">
  <summary>Pattern matching</summary>

Zena’s pattern matching is powerful and pervasive. It is available in `match`,
`if`, and `while` expressions, and is the basis of destructuring in variable
declarations and function parameters.

Patterns can match on values, records, tuples, classes, interfaces, and mixins,
and can be nested to arbitrary depth. Patterns can also include guards that
refine the match with arbitrary boolean expressions.

The compiler enforces
exhaustiveness checking on `match` expressions, ensuring that all cases are
handled. Exhaustiveness checking is enforced for enums, unions, and sealed
class hierarchies.

Sealed classes in Zena let you define algebraic data types with state and
behavior in a concise and ergonomic way, built on the same abstractions as
normal classes.

</details>

<details id="generators-async">
  <summary>Generators, async functions &amp; structured concurrency</summary>

Zena supports synchronous generators, async functions, and async generators
(`async gen` with `for await`). The compiler optimizes them away when consumed
in their most common forms—generators in loops, and async functions in `await`
expressions.

Structured concurrency (`TaskGroup`) and async cancellation are built into the
language. Cancellation travels through a dedicated channel handled by `cancel`
blocks in `try/catch/cancel/finally`, while `shielded` blocks ensure
asynchronous cleanup completes safely.

</details>

<details id="workers">
  <summary>Parallelism &amp; workers <span class="badge warning">In progress</span></summary>

Zena runs parallel CPU-bound work across OS threads using isolated WebAssembly
instances of the same compiled program (`zena:worker`).

- **`WorkerPool`**: Run sendable closures and top-level functions across a pool
  with `pool.run` and `pool.map`, copying captured values automatically.
- **Typed channels**: `spawn` starts long-lived workers exchanging `Sendable`
  values over `Sender<T>` and `Receiver<T>` with compiler-generated encoders
  and decoders, including moving channel ends between workers.
- **Structured lifecycle**: Workers are affine `resource class`es bound with
  `using`, inheriting `TaskGroup` cancellation, error propagation on `join()`,
  and optional `killAfter` timeouts.

Upcoming phases add typed remote worker object APIs, browser and Node.js host
support, and zero-copy sharing. See the [Workers guide](/guide/workers/).

</details>

<details id="ownership">
  <summary>Ownership & resource management <span class="badge warning">In progress</span></summary>

Zena provides both explicit and automatic resource management, for non-GC resources
like WASI file descriptors, WASI Component handles, linear-memory allocations, and
foreign pointers.

_Resource classes_ (`resource class {}`) participate in a static affine ownership system
(`Own<T>`, `Borrow<T>`). The compiler enforces strict move semantics, and borrows are
second-class and stack-bound - they cannot be stored in unmanaged references (no
complex lifetime annotations). `using` declarations provide opt-in lifecycle management
for non-affine types.

Owned resources and `using`-bound values have their `dispose()` method called exactly once upon exiting their enclosing lexical block, even across exceptions, early returns, or cancellation unwinds.

</details>

<details id="multi-value-returns">
  <summary>Multi-value returns</summary>

Zena supports multi-value returns without heap allocation. Functions can return multiple values as unboxed tuples `(T1, T2)` that are destructured at call sites.

Standard library APIs use multi-value returns to eliminate boxing overhead. For instance, `Map.get()` returns an inline `(found, value)` tuple and `Iterator.next()` returns `(hasValue, value)`. This provides presence and value retrieval in one
method call with no heap allocations.

The `??` operator works with `Option<>` and `Result<>` style inline tuples to
provide fallback for missing values.

</details>

<details id="simd">
  <summary>SIMD</summary>

Zena provides direct access to 128-bit SIMD vector instructions through the `v128`
primitive type and the `zena:simd` standard library. All 236 fixed-width SIMD
instructions map directly to WebAssembly SIMD bytecode, alongside zero-cost
vector types (`I8x16`, `I16x8`, `I32x4`, `I64x2`, `F32x4`, `F64x2`) with
elementwise operators.

Future additions include typed arrays and SIMD operations on them.

</details>

<details id="value-types">
  <summary>Value types &amp; zero-allocation optimizations</summary>

Records and tuples have value semantics and pass unboxed across `inline`
parameters, `let` bindings, and multi-value returns. In the ZIR optimizer,
scalar replacement of aggregates (SRoA) and argument explosion automatically
decompose short-lived records and structs into scalar locals and registers,
eliminating heap allocations without requiring manual annotations.

Planned work adds nominal unboxed value classes, flattened composite fields in
structs and arrays, and a Struct-of-Arrays (SoA) container for data-oriented
workloads.

</details>

<details id="wit-integration">
  <summary>First class WIT integration <span class="badge warning">In progress</span></summary>

The Zena compiler parses and resolves `.wit` packages directly, synthesizes
typed Zena bindings for world imports and exports, and emits WebAssembly P3
components without external code generators.

Synchronous and asynchronous functions, records, variants, flags, `result`
types, imported and exported resources, and `stream<T>` and `future<T>` handles
work end to end across WASI 0.3 and custom worlds, alongside dynamic host
extension loading via `zena:extensions`. Remaining work covers edge shapes such
as fixed-length lists and borrowed imported resources in exported signatures.

</details>

<details id="units-of-measure">
  <summary>Units of measure <span class="badge info">Planned</span></summary>

Zena plans to incorporate type-level units of measure and dimensional analysis
(such as `Meters`, `Seconds`, `Pixels`, or `Radians`). This allows calculations to
track physical and logical dimensions at compile time, catching dimensional mismatch
bugs before code ever runs.

Units are opaque types over primitives, so there's no runtime performance penalty.

</details>

<details id="contracts">
  <summary>Contracts &amp; formal verification <span class="badge warning">In progress</span></summary>

Zena combines runtime contracts, refinement types, always-on check-time flow
rules, and an integrated self-hosted SAT/SMT verifier:

- **Contracts (`requires`, `ensures`, `invariant`)**: Attach preconditions,
  postconditions (with `result` and `old()`), and loop invariants to functions,
  methods, constructors, closures, and loops. Unmarked clauses run in every
  build (throwing `ContractError`), `debug` clauses run in `zena test` and `-g`
  builds, and `spec` clauses are proved statically and never emitted.
- **Refinement &amp; template literal types**: `where` predicates and string
  pattern types constrain values with zero wrapper allocation. Literals and
  local flow rules verify at check time; unproved boundaries require an
  explicit guard (`is`), cast (`as`), or `spec assert`.
- **SMT verification &amp; proof caching**: `zena check --verify` and
  `zena build --verify` prove clauses across arithmetic, loops, fields, arrays,
  and calls, eliminate proved runtime checks from output binaries, support
  zero-runtime-error strict mode (`--verify=strict`), and record source-hashed
  proofs in `zena-proofs.json` for fast incremental and cross-package builds.

See the [Formal Verification guide](/guide/verification/) and
[Contracts guide](/guide/contracts/).

</details>

<details id="meta-programming">
  <summary>Compile-time meta-programming <span class="badge info">Planned</span></summary>

User-defined field decorators (`decorator` declarations) are implemented today,
replacing a class field with a compile-time accessor and storing per-field state
inline on the host Wasm struct with no wrapper allocation.

Beyond field decorators, Zena plans to introduce a hygienic, type-safe,
compile-time macro and meta-programming system. Macros will use decorator syntax
and run in separate, restricted Wasm containers for safety.

For a lighter-weight alternative to full macros, restricted, pure Zena `const`
evaluation will be available in a Dart-like `const` or Zig-like comptime
system.

</details>

<details id="declarative-syntaxes">
  <summary>Builder syntax &amp; declarative APIs</summary>

Zena supports type-checked tagged template literals for embedded languages like
HTML, SVG, CSS, and SQL, as well as first-class builder syntax
(`Builder.construct` and `Builder.entry`) for constructing nested objects,
style rules, and UI trees with comma-free properties, spreads, and typed
children.

</details>

## Project Status

Zena is under active development and not ready for any real use. Large parts of the
language and standard library are still being designed, and breaking changes
happen frequently.

<div class="status-grid">
  <div class="status-col">
    <h3>Tooling</h3>
    <table>
      <thead>
        <tr>
          <th>Area</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td>Self-hosted compiler</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>ZIR backend</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Serializable cached IR (.zir)</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Devirtualization, RTA, GVN, SRoA</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Reachability &amp; dead code removal</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Static verifier (SAT/SMT)</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Advanced optimizations</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Parallel compiler</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>Verify stdlib &amp; compiler</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>CLI</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Formatter</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Linter &amp; autofix</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Test runner</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Benchmark runner</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Compiler benchmarks</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Language benchmarks</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>API doc generator (zenadoc)</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Build runner (Zebra)</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Language server</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>IDE extensions</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Online playground</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>WASI support</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>WIT &amp; Component Model</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Packages</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Package manager &amp; registry</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Graphical runtime (zenafx)</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
      </tbody>
    </table>
  </div>
  <div class="status-col">
    <h3>Language</h3>
    <table>
      <thead>
        <tr>
          <th>Feature</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td>Functions, closures, multi-value returns</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Tail calls</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Records &amp; tuples</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Classes, interfaces &amp; mixins</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Operator overloading</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Enums and case classes</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Union, distinct, &amp; opaque types</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Monomorphized generics</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Exceptions</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Pattern matching</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>SIMD</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Generators &amp; async generators</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Async functions</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Async cancellation</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Structured concurrency</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Value types (records &amp; tuples)</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Refinement &amp; template literal types</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Builder syntax</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Contracts &amp; formal verification</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Workers &amp; worker pools</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Ownership, borrows, &amp; resources</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Decorators &amp; macros</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Value classes</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>Remote worker object APIs</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>F-bounded polymorphism</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>Variance annotations</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>Units of measure</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
        <tr>
          <td>Context parameters</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
      </tbody>
    </table>
  </div>
  <div class="status-col">
    <h3>Standard Library</h3>
    <table>
      <thead>
        <tr>
          <th>Library</th>
          <th>Status</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td>String, StringReader, StringBuilder</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Arrays, Maps, Sets</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Iterables</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Math: WebAssembly intrinsics</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Math: Trigonometry, etc</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>BigInt</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Decimal</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Regular expressions</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>JSON</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Encoding (hex, base32, base64)</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>CLI, args, path, &amp; glob</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Async: Futures, tasks, &amp; timers</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Signals</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Streams</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>File system</td>
          <td><span class="badge success">Complete</span></td>
        </tr>
        <tr>
          <td>Workers &amp; typed channels</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Crypto &amp; random</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>URL &amp; URLPattern</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>HTTP &amp; Fetch</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Date &amp; time</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>Web UI (templates &amp; elements)</td>
          <td><span class="badge warning">In progress</span></td>
        </tr>
        <tr>
          <td>JavaScript interop</td>
          <td><span class="badge info">Planned</span></td>
        </tr>
      </tbody>
    </table>
  </div>
</div>

::: note
"Complete" is relative to the very early stage of Zena's development.
Completed items have been implemented in their initial forms, but contain many
bugs and still need significantly more testing, documentation, benchmarking, and
optimization. All features, "completed" or not, may change based on feedback
and real-world usage.
:::

Zena's development is currently very informal: plans and bugs are tracked in
various documents in and out of the repo; code changes are committed directly
or via private branches; and there is a single human developer with no external
contributions. For Zena to be a reliable and truly open project, it will need to
graduate to a standard development process.

## AI usage

Zena is implemented almost entirely by generative AI, with human guidance,
oversight, and design. It is an active language project with real goals, meant
for real-world use rather than a one-off code dump.

Zena is also a test of how AI can help build complex, reliable software across
an entire language ecosystem.

Code review is currently uneven—some code is reviewed closely, some is not.
Because of this, the codebase contains rough implementations and many bugs.
The goal is to converge on syntax, semantics, and performance first, and
improve the implementation over time.

Documentation, especially the design docs, is also AI-generated and often
suffers from outdated references and verbose, flowery AI-speak.

Major cleanup is needed across the board.

See [Built with AI](/development/built-with-ai/).

  </div>
</div>
