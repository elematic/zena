# zena-lang:smt

A solver for formulas over booleans and fixed-width integers. It answers
whether a formula can be true, and with which values.

```zena
import {fixed} from 'zena:core';
import {Answer, SmtSolver, Sort, Terms} from 'zena-lang:smt';

let terms = new Terms();
let x = terms.variable('x', Sort.bitVector(32));
let next = terms.add(x, terms.bitVectorConstant(1, 32));

// Is `x + 1 > x` true of every signed 32-bit x? Ask for an x where it
// is not.
let solver = new SmtSolver(terms);
let answer = solver.check(fixed([terms.not(terms.signedGreater(next, x))]));
// answer == Answer.Satisfiable, and solver.value(x) == 2147483647
```

A formula is proved by asking for its negation. `Unsatisfiable` means no
values make the negation true, so the formula holds for all of them.
`Satisfiable` comes with a counterexample.

## Terms

A `Terms` holds the formulas of one problem. A term has a `Sort`: a
boolean, or a bit-vector of 1 to 64 bits. Building the same term twice
gives the same `Term`.

| Kind                 | Methods of `Terms`                                                                                    |
| -------------------- | ----------------------------------------------------------------------------------------------------- |
| Constants, variables | `booleanConstant`, `bitVectorConstant`, `variable`                                                    |
| Booleans             | `not`, `and`, `or`, `xor`, `implies`, `equal`, `distinct`, `ifThenElse`                               |
| Bitwise              | `bitNot`, `bitAnd`, `bitOr`, `bitXor`                                                                 |
| Arithmetic, wrapping | `negate`, `add`, `subtract`                                                                           |
| Comparisons          | `unsignedLess`, `unsignedLessOrEqual`, `signedLess`, `signedLessOrEqual`, and the four with `Greater` |
| Slicing and widening | `concat`, `extract`, `zeroExtend`, `signExtend`                                                       |

The operations have the meaning SMT-LIB gives its bit-vector functions
(`bvadd`, `bvult`, …). Multiplication, division and shifts are not built
yet.

## The solver

`SmtSolver.assert(formula)` adds a formula that holds from then on.
`check(assumptions, conflictBudget)` asks whether the asserted formulas
and the assumed ones can all be true. Assumptions hold for one call, so
one solver answers many questions about the same asserted facts and
keeps what it learned between them.

- After `Answer.Satisfiable`, `value(term)` and `isTrue(term)` read any
  term's value under the assignment found.
- After `Answer.Unsatisfiable`, `failedAssumptions()` gives the
  assumptions that cannot hold together.
- `Answer.Unknown` means the search reached `conflictBudget` conflicts.
  The count does not depend on the machine.

## Checked answers

A solver is checked unless made with `new SmtSolver(terms, false)`. A
checked solver confirms each answer and throws a `SolverError` if one
does not hold up:

- A satisfying assignment is run through `Evaluation`, which computes
  each term's value directly from its meaning and shares no code with
  the search. Every asserted and assumed formula has to come out true,
  and every term has to get the value its clauses gave it.
- An "unsatisfiable" answer comes with the SAT solver's proof, which
  `ProofChecker` of `zena-lang:sat` replays.

## How it works

`BitBlaster` gives a boolean term one literal of the SAT solver and a
bit-vector term one literal per bit. Each operation becomes a circuit of
gates over its arguments' literals: an adder for `add`, a comparator for
`unsignedLess`. `zena-lang:sat` then searches for an assignment of the
literals.
