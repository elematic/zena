# Value Analysis

Status: **Both layers implemented.**
The specified flow rules live in
`packages/compiler/src/lib/checker/refinement-flow.zena` (backed by
`FlowPredicate` and `FlowMutation` nodes in `analysis/flow.zena`) and
accept proved base values at structural `where` refinement types without
`as`. The ZIR optimizing pass lives in
`packages/compiler/src/lib/codegen/ir/value-analysis.zena` and runs at
`-O1` and `-O2` to eliminate redundant run-time checks (and exposes its
query API to `packages/verifier`). This document describes both layers:
the small specified set of flow rules, the fuller optimizing pass over
ZIR, the abstract-domain choices behind it, and measurements from the
prototype and compiler pass.

For the overall verification architecture and shared terms, see
[checks-and-proofs.md](./checks-and-proofs.md). For prior art in other
languages, see
[verification-background.md](./verification-background.md).

## Overview

Take one method of the standard library's growable array:

```zena
push(value: T): void {
  if (this.#length == this.#buffer.length) {
    this.#grow();
  }
  this.#buffer[this.#length] = value;
  this.#length += 1;
}
```

Everyone who reads this class knows that `#length` is never negative.
Typing the private field makes that fact a refinement type:

```zena
type NonNegative = i32 where (self >= 0);

final class GrowableArray<T> {
  var #length: NonNegative = 0;

  length: NonNegative {
    get {
      return this.#length;
    }
  }
  …
}
```

Every reader of `xs.length` now has the fact for free, and the cost
moves to the four places that assign `#length`: the initializer, the
constructor, `push` and `pop`. What does `this.#length += 1` mean when
the right-hand side is a plain `i32`?

- **Rule A (earlier Zena):** An error until the programmer writes
  `as NonNegative`, repeating what the field's type already says.
- **Rule B (Ada):** Accepted silently, with a compiler-inserted
  run-time check. Rejected for Zena because it hides throws and
  arbitrary predicate execution at non-call sites and weakens type
  separation.
- **Rule C (Dafny, Liquid Haskell):** Accepted with no check, proved
  by an SMT solver on every build.
- **Specified flow rules + explicit `as` (Zena's rule):** A small,
  specified set of local flow rules checks the assignment. When the
  rules prove the predicate, the value is accepted with no cast and no
  run-time check. Otherwise the compiler reports an error, and the
  programmer adds a guard, adds a solver-proved `spec assert`, or
  writes an explicit `as` cast.

A trial on the real `GrowableArray` class (running the prototype over
the class with casts in place) showed:

- Value analysis proves the constructor's write (an array's length is
  non-negative) and `push`'s write (the element write on the line
  before succeeded, so `#length` is at most `i32.MAX - 1`, and
  `#length + 1` is at least 1 and does not wrap).
- Value analysis does not prove `pop`, which is right: `pop()` on an
  empty array produces `-1` and needs `requires (this.length > 0)`.
- No extra clause had to be added anywhere inside the class.

Typing the public `length` getter `NonNegative` stopped 38 places from
compiling across roughly 4,000 Zena files in the repository:

| Count | Kind                                                                                                                              |
| ----: | :-------------------------------------------------------------------------------------------------------------------------------- |
|    30 | `var i = xs.length;` followed by arithmetic on `i`                                                                                |
|     7 | A generic call such as `equal(xs.length, n)`, where `T` is inferred as `NonNegative` and the plain `i32` argument is then refused |
|     1 | An HTML template whose hole accepts an `i32` and not a `NonNegative`                                                              |

Widening unannotated `var` initialized from a structural refinement to
its base type (while tracking the initial fact with flow rules) fixes
the 30 ([refinement-types.md](./refinement-types.md)); inferring the
base type when generic arguments mix a refinement and its base fixes
the 7; allowing template holes to accept refinements fixes the 1.

## Two layers: specified flow rules versus the optimizing pass

Because flow-proved conversion affects whether a program compiles, the
rules that govern it become part of the language specification: a
program that compiles today must keep compiling tomorrow, so a
specified rule can be added and never weakened.

Freezing an entire ZIR-based abstract interpreter — including
Pentagons ordering, bitmask tricks, loop widening heuristics, alias
invalidation and the exact shape of lowered ZIR — into the language
specification would make the compiler brittle. Any lowering refactor
could break user code.

Zena therefore splits fixed-rule analysis into two layers:

- **Specified flow rules** (`checker/refinement-flow.zena`, accepting
  proved values at **structural** `where` refinement types without `as`,
  while keeping `distinct` and `opaque` barriers):
  - compile-time evaluation on literals (`5`, `'/usr/lib'`);
  - `is R` narrowing, branch and loop guards (`if`, `while`, `for`,
    `&&`, `||`, `match` guards, early exits via `return`/`throw`/`break`/`continue`),
    and De Morgan negation on false paths (keeping float NaN sound by
    never negating `<`/`<=`/`>`/`>=` on floats);
  - contract facts from unmarked and `spec` `requires`, `assert`, and
    loop `invariant` clauses (`debug` clauses are excluded), plus
    declared class invariants on `this` at method and accessor entry
    until a watched `#` field changes;
  - unannotated `var` initial-value and reassignment tracking, array
    and string `.length >= 0`, and checked array index bounds
    (`[0, i32.MAX - 1]` after `arr[i]` succeeds);
  - constant-bounded integer intervals, relational ordering
    propagation (`a < b`, `a <= b`, `a == b`), non-wrapping arithmetic
    (`+`, `-`, `*`, unary `-`, `&`, `+=`, `-=`), and counted `for`,
    `while`, and `for-in` range loop bounds when the step cannot wrap;
  - pure-call congruence (`if (p.startsWith('/'))`, `if (!s.isEmpty)`)
    on immutable bindings, unmodified local `var`s, and `this.#` fields
    before any mutating write or non-readonly call;
  - simple string prefix, suffix, and minimum UTF-8/UTF-16 length
    tracking across literals, `+` concatenation, and template literals
    (orthogonal to template literal types in
    [template-literal-types.md](./template-literal-types.md)); and
  - solver-proved `spec assert` facts, bridging fixed rules to the
    SMT solver for arithmetic outside the rules (such as a midpoint
    `lo + div(hi - lo, 2)`).
    Facts about a mutable `var`, a closure-captured `var`, a module-level
    `var`, or a mutable `#` field are invalidated on reassignment,
    mutating calls, loop back-edges unless preserved, or closure
    mutation, matching `#keepsRefinement`.
- **Full value analysis** (the check-eliminating optimizer on open
  ZIR): richer analyses such as Pentagons ordering, transitive chains,
  bitmask ranges, getter propagation and cross-function read/write
  summaries. Full value analysis removes redundant `requires` checks,
  explicit `as` checks and library guards, and feeds facts to the
  solver. Because it never changes which programs compile, it can
  evolve freely, as Go's `prove` pass does ([prove.go][go-prove]).

### Staging the work

1. **Built:** Full value analysis as a check-eliminating optimizer on
   ZIR (`codegen/ir/value-analysis.zena`), removing proved `requires`
   checks, explicit `as` checks and array guards.
2. **Built:** The specified flow rules (`checker/refinement-flow.zena`)
   that accept proved base values at structural `where` refinement
   types without `as`, removing boilerplate casts such as
   `this.#length = (this.#length + 1) as NonNegative` without
   introducing hidden checks.

## Classes of proof

Obligations differ in what it takes to settle them:

1. **Facts along control flow.** "After `if (n == 0) return`, `n` is
   not 0." One pass over the function with fixed rules.
2. **Arithmetic without loops or objects.** "If `lo <= hi` then
   `lo + (hi - lo) / 2 <= hi`." A solver usually answers at once and
   occasionally does not.
3. **Everything else.** What a loop computes, what an object's fields
   hold after a call, what is true of every element of an array.

An obligation also has a **footprint**: how much of the program a
proof reads:

1. The function, and the signatures and contracts of what it calls.
2. Other function bodies in the same package.
3. The whole program, for example the set of classes that implement an
   interface.

The verifier tries the smallest footprint first and records which
bodies each proof read. In `packages/smt` it proves 52 of the
package's 179 clauses and casts: 38 need only the function and
signatures, and 14 read other bodies (50 of the 52 are obligations at
calls, which is the count used in [Measurement](#measurement)).

A statement in the source moves a proof inward on both scales. "The
length is never negative" as something to discover needs every method
of the class. As the type of the field, it becomes one small
obligation at each assignment, each in class 1 with footprint 1.

## What value analysis can track

Interval analysis is often described with integers, and the scheme is
general. The pass keeps a small summary for each value, updates it at
each instruction, and refines it on each side of a branch.

| Kind of value                  | Summary                                 |
| :----------------------------- | :-------------------------------------- |
| Integers and floats            | A range                                 |
| Booleans                       | Known true, known false, or either      |
| References                     | Null, not null, or either               |
| Objects                        | The set of classes the object can have  |
| Enums and sealed classes       | The cases that remain                   |
| Arrays and strings             | A range for the length                  |
| Any value of a refinement type | "Has passed the check of type `R`"      |
| A call that changes nothing    | "The same call gave this result before" |

Null and class narrowing are already in the checker. The last two rows
handle predicates the pass cannot compute with: it cannot derive
`isPrime(n)` from arithmetic, yet it can carry "`isPrime(n)` was
tested and returned true" from the test to a use.

Summaries of one value cannot express `i < xs.length`. That needs a
**relational domain**, on a ladder of precision and cost:

- **Pentagons**: a range for each value, plus ordering facts `x < y`
  and `x <= y`. Built for array bounds in Clousot, and nearly as cheap
  as ranges ([Logozzo and Fähndrich][pentagons]).
- **Difference bounds and octagons**: `±x ± y <= c` ([Miné][octagon]).
- **Polyhedra**: arbitrary linear inequalities.

Wuffs, Go and the Index Checker work at the Pentagons level, and so
does Zena's pass.

Modern numerical abstract-interpretation libraries such as ELINA
([Singh, Püschel and Vechev][elina]) make octagons and polyhedra scale
far better than in 2008 by combining dynamic variable partitioning with
native SIMD matrix kernels. Zena still stops below octagons and
polyhedra for three reasons:

- **The SMT verifier handles multi-variable arithmetic.** Libraries like
  ELINA run standalone and have to recover relational invariants without
  a solver. Zena already has `packages/smt` (`zena check --verify`) for
  obligations such as `lo + div(hi - lo, 2) <= hi` and `sum == i`.
- **Non-numeric facts and missing contracts are the real bottleneck.**
  In the measurements below on `packages/smt`, zero of the 16
  solver-proved obligations missed by value analysis required octagons
  or polyhedra: 7 needed predicate unfolding, 5 read a property of a
  call's result, and 4 relied on argument symmetry. Across the three
  measured packages, 385 of 464 obligations were left open because
  callees lacked `ensures` clauses or fields lacked invariants.
- **Compiler runtime fit.** Zena's compiler is self-hosted in WasmGC,
  where native AVX2 dense matrix kernels are unavailable and
  value analysis already accounts for about 9% of an `-O2` self-compile.

Machine integers wrap: adding 1 to `i32.MAX` produces `i32.MIN`. So
"`i` starts at 0 and is only incremented" does not prove `i >= 0`
unless an upper bound keeps `i` from wrapping — which a loop test such
as `i < n` provides.

### Post-Pentagons refinements for the optimizer

Several post-2008 techniques fit Zena's ZIR optimizing pass well, while
staying strictly out of the specified flow rules so the language spec
remains small and predictable. Making the optimizer stronger removes
run-time checks on explicit `as` casts and guards without adding
complex numerical rules to the type system:

- **Known-bits reduced product (`tnum` + intervals).** Pairing each
  integer interval with two `i64` bitmasks `(mustBe0, mustBe1)` and
  reducing the pair together — as in LLVM's `KnownBits` and the Linux
  eBPF verifier ([Vishwanathan et al.][tnum]) — sharpens bitwise `&`,
  `|`, `^`, shifts, alignment checks, and sign or zero extension at low
  cost.
- **Wrapped intervals.** Representing integer bounds as circular arcs on
  the `2^w` modular ring ([Navas et al.][wrapped-intervals]) handles
  wrapping `add`/`sub` and signed or unsigned comparisons uniformly
  (including `x != 0` as `[1, -1]`) without widening immediately to the
  full integer range at wrap boundaries.
- **Sparse constant-offset difference bounds (`x - y <= c`).**
  Generalizing the pass's `x < y` and `x <= y` edges to sparse weighted
  edges `lower - upper <= c` covers multi-step offsets such as
  `buf[i + 2]` and `a.length == b.length + 1` without allocating dense
  `O(n^2)` matrices.
- **Live-set partitioning and flat fact storage.** Pruning per-edge
  `Facts` maps to values live across each block (the SSA equivalent of
  dynamic partitioning) and storing small maps in flat arrays cuts
  edge-copying overhead without changing the abstract domain.

### Facts that are not about numbers

A refinement type's condition can be about any immutable value:

```zena
type AbsolutePath = String where (self.startsWith('/'));
```

Rules handle such types at three levels:

1. **The condition as a test that was passed.** The pass does not look
   inside `startsWith`. After `if (p is AbsolutePath)`, or after
   `if (p.startsWith('/'))` by pure-call congruence, `p` satisfies
   `AbsolutePath`. This works for every predicate on immutable values,
   and the prototype has it.
2. **The condition computed on a constant.** Evaluating pure calls at
   compile time lets `'/usr/lib'` pass and `'usr/lib'` fail
   ([refinement-types.md](./refinement-types.md), "The literal
   evaluator").
3. **A summary made for the kind of value.** For strings, known
   summaries are constants, known prefixes or suffixes, minimum
   length, character sets and regular expressions
   ([Costantini, Ferrara and Cortesi][string-domains]). Tracking
   constant prefixes, suffixes and minimum length across concatenation
   and template literals — or adopting full TypeScript-style template
   literal types such as `` `/${String}` ``
   ([template-literal-types.md](./template-literal-types.md),
   [Template literal types][ts-template]) paired with a narrowing bridge
   for `startsWith`/`endsWith` — handles `'/' + name` and
   `` `/${dir}/${file}` `` with no cast and no solver.

Where no summary reaches, the fact comes from a signature:
`join(base: AbsolutePath, part: String): AbsolutePath` carries
`AbsolutePath` through ordinary type checking, so callers need no
string rules at all. The Checker Framework demonstrates the same
approach for regexes, constant values and tainting without a solver
([Regex Checker][cf-regex], [Constant Value Checker][cf-constant],
[Tainting Checker][cf-tainting]).

## Rules and measurements

The compiler pass (`packages/compiler/src/lib/codegen/ir/value-analysis.zena`)
grew out of an earlier verifier prototype (`RangeAnalysis`), extending
it with `||` range and order joining, fine-grained read/write effect
summaries (`FunctionEffects`), packed-field (`i8`/`i16`) safety, and
ZIR branch and constant folding (`runValueAnalysis`). The package-level
solver comparison below comes from the prototype run; the self-compile
and guard measurements reflect the compiler pass.

### Rules

1. **Ranges along control flow.** Constants, array lengths and
   refinement predicates seed ranges. Operations propagate ranges or
   widen to the full type range when wrapping is possible. Branches
   narrow ranges; merges join them; growing loop bounds widen to the
   type's limit. Past an array access, the index is known in bounds.
2. **Pure-call congruence.** After `if (isSmall(n))`, a required
   `isSmall(n)` reuses the same result when `isSmall` changes nothing
   and nothing it reads was written in between (the same rule as the
   Checker Framework's `@Pure`, [manual][cf-purity]). Interprocedural
   `FunctionEffects` summaries track per-field, array, global, and
   linear-memory reads and writes over returning CFG blocks, so a write
   to an unrelated field preserves cached calls.
3. **Short-circuiting tests and disjunction joins.** For
   `if (a != null && isSmall(n))`, the combined boolean can be true
   only on the path where both tests passed, so inside the `if` the
   pass keeps both facts (`||` is the mirror image, matching TypeScript
   narrowing ([Narrowing][ts-narrowing])). When several incoming edges
   remain feasible — such as `i == 1 || i == 5` or `a < b || a == b` —
   the pass joins the narrowed ranges and orderings across those edges
   (`i in [1, 5]`, `a <= b`).
4. **Pentagons ordering (`a <= b`, `a < b`).** Learned from branch
   tests (`while (i < n)`), propagated through 1- and 2-hop
   transitivity, preserved across constant offsets when no wrapping
   occurs (`i + 1 <= n`), and kept across loop headers when every
   incoming edge satisfies the order and the other operand is
   loop-invariant.

Two additional readings in the prototype:

- **Every read of one array's length is one value**, since array
  lengths never change.
- **Within a package, a getter that only returns a field reads as that
  field** (`xs.length` as `#length`, forgotten on writes to `#length`).
  Across package boundaries, only contracts cross: external callers
  rely on `readonly` getters plus `ensures` clauses on mutators
  ([checks-and-proofs.md](./checks-and-proofs.md#packages)).

### Measurement

All counts are on existing code with no clauses or refinement types
added for the pass. "Solver proves" is what `zena check --verify`
proves.

Obligations at calls (`requires` clauses of callees):

| Package             | Obligations | Solver proves | Value analysis |
| :------------------ | ----------: | ------------: | -------------: |
| `packages/sat`      |          20 |            12 |              6 |
| `packages/smt`      |         173 |            50 |             34 |
| `packages/verifier` |         271 |            17 |             16 |

On the verifier's own test programs:

| Kind              | Checks | Solver proves | Value analysis |
| :---------------- | -----: | ------------: | -------------: |
| `ensures`         |    389 |           270 |             87 |
| Loop invariants   |     24 |            18 |              7 |
| `requires`, calls |    213 |           159 |             85 |
| Casts             |     12 |             7 |              3 |

Bounds and entry guards (where no solver comparison exists):

| Code                            | Array accesses shown in bounds | Entry guards shown never to throw, at calls |
| :------------------------------ | -----------------------------: | ------------------------------------------: |
| `packages/sat`                  |                      20 of 403 |                                     0 of 13 |
| `packages/smt`                  |                      23 of 105 |                                   18 of 165 |
| `packages/verifier`             |                      17 of 397 |                                   86 of 445 |
| The standard library it reaches |                   450 of 9,811 |                                             |

Pass time alone (without the compile that produces ZIR):

| Code                | Lines  | Functions | Value analysis |
| :------------------ | :----- | --------: | -------------: |
| `packages/sat`      | 2,805  |       128 |          87 ms |
| `packages/smt`      | 3,688  |       227 |         249 ms |
| `packages/verifier` | 11,933 |       474 |         910 ms |

Compiling `packages/verifier` (including the compiler it imports)
takes about 18 seconds, so the unoptimized prototype adds about 5%.

### Findings

- **Soundness check:** Value analysis never proved an obligation for
  which the solver found a counterexample.
- **Ranges alone do little on real code:** With rule 1 alone, the pass
  settled only 4 of the 50 solver-proved call obligations in
  `packages/smt`. Real clauses are predicate calls (`isBoolean(t)`,
  `#sameWidth(a, b)`, `!this.has(key)`), which rules 2 and 3 settle
  under the "test, then call" pattern.
- **Ordering settles counting loops:** All 7 loop invariants settled
  are counter bounds; the remaining 11 describe what the loop computes
  (`sum == i`, `q * b + rest == a`), which belong to the solver.
- **Counted loops over `GrowableArray` never trip the index guard:**
  All 104 proved guards are `xs[i]` in counted loops (including
  `b[index]` after `if (a.length != b.length) return false;`).
- **Missing mutable class invariants explain raw array accesses:**
  `GrowableArray` has 0 of 8 raw `this.#buffer[i]` accesses proved
  because `0 <= this.#length && this.#length <= this.#buffer.length`
  is not yet declared
  ([class-invariants.md](./class-invariants.md)).
- **Most obligations are proved by nobody** (385 of 464 across the
  three packages) because values arrive from functions without
  `ensures` and fields without types or invariants. Statements in the
  source — especially in the standard library — fix this, not a
  stronger solver.

The 16 obligations in `packages/smt` proved by the solver and missed
by the prototype split into: 7 testing `isConstant(t)` when the clause
wrote `kind(t) == TermKind.Constant`; 5 reading a property of a call's
returned object; and 4 testing `#sameWidth(a, b)` when the clause
required `#sameWidth(b, a)`.

### Rules still to add

- **Mutable class invariants over `#`-private fields**, such as
  `0 <= this.#length && this.#length <= this.#buffer.length`
  ([class-invariants.md](./class-invariants.md)).
- **Properties of a call's result:** e.g. `sort(t).isBitVector` tested
  and then required.
- **Post-Pentagons optimizer refinements** listed above (known-bits
  reduced product, wrapped intervals, sparse `x - y <= c` bounds, and
  live-set / flat `Facts` storage).

## Guards and the conditions they meet

For a runnable `spec requires (C)` in the supported set
(comparisons, `&&`/`||`, `!= null`, `x is R`, pure predicate calls),
writing `if (C) { f(…); }` is guaranteed to satisfy the clause by
rules alone when:

- nothing `C` reads has changed between the test and the call;
- any call in `C` is pure / `readonly` and none of its read state was
  written in between; and
- `C` matches after substituting the call's arguments.

Narrower guards are handled by comparing summaries rather than
matching syntax (as Go's `prove` pass and [Bodík, Gupta and
Sarkar][abcd] do). Ten guards in
`packages/verifier/test-files/guards.zena`:

| The guard                                       | What is required          | Value analysis proves it |
| :---------------------------------------------- | :------------------------ | :----------------------- |
| `i >= 0 && i < 10`                              | `i >= 0 && i < 100`       | Yes                      |
| `i == 3`                                        | `i >= 0 && i < 100`       | Yes                      |
| `i == 1 \|\| i == 5`                            | `i >= 0 && i < 100`       | Yes                      |
| `i < n`                                         | `i <= n`                  | Yes                      |
| `i < n && n <= m`                               | `i < m`                   | Yes                      |
| `n > 0 && i < n - 1`                            | `i < n`                   | Yes                      |
| `n is Port`, where a `Port` is 1 to 65535       | `n > 0`                   | Yes                      |
| `i >= 0 && i < count && count <= values.length` | `values[i]` is in bounds  | Yes                      |
| `(i & 15) == i`                                 | `i >= 0 && i < 100`       | Yes                      |
| `isTiny(n)`, which is `n < 5`                   | `isSmall(n)`, as `n < 10` | No (outside fixed rules) |

Row 6 requires `n > 0` because machine integers wrap: without `n > 0`,
`n - 1` can underflow, so `i < n - 1` does not imply `i < n`.
Multi-variable arithmetic such as `lo + div(hi - lo, 2)` and products
stay outside fixed rules and are bridged via `spec assert`.

## Measured costs

| What                                                              | Time or count                                            |
| :---------------------------------------------------------------- | :------------------------------------------------------- |
| Checking one 892-line file                                        | about 0.2 s                                              |
| Checking, reachability and lowering of the same file              | about 0.5 s                                              |
| Compile of `packages/smt` for the pass, and the pass              | 2.0 s, of which 0.25 s                                   |
| The same with the solver                                          | 5.9 s                                                    |
| Compile of the verifier package for the pass, and the pass        | 19 s, of which 0.9 s                                     |
| The same with the solver                                          | 50 s                                                     |
| Solver-proved call obligations the pass settles, three packages   | 56 of 79                                                 |
| Call obligations nobody proves, in the three packages             | 385 of 464                                               |
| Index-operator guards shown never to throw, at calls              | 104 of 623                                               |
| Raw array accesses shown in bounds, three packages                | 60 of 905                                                |
| Places that stop compiling when one getter gets a refinement type | 38 in about 4,000 files                                  |
| Self-compile `-O2` (`packages/compiler/src/cli/main.zena`)        | 28.5 s, of which 2.5 s (162 branches/comparisons folded) |
| Self-compile `-O1` (`packages/compiler/src/cli/main.zena`)        | 16.9 s, of which 2.4 s (60 branches/comparisons folded)  |

Value analysis adds 5–12% to compile time (before optimization), while
the SMT solver more than doubles compile time. The main latency
question to watch is the editor/LSP if lowering runs on each edit.

[abcd]: https://doi.org/10.1145/349299.349342
[cf-constant]: https://checkerframework.org/manual/#constant-value-checker
[cf-purity]: https://checkerframework.org/manual/#type-refinement-purity
[cf-regex]: https://checkerframework.org/manual/#regex-checker
[cf-tainting]: https://checkerframework.org/manual/#tainting-checker
[elina]: https://doi.org/10.1145/3009837.3009885
[go-prove]: https://github.com/golang/go/blob/release-branch.go1.26/src/cmd/compile/internal/ssa/prove.go
[octagon]: https://hal.science/hal-00136639
[pentagons]: https://www.microsoft.com/en-us/research/wp-content/uploads/2008/03/sac08-.pdf
[string-domains]: https://doi.org/10.1002/spe.2218
[tnum]: https://doi.org/10.1109/CGO53902.2022.9741267
[ts-narrowing]: https://www.typescriptlang.org/docs/handbook/2/narrowing.html
[ts-template]: https://www.typescriptlang.org/docs/handbook/2/template-literal-types.html
[wrapped-intervals]: https://doi.org/10.1007/978-3-642-35182-2_9
