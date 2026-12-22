# Checks, Analysis and Proof

Status: **Architecture hub (proposals in progress).** This document is
the top-level map of Zena's verification architecture: how run-time
checks, fixed-rule analysis and an SMT solver fit together across one
syntax and one intermediate representation, how packages choose their
own level of verification without slowing down or breaking other
packages, and how the compiler's passes are arranged.

## Document map

Each topic has one authoritative design document:

| Document                                                   | What it owns                                                                         |
| :--------------------------------------------------------- | :----------------------------------------------------------------------------------- |
| [checks-and-proofs.md](./checks-and-proofs.md) (this file) | Architecture overview, shared terms, verification ramp, CLI commands, decisions      |
| [contracts.md](./contracts.md)                             | `requires`, `ensures`, `invariant`, `old`, expected failures versus preconditions    |
| [refinement-types.md](./refinement-types.md)               | `where` types, structural refinements versus `distinct` domains, `var` widening      |
| [template-literal-types.md](./template-literal-types.md)   | Template literal types, sound run-time matching, string narrowing bridge             |
| [value-analysis.md](./value-analysis.md)                   | Specified flow rules, optimizing value analysis pass, prototype rules & measurements |
| [class-invariants.md](./class-invariants.md)               | Constructor facts, immutable invariants, mutable `#`-private invariants              |
| [pure-functions.md](./pure-functions.md)                   | Purity inference and cross-package `readonly` declarations                           |
| [verifier.md](./verifier.md)                               | SMT verification conditions, obligations, assumptions, `spec assert`, caching        |
| [library-proofs.md](./library-proofs.md)                   | Open-world library verification, source-hashed published proof records               |
| [open-zir.md](./open-zir.md)                               | Open ZIR instruction set, concretization pass, pre-reachability lowering roadmap     |
| [ir.md](./ir.md) & [template-zir.md](./template-zir.md)    | ZIR representation, lowering pipeline, optimization, post-optimize layout            |
| [verification-background.md](./verification-background.md) | Survey of other languages (Ada/SPARK, Wuffs, Dafny, Flux, Go, Rust) and reading list |

## Three ways to know a fact

There are three ways for a fact such as "`#length` is never negative"
to become something Zena knows:

1. **Check it when the program runs.** `requires (n > 0)` or
   `x as NonNegative` evaluates a condition at run time and throws
   `ContractError` when it fails. Needs nothing beyond the condition,
   never blocks a build, and finds faults only on inputs actually run.
2. **Decide it in the compiler by fixed rules.** Local, predictable,
   explainable rules follow control flow with no search, finishing in
   compile-time budgets. Type checking, null narrowing, definite
   initialization, Zena's specified flow rules and value analysis sit
   here ([value-analysis.md](./value-analysis.md)).
3. **Prove it with an SMT solver.** A verifier turns a function into a
   logical formula and searches for an input that breaks a claim. No
   counterexample proves the claim for all inputs. Solvers prove far
   more than fixed rules (multi-variable arithmetic, loop results),
   cost more time, and can be unstable under unrelated edits
   ([Zhou et al.][mariposa], [Barnett et al.][specsharp]).

Three principles connect the three tiers:

- **A proof removes a check.** Proving an unmarked `requires` or an
  explicit `as` lets the compiler delete the run-time check without
  changing behaviour ([Flanagan][hybrid]).
- **Small fixed rules stay predictable.** Keeping the compilation-affecting
  flow rules small and source-level keeps builds fast and errors
  explainable, while a fuller optimizing pass deletes extra checks
  without changing which programs compile.
- **A slow proof becomes a fast check.** Discovering loop invariants
  or intermediate facts is hard; checking them once written into the
  source as clauses is fast.

## The goal and its costs

Every safety feature is judged on three costs:

- **Build time.** Checks that run on every build must be fast and
  predictable.
- **Annotation burden.** Obvious facts ("a length is not negative")
  should not require boilerplate at every use.
- **Explainability.** Errors must arrive while working on the code,
  name one place and say what is missing. Industry studies at Google
  and Facebook show developers fix findings delivered in their edit
  loop and ignore late or unexplained reports
  ([Sadowski et al.][google-analysis],
  [Distefano et al.][fb-analysis], [Johnson et al.][why-not]).

SPARK's adoption levels ([SPARK adoption guidance][spark-levels]) give
a useful map for Zena:

| Level    | What is shown                                           | Zena's primary mechanism            |
| :------- | :------------------------------------------------------ | :---------------------------------- |
| Stone    | Valid, checkable code                                   | Type checker                        |
| Bronze   | Definite initialization, move and `await` safety        | Type checker + open-ZIR flow checks |
| Silver   | No run-time errors (bounds, overflow, contracts, casts) | Value analysis + `--verify=strict`  |
| Gold     | Key functional properties ("the result is sorted")      | `spec` clauses + SMT solver         |
| Platinum | Full functional specification                           | Proof-only lemmas + SMT solver      |

## Shared terms

Defined here once for all verification documents:

- **Fact.** Something true of a value at a program point on every run
  that reaches it.
- **Sound / Complete / Decidable / Predictable.** Sound: everything
  reported true holds on every run (required for every pass the
  compiler acts on). Complete: proves every true fact (impossible in
  general). Decidable: terminates with an answer in finite time.
  Predictable: both answer and runtime can be anticipated from local
  code.
- **Trap** and **throw.** A WebAssembly trap ends the program and
  cannot be caught (e.g., raw Wasm array out of bounds). A throw
  raises an `Error` that `catch` can handle (e.g., `ContractError`).
- **Narrowing (flow typing).** Refining a variable's known type inside
  a branch (`if (x != null)`), done in the checker via `flow.zena`.
- **Abstract interpretation / Value analysis.** Computing sound value
  summaries (ranges, Pentagons `x < y`, known predicates) over control
  flow with fixed rules and widening at loops
  ([Cousot and Cousot][cousot77], [value-analysis.md](./value-analysis.md)).
- **SMT solver / Counterexample.** Automated search over boolean,
  bit-vector and array formulas (`packages/sat`, `packages/smt`); a
  satisfying assignment is a counterexample that breaks a claim
  ([De Moura and Bjørner][smt-cacm]).
- **Modular verification.** Verifying a function against the declared
  contracts of callees (never dependency bodies), following
  [Hoare][hoare69] and [Meyer][meyer92].
- **Contract / Clause / Marker.** `requires`, `ensures`, `invariant`,
  `old(e)` ([contracts.md](./contracts.md)). Markers: unmarked (run in
  every build), `debug` (run in test/debug builds), `static` (never
  run; proof required).
- **Refinement type.** `type NonNegative = i32 where (self >= 0)`
  ([refinement-types.md](./refinement-types.md)). Plain refinements
  are structural constraints; `distinct type` adds a nominal barrier.
- **Open ZIR** and **concrete ZIR.** Open ZIR
  ([library-proofs.md](./library-proofs.md)) is lowered per function
  before reachability with open-world operations and open type
  parameters. Concrete ZIR is specialized after reachability for one
  program. (**Template ZIR** refers specifically to generic-body
  copying in [template-zir.md](./template-zir.md).)

## The five-level verification ramp

Zena provides five levels of assurance over one syntax and one IR,
with no strict/non-strict language dialect split between packages:

1. **Plain Zena.** Ordinary static types and null narrowing. Fast
   builds; the solver never runs.
2. **Unmarked contracts and refinement types.** Add `requires`,
   `ensures`, `invariant` and `where` types. Builds stay fast and
   never invoke the solver. Run-time checks remain explicit in the
   source, and value analysis removes checks it proves for free.
3. **Best-effort solver verification (`--verify`).** Run
   `zena check --verify` in CI or `zena build --verify` for release
   builds. The solver checks unmarked and `debug` clauses and `as`
   casts, reports provably failing calls at compile time, and removes
   additional checks. Unproved checks remain as run-time checks.
4. **Zero-runtime-error verification (`--verify=strict`, SPARK
   Silver).** A package that wants the toolchain to prove away every
   run-time contract and bounds failure enables `--verify=strict` (or
   a manifest verification policy). Language semantics stay identical
   — `arr[i]` and `arr.pop()` behave the same for every consumer —
   while the verification gate fails if any unmarked `requires` call,
   explicit `as` cast, or trap (raw array bounds, division by zero) in
   that package remains unproved. Untrusted input boundaries validate
   with non-throwing `is` tests and return `Option` or `Result`:

   ```zena
   function parsePort(n: i32): inline Result<Port, ParseError> {
     if (n is Port) {
       return ok(n); // proved Port, zero throws, zero `as` casts
     }
     return err(new ParseError('port out of range'));
   }
   ```

5. **Solver-enforced functional correctness (`static`, SPARK Gold).**
   Add `spec` clauses, `spec assert` and lemmas where key
   properties must never regress. Proofs are cached locally and
   shipped in package proof records so downstream consumers do not pay
   to re-prove them.

## How the mechanisms fit together

### Expected failures, preconditions and refinement types

Each mechanism has one clear role:

| Situation                       | Mechanism                                                     | Run-time check / error                                   |
| :------------------------------ | :------------------------------------------------------------ | :------------------------------------------------------- |
| Expected, recoverable failure   | `inline (true, T) \| (false, _)`, `Option<T>`, `Result<T, E>` | None (handled via return type)                           |
| Caller precondition (bug)       | Unmarked `requires` (default for public APIs)                 | Checked in callee (`ContractError`); elided when proved  |
| Validated value travelling wide | Refinement type (`type R = T where (P)` / `distinct type`)    | Explicit `as` cast unless proved by specified flow rules |
| Mandatory proof / spec property | `spec` clause (`requires`, `ensures`, `invariant`, `assert`)  | Never run; proved by rules or SMT solver                 |

- **No silent refinement checks:** Base values are accepted at
  refinement types without `as` only when the small specified set of
  local flow rules proves the predicate
  ([value-analysis.md](./value-analysis.md)). Otherwise the compiler
  reports an error, resolved by a guard, a solver-proved
  `spec assert`, or an explicit `as` cast.
- **Structural `where` versus `distinct` domains:** Plain `where`
  refinements are structural (`Positive` passes to `NonNegative`;
  `PositiveEven` passes to both `Positive` and `Even`). Domain
  barriers use `distinct type` (`distinct type Port = i32 where (...)`
  cannot silently cross to `distinct type UserId = i32 where (...)`).
  Unannotated `var` initialized from a structural refinement widens
  its assignable type to the base while flow rules track the initial
  fact (`let` and `distinct` stay narrowed).
- **Bridge from solver back to flow rules:** A solver-proved
  `spec assert` supplies its condition as a fact to the specified
  flow rules below it, letting complex arithmetic satisfy refinement
  types without an `as` cast.

### Claims by place

| Kind of claim                                   | Fixed rules prove it     | Fixed rules do not                                                                                |
| :---------------------------------------------- | :----------------------- | :------------------------------------------------------------------------------------------------ |
| A plain value where a refinement type is wanted | Accepted, with no check  | Compile error; resolve with a guard, a `spec assert` or an explicit `as` cast                     |
| An explicit `as` cast to a refinement type      | Its check can be removed | Run-time check stays (rejected only under `--verify=strict`)                                      |
| An unmarked or `debug` clause                   | Its check can be removed | Run-time check stays (rejected only under `--verify=strict`, or if solver finds a counterexample) |
| A `spec` clause (including `spec assert`)       | Accepted                 | Solver must prove it (or match a cached/recorded proof); otherwise build fails                    |

## Commands

Two commands and three flags cover checking, building, verification
and rapid iteration over one pipeline and one cache (`zena verify`
becomes `zena check --verify`):

|                          | `zena check`                                 | `zena check --verify`          | `zena build`                                 | `zena build --verify`        | `... --trust-spec`                |
| :----------------------- | :------------------------------------------- | :----------------------------- | :------------------------------------------- | :--------------------------- | :-------------------------------- |
| What is compiled         | One package, from its public API             | The same                       | One program, from its entry                  | The same                     | Same as the base command          |
| Code no program reaches  | Included, generics at stand-in types         | Included                       | Left out                                     | Left out                     | Same as the base command          |
| Types and value analysis | Yes                                          | Yes                            | Yes                                          | Yes                          | Yes                               |
| What the solver is asked | `spec` clauses with no cached/recorded proof | Every clause and cast          | `spec` clauses with no cached/recorded proof | Every clause the program has | Nothing (prints unproved `spec`s) |
| What comes out           | Errors                                       | Errors, a report, proof record | A module                                     | A module with fewer checks   | Fast errors or module             |
| Fails when               | A build of this code would fail              | Also when a clause is broken   | A `spec` clause is not proved                | Also when a clause is broken | Type or flow-rule errors only     |

- **`--verify=strict`** (flag or manifest policy) tightens `--verify`
  into the Silver zero-runtime-error gate.
- **`--verify --replay`** ignores shipped dependency proof records and
  re-runs the solver on them to confirm.
- **`--trust-spec`** skips the solver on uncached
  `spec` clauses during local edit loops (like Dafny's
  `--no-verify` [Dafny reference][dafny-build]) and prints skipped
  obligations.
- Verification is never tied to `-O` optimization levels
  ([GCC manual][gcc-maybe-uninit]).

## Packages

Only contracts cross a package boundary
([verifier.md](./verifier.md)). A heavily verified library proves its
own `ensures`, field types, class invariants and internal casts during
its own development and CI; consumers pay nothing to re-verify library
bodies.

- **Public preconditions default to unmarked `requires`**, costing
  unverified consumers zero casts and zero solver runs. Public
  `spec requires` is reserved for expensive or unrunnable
  conditions; for runnable ones in the supported set, writing `if (C)`
  always satisfies the clause without the solver
  ([value-analysis.md](./value-analysis.md#guards-and-the-conditions-they-meet)).
- **Cross-package purity requires `readonly` in signatures:** Purity
  inference stays within one package; functions called from another
  package's `spec` clauses declare `readonly`
  ([pure-functions.md](./pure-functions.md)).
- **Local cache versus published proof records:** The local compile
  cache keys verdicts on ZIR, read bodies, compiler version and solver
  limit. A published proof record beside the lockfile keys verdicts on
  **source and semantic hashes**, storing compiler version and solver
  limit as **metadata**, so compiler upgrades do not force consumers
  to re-run the solver across dependencies
  ([library-proofs.md](./library-proofs.md)).
- **Dependency check removal:** Builds trust recorded proofs for
  `spec` clauses, and by default do **not** strip run-time checks
  based on a dependency's recorded proof alone; diagnostics can report
  when verifying dependencies would allow removing additional checks.

## Compiler pipeline overview

Detailed IR design lives in [ir.md](./ir.md) and
[template-zir.md](./template-zir.md). To support fast per-function
caching, library proofs and value analysis without double lowering,
lowering splits into **open ZIR** (per function, before reachability)
and **concrete ZIR** (whole program, after reachability):

```
per library      parse → bind (scopes, names)
per cycle group  check signatures → the library's interface
per function     check the body (types, inference, narrowing via flow.zena)
                 lower to open ZIR (keeping clause checks & refinement conditions)
                 flow checks (moves, await)
per package      summaries (intra-package read/write sets)
per function     value analysis → the solver (optional)
───────────────  cacheable above this line; every build below
program          reachability → lower to concrete ZIR → optimize → layout → emit
```

- **Narrowing stays in `flow.zena`** (~150 lines once moves and
  `await` checks move to open ZIR), keeping editor checking fast and
  supporting closure-enclosing narrowing without a shared syntax-only
  CFG skeleton.
- **Open ZIR owns the single real CFG** for moves, `await`, value
  analysis, the solver and optimization.
- **Final struct layouts and vtable slots happen in `layout` after
  `optimize`**, as required by [ir.md](./ir.md) §10.2 so
  devirtualization can drop unused vtable slots and vtable fields.

## Decisions

States distinguish what is already **Decided** in merged design
documents from what is **Proposed** or **Open**:

| Question                                                                          | State                                                               |
| :-------------------------------------------------------------------------------- | :------------------------------------------------------------------ |
| Only contracts cross a package boundary                                           | Decided ([verifier.md](./verifier.md))                              |
| A tool writes found facts into the source as clauses                              | Decided, not built ([verifier.md](./verifier.md))                   |
| Lower to what is known, and refine when the program is known                      | Decided in principle; [ir.md](./ir.md) plans most of it             |
| Final struct layouts and vtable slots are assigned in Layout after Optimize       | Decided ([ir.md](./ir.md) §10.2)                                    |
| Pre-reachability IR is called open ZIR (keeping template ZIR for generic copying) | Proposed                                                            |
| Narrowing stays in `flow.zena`; open ZIR owns the real CFG (no skeleton)          | Proposed                                                            |
| Cross-package `spec` callers require `readonly` in signatures (no body peeking)   | Implemented                                                         |
| `pop()` on an empty array is a failed precondition                                | Proposed                                                            |
| Generic inference takes the base type when arguments mix refinement and base      | Implemented                                                         |
| Explicit refinement checks everywhere (no silent checks, no `strict` dialect)     | Implemented                                                         |
| Small specified flow-rule set for refinements; full value analysis optimizes      | Implemented                                                         |
| Plain refinements are structural; `distinct type` adds a nominal barrier          | Implemented                                                         |
| Unannotated `var` widens structural refinements to base; flow tracks the fact     | Implemented (`let` and `distinct` stay narrowed)                    |
| Solver-proved `spec assert` supplies facts to flow rules and value analysis       | Implemented                                                         |
| Published proof records key on source/semantic hashes, toolchain as metadata      | Proposed                                                            |
| A build trusts a proof record that ships with a package for `spec` clauses        | Implemented                                                         |
| A build does not remove checks from a dependency's recorded proof by default      | Proposed; report optimization opportunity                           |
| Public preconditions default to unmarked `requires`; `spec` only when needed      | Proposed                                                            |
| A guard matching a runnable `spec requires` always satisfies it                   | Proposed; the set of conditions is not written                      |
| Narrower guards are not promised for `spec requires`                              | Proposed; check removal for narrower guards may only grow           |
| `zena check` asks the solver about `spec` clauses, as a build does                | Implemented                                                         |
| `--verify` on `zena check` and `zena build`; no separate `zena verify`            | Proposed                                                            |
| Strict verification gate (`--verify=strict`, SPARK Silver) bans unproved checks   | Proposed; escape hatches deferred until needed                      |
| Fast development flag (`--trust-spec`) skips solver                               | Implemented                                                         |
| Expected failures use `Result`/`Option`/tuples; `requires` throws `ContractError` | Proposed                                                            |
| Plain entry guards are optimized after inlining, never treated as contracts       | Proposed                                                            |
| Mutable class invariants over `#` private fields                                  | Proposed ([class-invariants.md](./class-invariants.md))             |
| Replay command (`--verify --replay`) for dependency proof records                 | Open                                                                |
| TypeScript-style template literal types and string narrowing bridge               | Proposed ([template-literal-types.md](./template-literal-types.md)) |
| Optional `requires … else throw …` when a custom error class is needed            | Open (deferred until needed)                                        |
| The name of the type: `NonNegative`, `Natural` or `Index`                         | Open                                                                |

[cousot77]: https://www.di.ens.fr/~cousot/COUSOTpapers/POPL77.shtml
[dafny-build]: https://dafny.org/latest/DafnyRef/DafnyRef#sec-dafny-build
[fb-analysis]: https://discovery.ucl.ac.uk/10084236/1/O%27Hearn%20AAM%20scaling-static-analysis-at-facebook.pdf
[gcc-maybe-uninit]: https://gcc.gnu.org/onlinedocs/gcc/Warning-Options.html#index-Wmaybe-uninitialized
[google-analysis]: https://storage.googleapis.com/gweb-research2023-media/pubtools/4365.pdf
[hoare69]: https://doi.org/10.1145/363235.363259
[hybrid]: https://cormacflanagan.com/papers/popl06-hybrid.pdf
[mariposa]: https://www.andrew.cmu.edu/user/bparno/papers/mariposa.pdf
[meyer92]: https://se.inf.ethz.ch/~meyer/publications/computer/contract.pdf
[smt-cacm]: https://doi.org/10.1145/1995376.1995394
[spark-levels]: https://www.adacore.com/books/implementation-guidance-spark
[specsharp]: https://www.microsoft.com/en-us/research/wp-content/uploads/2011/06/krml196.pdf
[why-not]: https://doi.org/10.1109/ICSE.2013.6606613
