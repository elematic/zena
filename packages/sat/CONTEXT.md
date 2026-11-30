# SAT Solver (For AI Agents)

`packages/sat` is the package `zena-lang:sat`: a conflict-driven
clause-learning SAT solver in the shape of MiniSat. It is the bottom
layer of the solver planned for Zena's static verifier, which will turn
formulas over bit-vectors into clauses and solve them with it. The
package does not depend on the compiler.

## Layout

- `src/literal.zena`: `Literal`, an extension class over `i32` (twice the
  variable's number, plus one when negated), and `Answer`.
- `src/solver.zena`: `Solver`. Adding clauses, propagation, conflict
  analysis, restarts, deletion of learned clauses, and compaction of the
  clause arena.
- `src/order.zena`: `VariableOrder`, the variables' activities and the
  heap the solver picks decisions from. Not exported.
- `src/formula.zena`: `Formula`, clauses kept as given, with the check of
  an assignment against them.
- `src/proof.zena`: `Proof`, the log of clauses learned and deleted, and
  the DRAT text format.
- `src/checker.zena`: `ProofChecker`, which replays a proof by unit
  propagation.
- `src/dimacs.zena`: the DIMACS CNF reader and writer.
- `src/scanner.zena`: `Scanner`, which reads numbers and skips white
  space in a file's bytes, and `ParseError`. `Scanner` is not exported.
- `src/main.zena`: the main library, which re-exports the others.
- `test/formulas.zena`: random and pigeonhole formulas from fixed seeds,
  and a brute-force check, shared by the tests.
- `bench/`: programs for measuring the solver, not part of the package
  that is published. See "Measuring" below.

## Data layout

The solver's state is flat arrays, and its inner loops read and write
`FixedArray<i32>` and `FixedArray<i8>` directly. Keep it that way: an
object per clause or per watch, or an interface-typed value in
`#propagate` or `#analyze`, costs an allocation or an indirect call per
step.

- **Clauses** are runs of words in one array, the arena, and a clause is
  named by the offset of its first word. That word is the header: the
  number of literals shifted left by 3, over the flags learned, deleted
  and relocated. The literals follow. A learned clause has one more word
  after them, its activity as the bits of an `f32`.
- **Watch lists**, one per literal, are arrays of pairs: a clause's
  offset, and a literal of that clause called the blocker. The list of
  literal `p` holds the clauses in which `p`'s negation is one of the
  first two literals. When `p` becomes true, those clauses have lost a
  watched literal. A pair whose blocker is true is skipped without
  reading the clause.
- **Values** are indexed by literal, 1 for true, -1 for false and 0 for
  unassigned, so reading a literal's value is one load.
- **Levels, reasons, saved phases** are indexed by variable. A reason is
  the offset of the clause that implied the variable, or -1 for a
  decision. The implied literal is the reason's first literal, and
  conflict analysis relies on that.

Deleting a clause sets its deleted flag. Its watch lists are marked
dirty and drop it when they are next read, and its words are reclaimed
when the arena is compacted (`#collectGarbage`), which rewrites every
offset.

## Matching MiniSat

The search is a port of MiniSat 2.2.1's core solver (the `stp/minisat`
release that nixpkgs builds), including its constants, its heap, and the
sort it uses before deleting learned clauses. Given the same clauses,
`minisat_core file.cnf` prints the same numbers of restarts, conflicts,
decisions and propagations as this solver counts.
`test/solver_test.zena` ("searches as MiniSat does") holds four formulas
with MiniSat's counts.

That equality is what makes a timing comparison with MiniSat a
measurement of the compiled code: both programs do the same work. A
change that is meant to keep the search (a faster loop, a different
layout) must leave those counts alone. A change to a heuristic moves
them, and then the test's numbers change with it and the comparison is
between two different searches.

`minisat_core` calls `simplify()` between reading the file and solving,
and `bench/solve.zena` does the same. It matters for a file with unit
clauses: the clauses they satisfy are then gone before `solve` sizes
its limit on learned clauses from the number of clauses. Without that
call 16 of the 73 structured benchmark instances searched differently.

`minisat_core` is MiniSat without its preprocessor (variable elimination
and subsumption), which this package does not have. The `minisat`
binary with `-no-pre` runs the same search with one difference: before
it reads the file it calls `simplify()` on the empty solver, so the
first literal it learns at level 0 makes it remove satisfied clauses at
once, where the core solver waits until it has propagated as many
literals as the clauses hold. On 26 of SATLIB's 2,000 `uf50` and `uuf50`
instances that changes the counts.

## Measuring

`bench/solve.zena` solves DIMACS files and prints a line of counts and
times for each. Given MiniSat's binaries it runs `minisat_core` on the
same file and says whether the two searches were the same, and with
`--check` it replays each proof of unsatisfiability with `ProofChecker`.
Its header comment lists the options and columns.

```sh
minisat=$(nix build nixpkgs#minisat --no-link --print-out-paths)/bin
./target/release/zena -O2 run --allow-spawn --dir /path/to/cnf \
  packages/sat/bench/solve.zena \
  --minisat-core $minisat/minisat_core --minisat $minisat/minisat \
  /path/to/cnf/*.cnf
```

- Build at `-O2`, and check `uptime` first: a timing on a busy machine
  is noise.
- MiniSat stops at the `%` line that ends SATLIB's files. Cut the file
  there before giving it to MiniSat (`sed '/^%/,$d'`); the Zena reader
  stops at it by itself.
- `zena run` prints `main`'s result on a last line. `bench/generate.zena`
  prints a formula, so drop that line when saving its output as a file.
- `./target/release/zena run ./packages/sat:bench` runs the `zena bench`
  suite `bench/random-unsat.json`: one fixed solve with no host imports
  (`bench/random-unsat.zena`), sampled on wasmtime and, built for the
  `js` target and run by `bench/run-on-node.js`, on Node's V8. It needs
  `node` on the path, and it is the number to watch when the compiler's
  code for array loops changes.

No test builds the programs in `bench/`, so build them after changing
the solver's interface.

`README.md` has the results. The solver does the same work as MiniSat,
so `perf stat -e instructions:u,cycles:u,branches:u,branch-misses:u` on
both shows what the compiled code adds: on wasmtime four times the
instructions with the same branch misses, most of it in the bounds and
overflow checks of each array access.

## Proofs

A solver made with a `Proof` appends a step to it in five places:

- a learned clause, after minimization (`#search`);
- a clause as it is stored, when adding it dropped literals that were
  false or repeated (`#commit`);
- a clause shortened at level 0, followed by the deletion of the clause
  it was (`#trim`);
- every deleted clause (`#remove`);
- the empty clause, when the clauses are found unsatisfiable (`#refute`),
  or after a failed call under assumptions the clause of the failed
  assumptions' negations (`#analyzeFinal`).

Each added clause follows by unit propagation from the clauses given and
the steps before it, which is all `ProofChecker` and `drat-trim` check.
A new way of adding or changing a stored clause has to log a step too,
or deletions will name clauses a checker does not hold.
`test/proof_test.zena` checks that the checker ignores no deletion.

`checker.zena` must not import `solver.zena` or `order.zena`. It exists
to catch the solver's mistakes, so it has its own arena, watch lists and
propagation, and is written to be read: no blocker literals, no
activities, clauses found for deletion through a hash of their literals.
It keeps what unit propagation derives with nothing assumed, and never
takes it back when a clause is deleted. That is sound, since what was
derived follows from the clauses given, and it is what `drat-trim` does
by default.

## Limits

- Variables are never removed, and every variable can be decided.
- A clause's literals are sorted when it is added, and a clause that
  becomes a unit is assigned and not stored, so `clauseCount` is not the
  number of clauses added.
- Zena has no exponent literals yet (#884), so `1e100` in `order.zena` is
  written as its bits.
