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
| Arithmetic, wrapping | `negate`, `add`, `subtract`, `multiply`                                                               |
| Division             | `unsignedDivide`, `unsignedRemainder`, `signedDivide`, `signedRemainder`                              |
| Shifts               | `shiftLeft`, `logicalShiftRight`, `arithmeticShiftRight`                                              |
| Comparisons          | `unsignedLess`, `unsignedLessOrEqual`, `signedLess`, `signedLessOrEqual`, and the four with `Greater` |
| Slicing and widening | `concat`, `extract`, `zeroExtend`, `signExtend`                                                       |

The operations have the meaning SMT-LIB gives its bit-vector functions
(`bvadd`, `bvult`, …). Three of those meanings differ from a machine's:

- Dividing by zero is defined. The unsigned quotient is all ones and the
  remainder is the dividend; the signed ones follow from those.
- The most negative number divided by -1 is itself.
- A shift by the width or more shifts everything out. A machine takes
  the amount modulo the width, so mask the amount first to model one.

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

A solver is checked unless made with
`new SmtSolver(terms, {isChecked: false})`. A checked solver confirms
each answer and throws a `SolverError` if one does not hold up:

- A satisfying assignment is run through `Evaluation`, which computes
  each term's value directly from its meaning and shares no code with
  the search. Every asserted and assumed formula, as it was given, has
  to come out true, and every term has to get the value its clauses gave
  it.
- An "unsatisfiable" answer comes with the SAT solver's proof, which
  `ProofChecker` of `zena-lang:sat` replays.

## Rewriting

A solver simplifies each formula before turning it into clauses, unless
made with `{rewrites: false}`. `Rewriter` does it, and can be used
alone:

```zena
let rewriter = new Rewriter(terms);
rewriter.rewrite(terms.add(terms.add(x, one), one)); // x + 2
rewriter.rewrite(terms.unsignedLess(x, x)); // false
```

The rewritten term has the same value as the original under every
assignment. A term without variables becomes a constant. The other
rules each look at one operation: an argument that is zero, one or all
ones, two arguments that are the same term or each other's negation, a
slice of a slice, constants in a chain of additions.

## What is fast and what is not

`bench/queries.zena` proves a few claims and prints what each cost.
Unchecked, at `-O2` on wasmtime, with or without rewriting, which makes
no difference to these:

| Claim                                                    | Width | Conflicts | Time     |
| -------------------------------------------------------- | ----- | --------- | -------- |
| `x >> amount <= x`                                       | 64    | 249       | 4 ms     |
| `x + y == (x ^ y) + 2 * (x & y)`                         | 64    | 2,110     | 12 ms    |
| `0 <= lo <= hi` implies `lo <= lo + (hi - lo) / 2 <= hi` | 32    | 1,703     | 12 ms    |
| the same                                                 | 64    | 4,842     | 40 ms    |
| `(x / y) * y + x % y == x`, unsigned                     | 8     | 6,077     | 83 ms    |
| the same, signed                                         | 8     | 25,891    | 424 ms   |
| `(x + 1) * y == x * y + y`                               | 6     | 5,321     | 45 ms    |
| the same                                                 | 8     | 226,573   | 3,158 ms |

Additions, comparisons, shifts and division by a constant are cheap at
any width. A claim that two multiplications, or a multiplication and a
division, agree is a search whose size multiplies with each added bit:
the last row is seventy times the row above it for two more bits. The
rewriter's rules look at one operation at a time and do not see that the
two sides of such a claim are the same polynomial. A rule that does is
the next step; until then such claims need a conflict budget and another
way to prove them.

Checking the answers roughly doubles the time.

## How it works

`BitBlaster` gives a boolean term one literal of the SAT solver and a
bit-vector term one literal per bit. Each operation becomes a circuit of
gates over its arguments' literals: an adder for `add`, a comparator for
`unsignedLess`. `zena-lang:sat` then searches for an assignment of the
literals.
