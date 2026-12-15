# SMT Solver (For AI Agents)

`packages/smt` is the package `zena-lang:smt`: a solver for formulas over
booleans, bit-vectors and arrays of bit-vectors, built on the SAT solver
of `packages/sat`. It is the solver of the static verifier
(`packages/verifier`, `docs/design/verifier.md`), which turns a
function's obligations into terms and asks whether each can fail. The
package does not depend on the compiler.

## Layout

- `src/sort.zena`: `Sort`, an extension class over `i32`: 0 for a
  boolean, the width for a bit-vector, and for an array a flag and the
  widths of its indexes and elements.
- `src/term.zena`: `Term` (a term's number), `TermKind`, and `Terms`,
  which holds the terms of one problem in parallel arrays and shares
  equal terms through a hash table.
- `src/evaluate.zena`: `Evaluation`, the value of every term under an
  assignment of the variables. This is the reference meaning of each
  `TermKind`.
- `src/bit-blaster.zena`: `BitBlaster`, which gives terms literals of a
  SAT solver and adds the clauses that define them.
- `src/rewriter.zena`: `Rewriter`, which replaces a term by a simpler
  one with the same value.
- `src/polynomial.zena`: `Polynomials`, which multiplies arithmetic
  terms out so that the rewriter can see that two of them are equal.
- `src/solver.zena`: `SmtSolver`, the interface most callers want, and
  the checks of its answers.
- `src/smt-lib.zena`: `SmtLibWriter`, which writes formulas as an
  SMT-LIB 2 script for another solver.
- `src/main.zena`: the main library, which re-exports the others.
- `test/random-terms.zena`: random terms from a fixed seed, shared by
  tests.
- `bench/queries.zena`: a program that proves a few claims and prints
  the time and conflicts of each. The README's table of costs comes
  from it; run it again after a change to a circuit or to the SAT
  solver's policies. It is not part of the published package.
  `./target/release/zena run ./packages/smt:bench:clauses` also writes
  each query's clauses as DIMACS files in `bench/out/`, which
  `packages/sat/bench/solve.zena` reads. They are the SAT solver's
  instances that come from formulas shaped like the verifier's.
- `bench/compare.zena`: a program that compares the solver and the
  rewriter with Z3. See "Comparing with Z3" below.

## Rules that keep it correct

- **A term's arguments are built before it**, so they have smaller
  numbers. `Evaluation` computes values in one pass in number order, and
  relies on this.
- **`Evaluation` is the meaning.** A new `TermKind` gets its case in
  `Evaluation.#valueOf` first, written as plainly as possible on `i64`s.
  The bit-blaster's circuit is then tested against it by
  `test/random_test.zena`, whose generator needs a case for the new kind
  too.
- **`Evaluation` shares no code with `BitBlaster`.** A checked
  `SmtSolver` uses one to confirm the other, which is worth nothing if a
  helper is common to both.
- **A rewrite rule holds for every value, at every width.** A wrong
  rule turns a false claim into a proved one, and the proof checker
  cannot see it, because the clauses it checks were made from the
  rewritten term. What catches it: a case for the rule in
  `test/rewriter_test.zena`, the random test there that evaluates a term
  and its rewriting on random assignments, and the checked solver, which
  evaluates the formula as it was given, before rewriting. Rules about
  comparisons and division are the easy ones to get wrong at the largest
  and smallest values.
- **A rule's result is built by other rules.** Inside `Rewriter`, a rule
  that produces `not(c)` calls `#not`, never `terms.not`, so what it
  returns is simplified in turn.
- **A polynomial has the value of its term.** `Polynomials.of` may
  treat any term as an atom, at any time, and stay correct: an atom
  stands for the term's value. What it may never do is build a
  polynomial whose value differs from the term's. `Polynomials.value`
  exists so that `test/polynomial_test.zena` can check that on random
  terms. A new operation written in terms of others, as a remainder is,
  has to hold for every value under SMT-LIB's meanings, the divisor of
  zero included.
- **Polynomials decide equalities only.** `a < b` cannot be decided
  from `a - b`, because the subtraction wraps. And a term is never
  replaced by its multiplied-out form: `(a + b) * (c + d)` is one
  multiplier, and four when multiplied out.
- **A rule may multiply out only what keeps the multipliers as many.**
  `Rewriter.#multiplyOutConstant` turns `(x + c) * y` into
  `x * y + c * y`: one multiplier of two unknowns before and after, and
  a multiplication by a constant, which costs additions. Its point is
  that the product becomes `x * y`, the term a formula about the step
  before already holds, so the two share it.
- **A sum is rebuilt only when something in it cancels**
  (`Rewriter.#cancelled`). Rebuilding every sum into one order would
  change the shape of every formula for no gain a test has shown. What
  remains is put back with the rules, added terms first, and since
  nothing in it cancels, that does not come back to `#cancelled`.
- **Every clause goes through `BitBlaster.#unit`, `#binary` or
  `#ternary`.** They give the clause to the SAT solver and to the proof
  checker. A clause added to the solver alone would make the checker
  reject correct proofs, or, worse, would not be covered by it.
- **A gate's clauses define it in both directions.** A gate's literal is
  used negated as freely as plain, so the clauses have to force the
  output from the inputs and the inputs' relation from the output.

## The bit-blaster

- Literals are kept as `i32`s (`Literal`'s representation: twice the
  variable, plus one when negated), so `literal ^ 1` negates.
- `#truth` is a literal fixed true by a unit clause. A constant bit is
  `#truth` or its negation, and the three gates (`#and`, `#xor`,
  `#choice`) simplify when an input is a constant, so constant terms
  cost no gates.
- Gates are shared through a hash table keyed by the gate and its
  inputs. `#xor` strips negations from its inputs first, and `#choice`
  makes its condition positive, so that forms that differ only in
  negation share one gate.
- `#blast` keeps the terms waiting for their arguments on a list of its
  own. A formula can be deeper than the call stack allows.

## Arrays

An array-sorted term is a `Variable`, a `Store` or an `IfThenElse` of
two arrays. `Select` reads one and is a bit-vector. There is no
equality of arrays, so every array a formula holds is under a `Select`,
and deciding a formula needs only elements.

- **In `Evaluation` an array's value is a table.** The `i64` kept for an
  array term is the number of the term whose table it is: its own for a
  variable or a `Store`, and the chosen one's for an `IfThenElse`. A
  `Store` copies the table it stores into. That is slow and plain, which
  is what the reference meaning is for.
- **In `BitBlaster` an array has no literals.** A `Select` of a `Store`
  or of an `IfThenElse` shares the literals of a term that reads the
  arrays underneath (`#readThrough`), and that term is built in `Terms`,
  not as gates. So a checked solver compares it with what `Evaluation`
  gives the `Select`, and reading through a store is covered by the same
  check as every circuit. The term waits on `#pending` like any other, so
  a long chain of stores needs no deep calls.
- **A read of an array variable is new literals** (`#buildRead`), with
  clauses against every earlier read of the same variable: where the
  indexes are equal, the elements are. Nothing else is true of an
  unknown array. A missing pair would let one array have two values at
  one index, and the solver would then call a provable formula
  satisfiable. The solver's own check catches that, since `Evaluation`
  cannot give one element two values.
- **The assignment of an array variable is its reads** (`readsOf`):
  `SmtSolver` gives `Evaluation` the element at each index read. A read
  the rewriter removed has no literals and constrains nothing.
- **The rewriter reads only past stores it can tell apart**
  (`Rewriter.#select`): at an index equal to the read's it takes the
  stored value, and at an index that differs it goes on to the array
  underneath. It does not make the choice for an index it cannot
  decide. That would repeat `#readThrough`, and without a table of
  results it would do the work of a shared array once per path to it.

## Widths

A bit-vector is at most 64 bits, because a value is an `i64` in
`Terms`, `Evaluation` and `SmtSolver.value`. Wider values would need
constants and values as arrays of words.

A width has the refinement type `Width` (`src/sort.zena`), an `i32`
from 1 to `MAX_WIDTH`, so no function requires that range of a width
it takes. Where a width is computed, cast it with `as Width`, which
checks the range when the program runs: `Terms.concat` and
`Terms.extract` do, and their `requires` clauses are what make the
casts pass. `Sort.width` and `Terms.width` return a `Width` through
such a cast, which stops the program for a sort that is no
bit-vector. `Sort.bitCount` stays an `i32`: an array has no such
number, so `Evaluation` casts it once it knows the term is no array.

## Testing

- `test/solver_test.zena`: identities that have to be valid, claims that
  have to have a counterexample, and the solver's interface.
- `test/random_test.zena`: random terms with the variables held at
  random values, where the solver has to agree with `Evaluation`.
- `test/array_test.zena`: arrays in each layer, from sorts to the
  SMT-LIB script. The random generator's arrays have indexes of at most
  two bits, so that random indexes are often equal.
- To see that the tests can fail, break a circuit in
  `src/bit-blaster.zena` (say, the signed case of `#less`) and run them.
  The solver's own check reports it first.

## Comparing with Z3

The tests compare the solver with `Evaluation`, which this package also
wrote. `bench/compare.zena` compares it with Z3, which shares nothing
with it:

```sh
Z3=$(nix build nixpkgs#z3 --no-link --print-out-paths)/bin/z3 \
  ./target/release/zena run -v ./packages/smt:compare
```

With `-v` the program's summary line is shown. Without it only a
failure is.

It makes random formulas from a fixed seed, writes them all as one
SMT-LIB script with `SmtLibWriter`, runs Z3 on it once, and compares
answers line by line. It asks two kinds of question:

- whether a formula can be true, where Z3's answer has to be the
  solver's;
- whether a term and its rewriting can differ, where Z3 has to find no
  values. This is the check of a rewrite rule for every value. The tests
  try a few values per term.

It prints a line for each question answered differently and exits with
1 if there was one. Pass `--count 4000` after `--` for more formulas
than the default 400; 4,000 take about 40 seconds.

Run it after changing a circuit, a rewrite rule or `polynomial.zena`.
It is not part of `zena test`: Z3 is not in the repository's
development shell, and a test cannot start a process.
