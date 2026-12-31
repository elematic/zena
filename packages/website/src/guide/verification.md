---
title: 'Formal Verification'
description: 'Contracts, refinement types, check-time flow rules, SMT-backed proofs, check elimination, and proof caching in Zena.'
status: In progress
statusType: warning
---

::: warning In Progress Feature

Refinement types, contracts (`requires`, `ensures`, `invariant`, `debug`,
`spec`), check-time flow rules, the self-hosted SAT/SMT verifier
(`zena check --verify`, `zena build --verify`, `--verify=strict`), and
`zena-proofs.json` proof caching are implemented. Work is continuing on
broader SMT coverage, class invariants, and verifying the standard library and
compiler.

:::

Zena treats verification as a spectrum built on one syntax and one intermediate
representation. You can start with ordinary static types, add runtime contracts
and refinement types as needed, and opt into compile-time SMT proofs when you
want mathematical guarantees or zero-cost check elimination.

## Three layers of checking

Every fact about a value—such as "`index` is non-negative" or "`port` is
between 1 and 65535"—can be established in three ways:

1. **Checked at run time.** Unmarked contract clauses (`requires`, `ensures`,
   `invariant`) and explicit refinement casts (`n as Port`) check their
   condition when the program runs and throw `ContractError` on failure.
2. **Verified at check time by fixed rules.** Every `zena check` and
   `zena build` runs a small, predictable set of local flow rules (in the
   tradition of Wuffs). These rules run in linear time with no solver search,
   keep build times fast, and produce clear, local error messages.
3. **Proved by the SMT solver.** `zena check --verify` and
   `zena build --verify` translate a function's IR into logical formulas and
   ask Zena's self-hosted SAT/SMT solver (`zena-lang:sat`, `zena-lang:smt`,
   `zena-lang:verifier`) whether any input can violate a clause or cast. When a
   claim is proved, the compiler deletes the runtime check.

## Refinement types and template literal types

A **refinement type** attaches a `where` predicate to an existing type:

```zena
type NonNegative = i32 where (self >= 0);
type Positive = i32 where (self > 0);
type Port = i32 where (self > 0 && self < 65536);
type Range = {lo: i32, hi: i32} where (self.lo <= self.hi);

// Add `distinct` for a nominal domain barrier, or `opaque` to restrict casts
// to the declaring library:
distinct type UserId = i32 where (self > 0);
```

A value of type `Positive` is an `i32` with no wrapper allocation. Once a value
has a refinement type, the type checker carries that fact across calls, fields,
collections, and closures without re-checking it.

Plain `where` refinements are structural (`Positive` is assignable to
`NonNegative`). Adding `distinct` creates a nominal barrier so `UserId` cannot
be passed where another `i32` refinement is expected.

**Template literal types** constrain `String` values with the same zero-cost
erasure:

```zena
type Route = `${'GET' | 'POST'} /${String}`;

function handle(route: Route) { ... }
```

Template expressions and `+` synthesize template literal types automatically,
`is` and `as` check them at run time, and `startsWith`, `endsWith`, and
`contains` narrow into them.

## What is always verified at check time

Plain `zena check` and `zena build` never invoke the SMT solver unless a
function contains an uncached `spec` clause. Instead, Zena relies on a fixed
set of local flow rules that run on every compile:

- **Compile-time literals.** `let p: Port = 8080;` evaluates the `where`
  predicate at compile time and accepts valid literals with zero runtime check.
  `let bad: Port = 0;` is a compile error.
- **Guards and narrowing.** Branching on `if (x > 0)`, `if (n is Port)`, or an
  unmarked `requires (x > 0)` proves the predicate in the narrowed scope, so
  `x` satisfies `Positive` or `Port` without an `as` cast.
- **Local arithmetic and loop bounds.** Constant-bounded non-wrapping integer
  arithmetic, counted loop bounds, and simple string prefix/suffix summaries
  discharge obvious predicates automatically.
- **Explicit boundaries.** When the fixed rules cannot prove a refinement
  predicate, Zena never inserts a silent runtime check. The compiler reports an
  error, and you resolve it with a guard (`if (n is Port)`), an explicit
  checked cast (`n as Port`), or a solver-proved `spec assert`.

```zena
function parsePort(n: i32): inline Result<Port, String> {
  if (n is Port) {
    return ok(n); // proved Port; no cast and no throw
  }
  return err('port out of range');
}
```

## Contracts and `spec` clauses

Refinement types describe single values. [Contracts](/guide/contracts/)
describe relationships between parameters, mutable state before and after a
call, and loop progress:

```zena
import {div} from 'zena:math';

function binarySearch(items: FixedArray<i32>, target: i32): i32
  ensures (result >= -1 && result < items.length)
{
  var lo = 0;
  var hi = items.length;
  while (lo < hi)
    invariant (0 <= lo && lo <= hi)
    invariant (hi <= items.length)
  {
    let mid = lo + div(hi - lo, 2);
    let current = items[mid];
    if (current == target) {
      return mid;
    }
    if (current < target) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return -1;
}
```

Each clause has one of three modes:

- **Unmarked** (`requires`, `ensures`, `invariant`): checked at run time in
  every build, throwing `ContractError` on failure. If the verifier proves the
  clause, `zena build --verify` removes the runtime check.
- **`debug`** (`debug requires`, `debug ensures`, `debug invariant`): checked
  in `zena test` and `-g` / `--debug` builds, omitted from release builds.
- **`spec`** (`spec requires`, `spec ensures`, `spec invariant`): never emitted
  at run time. `spec` clauses are type-checked and purity-checked on every
  build, and must be proved statically (or matched in a proof cache).

## Proving with `zena check --verify` and `zena build --verify`

Running `zena check --verify` verifies a package from its public API using
Zena's self-hosted SMT verifier:

- **Counterexamples.** When a clause can fail, the verifier prints the exact
  file, line, and column along with concrete input values that break it, and
  exits non-zero.
- **Check elimination.** `zena build --verify` runs the verifier before code
  emission and strips runtime checks for proved clauses and refinement `as`
  casts, so verification makes output both safer and faster.
- **Strict mode (`--verify=strict`).** Under `--verify=strict` (or
  `"verify": "strict"` in `zena-package.json`), any unproved contract clause,
  explicit refinement `as` cast, or provable trap (raw array bounds, integer
  division by zero, or signed overflow) is a build failure—matching SPARK's
  Silver level of absence of runtime errors.
- **Coverage reports (`--report`).** Pass `--report` or `--report=json` to
  inspect safety obligations, prover breakdown, checks eliminated versus kept,
  and public API specification coverage.

The verifier models integer arithmetic, branches, loops (via invariants and
inferred counter bounds), callee contracts (and callee bodies when needed),
object and record fields, constructor facts, module variables, array lengths
and elements, and refinement predicates.

## Proof caching (`zena-proofs.json`)

SMT verification should not slow down every edit or force downstream consumers
to re-prove their dependencies.

When `zena check --verify` succeeds on a package with zero faults, it records
proved verdicts keyed by source and semantic hashes in `zena-proofs.json`
beside `zena-package.json`:

- **Fast incremental checks.** Unchanged functions match their recorded hash
  and skip the solver.
- **Modular across packages.** Only contracts cross a package boundary. A
  verified library ships its proof record so consumers rely on its contracts
  without re-verifying its implementation.
- **Full replay and fast iteration.** Pass `--replay` with `--verify` to ignore
  recorded proof files and re-run the solver on dependencies. During rapid
  local editing, pass `--trust-spec` to skip the solver on uncached `spec`
  clauses and print the skipped obligations.

## Next

- [Contracts](/guide/contracts/) — syntax and rules for `requires`, `ensures`, `old()`, and `invariant`
- [Correctness and Safety](/guide/correctness/) — how isolation, GC, sound types, and verification fit together
- [Contracts Reference](/reference/contracts/) — complete grammar, scoping, and override rules
