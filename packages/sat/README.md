# sat

A SAT solver for Zena. Given clauses over boolean variables, it finds an
assignment that makes at least one literal of every clause true, or
finds that there is none.

```zena
import {Answer, Literal, Solver} from 'zena-lang:sat';

let solver = new Solver();
let rain = Literal.positive(solver.newVariable());
let umbrella = Literal.positive(solver.newVariable());
let wet = Literal.positive(solver.newVariable());

// Rain without an umbrella means getting wet. It rains, and we stay dry.
solver.addTernary(rain.negated(), umbrella, wet);
solver.addUnit(rain);
solver.addUnit(wet.negated());

if (solver.solve() == Answer.Satisfiable) {
  solver.value(umbrella.variable); // true
}
```

## Solving

- `newVariable()` makes a variable and returns its number, counting
  from 0. `Literal.positive(v)` and `Literal.negative(v)` are the
  variable and its negation, and `literal.negated()` is the other one.
- `addClause(literals)` takes a `FixedArray<Literal>`, which an array
  literal gives: `solver.addClause([a, b.negated(), c, d])`. `addUnit`,
  `addBinary` and `addTernary` add a clause of one, two or three literals
  without an array, and `addClauseFrom(literals, start, end)` adds part
  of one. Each returns `isConsistent`, which is false once the clauses
  are known to have no satisfying assignment.
- `solve()` answers `Answer.Satisfiable`, `Answer.Unsatisfiable` or,
  with a budget, `Answer.Unknown`. After `Satisfiable`,
  `value(variable)`, `isTrue(literal)` and `model()` read the assignment.
- Variables and clauses can be added after `solve`, and `solve` called
  again. The solver keeps the clauses it learned.
- `simplify()` removes the clauses that literals already known satisfy.
  `solve` does this as it goes; calling it first, after adding clauses
  that include single literals, lets `solve` size its store of learned
  clauses from the clauses that are left.
- `conflicts`, `decisions`, `propagations` and `restarts` count the work
  done so far.

The solver uses no random numbers: the same clauses in the same order
give the same search.

## Assumptions and budgets

`solve(assumptions, conflictBudget)` takes literals to hold for that one
call, and a number of conflicts after which it gives up.

```zena
import {Answer, Literal, Solver} from 'zena-lang:sat';

let solver = new Solver();
let door = Literal.positive(solver.newVariable());
let alarm = Literal.positive(solver.newVariable());
let armed = Literal.positive(solver.newVariable());
// An open door sets off the alarm when it is armed.
solver.addTernary(door.negated(), armed.negated(), alarm);

// Can the door be open, the alarm armed and silent?
let answer = solver.solve([door, armed, alarm.negated()], 10_000);
if (answer == Answer.Unsatisfiable) {
  solver.failedAssumptions(); // door, armed and the negation of alarm
}
// The solver has only the clause, and can be asked something else.
solver.solve([door, alarm.negated()]); // Satisfiable
```

One solver can answer many questions about the same clauses this way,
and each call keeps what the earlier ones learned.

- After `Unsatisfiable`, `failedAssumptions()` gives assumptions of the
  call that cannot all hold. When it is empty, the clauses have no
  satisfying assignment whatever is assumed, and `isConsistent` is false.
- With a budget, `solve` answers `Answer.Unknown` once the call has had
  that many conflicts. The count does not depend on the machine, so the
  same budget gives the same answer everywhere. The solver can be used
  again afterwards.

## Checked answers

A `Satisfiable` answer is checked by evaluating the clauses
(`Formula.isSatisfiedBy`). An `Unsatisfiable` answer is checked with a
proof.

```zena
import {Answer, Proof, ProofChecker, Solver, parseDimacs} from 'zena-lang:sat';

if (let (true, formula) = parseDimacs('p cnf 2 4\n1 2 0\n-1 2 0\n1 -2 0\n-1 -2 0\n')) {
  let proof = new Proof();
  let solver = new Solver(proof);
  formula.addTo(solver);
  if (solver.solve() == Answer.Unsatisfiable) {
    let checker = new ProofChecker();
    checker.addFormula(formula);
    checker.replay(proof) && checker.isRefuted; // true
  }
}
```

A solver made with a `Proof` logs every clause it learns, and every
clause it deletes. `ProofChecker` has its own clause store and its own
unit propagation, and shares no code with the solver's search. It takes
the clauses as given, then replays the log: for each learned clause it
assumes the clause's literals false and propagates, and accepts the
clause when that leads to a clause that is all false. A solver that
answered wrongly would have logged a clause that fails this, or no empty
clause.

- `replay(proof)` returns false at the first clause that does not
  follow. It can be called again as the proof grows.
- `isRefuted` says the clauses were shown to have no satisfying
  assignment.
- `implies(clause)` says a clause follows by unit propagation from what
  the checker holds. After a call under assumptions, the solver logs the
  clause made of the failed assumptions' negations, so
  `checker.implies` of that clause confirms the answer.
- `proof.toDrat()` writes the log in the
  [DRAT](https://github.com/marijnheule/drat-trim) format, for `drat-trim`
  and other checkers, and `parseDrat` reads it. `proof.clear()` drops the
  steps held once they have been replayed or written.

## DIMACS files

`parseDimacs(text)` and `parseDimacsBytes(bytes)` read the DIMACS CNF
format that SAT benchmarks are published in. They return a `Result`: a
`Formula`, the clauses as written and apart from any solver, or a
`ParseError` with the line that could not be read. `toDimacs(formula)`
writes one.

```zena
import {Answer, Solver, parseDimacs} from 'zena-lang:sat';

if (let (true, formula) = parseDimacs('p cnf 2 2\n1 2 0\n-1 0\n')) {
  let solver = new Solver();
  formula.addTo(solver);
  if (solver.solve() == Answer.Satisfiable) {
    formula.isSatisfiedBy(solver.model()); // true
  }
}
```

`formula.isSatisfiedBy(assignment)` checks an assignment against every
clause, and `firstUnsatisfied` gives the index of a clause that fails,
if one does. A solver simplifies the clauses it is given, so check its
answer against the `Formula`.

## How it works

The solver is a conflict-driven clause-learning solver: unit propagation
with two watched literals per clause, conflict analysis to the first
unique implication point with clause minimization, variable activities
(VSIDS) with phase saving, Luby restarts, and deletion of the less active
learned clauses. [CONTEXT.md](CONTEXT.md) describes the data layout.

The search follows [MiniSat](http://minisat.se) 2.2 step for step. On
the same clauses, this solver and MiniSat's `minisat_core` report the
same numbers of conflicts, decisions and propagations, and the tests
check that on four formulas.

## Speed

Because the search is MiniSat's, the two solvers do the same work on a
formula, and the ratio of their times is the cost of running it as Zena
compiled to WebAssembly GC. Measured on 30 November 2026, built at
`-O2` and run by `zena` (wasmtime 50), against the `minisat_core` of
nixpkgs' MiniSat 2.2.1. Times are for solving, without reading the
file.

| Instances                                | Count | Zena    | MiniSat | Ratio |
| ---------------------------------------- | ----- | ------- | ------- | ----- |
| SATLIB `uf200`, satisfiable              | 100   | 8.0 s   | 4.6 s   | 1.72  |
| SATLIB `uuf200`, unsatisfiable           | 99    | 22.4 s  | 13.0 s  | 1.72  |
| SATLIB `uf250`, satisfiable              | 100   | 92.6 s  | 53.7 s  | 1.72  |
| SATLIB `uuf250`, unsatisfiable           | 100   | 414.3 s | 241.1 s | 1.72  |
| Bit-vector problems                      | 12    | 62.5 s  | 36.0 s  | 1.73  |
| Bounded model checking, hardware and not | 16    | 144.8 s | 84.2 s  | 1.72  |
| Hardware verification                    | 17    | 76.2 s  | 44.0 s  | 1.73  |
| Equivalence checking (miters)            | 17    | 95.0 s  | 53.9 s  | 1.76  |
| Software verification                    | 11    | 12.9 s  | 6.9 s   | 1.87  |

Every instance was solved, and on every one the two solvers counted the
same restarts, conflicts, decisions and propagations. The structured
instances are from the SAT competitions' archive
(<https://benchmark-database.de>), chosen as those of six families that
MiniSat solves in under 20 seconds. On the random instances the solver
does 5 to 6 million propagations a second, and by family 7 to 14
million on the structured ones.

On V8 the same code is faster. `zena run ./packages/sat:bench` times
one fixed solve (an unsatisfiable formula of 200 variables, 43,301
conflicts) on both engines with `zena bench`: 292.6 ms on wasmtime and
200.2 ms on Node 26's V8, each the mean of 30 samples. MiniSat takes
171 ms for it, so V8 is at 1.17 times MiniSat and wasmtime at 1.71.

The difference between the engines is in how an array element is read.
`perf stat` on one instance shows wasmtime running four times MiniSat's
instructions and seven times its branches, with the same number of
mispredicted branches and cache misses: the extra instructions are
checks that never fail. Wasmtime compiles each read or write of an
array element to about 18 instructions, among them a null check, the
bounds check, and three overflow checks on the element's address.

Each of the 247 "unsatisfiable" answers in these runs was solved again
with a proof, and `ProofChecker` accepted every one. Logging the proof
slows the solver by about 1.5%. Checking a proof takes about four
fifths of the solving time on the random instances and, at the median,
1.4 times the solving time on the structured ones. `drat-trim` verified
the 30 proofs given to it as DRAT files.

Reading a file and adding its clauses is slower than in MiniSat by more:
13.4 s against 2.9 s over the 73 structured files, the largest of which
has 4.7 million clauses.

[CONTEXT.md](CONTEXT.md) says how to run the measurements.

## MiniSat's license

`src/solver.zena` and `src/order.zena` are a port of MiniSat's core
solver, which carries this notice:

> MiniSat -- Copyright (c) 2003-2006, Niklas Een, Niklas Sorensson
> Copyright (c) 2007-2010 Niklas Sorensson
>
> Permission is hereby granted, free of charge, to any person obtaining a
> copy of this software and associated documentation files (the
> "Software"), to deal in the Software without restriction, including
> without limitation the rights to use, copy, modify, merge, publish,
> distribute, sublicense, and/or sell copies of the Software, and to
> permit persons to whom the Software is furnished to do so, subject to
> the following conditions:
>
> The above copyright notice and this permission notice shall be included
> in all copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS
> OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
> MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND
> NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE
> LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
> OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION
> WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
