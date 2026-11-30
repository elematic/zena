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
- `solve()` answers `Answer.Satisfiable` or `Answer.Unsatisfiable`.
  After `Satisfiable`, `value(variable)`, `isTrue(literal)` and `model()`
  read the assignment.
- Variables and clauses can be added after `solve`, and `solve` called
  again. The solver keeps the clauses it learned.
- `conflicts`, `decisions`, `propagations` and `restarts` count the work
  done so far.

The solver uses no random numbers: the same clauses in the same order
give the same search.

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
