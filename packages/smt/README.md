# zena-lang:smt

A solver for formulas over booleans, fixed-width integers and arrays of
them. It answers whether a formula can be true, and with which values.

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
boolean, a bit-vector of 1 to 64 bits, or an array of bit-vectors
([Arrays](#arrays)). Building the same term twice gives the same
`Term`.

A width is a `Width`, an `i32` from 1 to 64
(`type Width = i32 where (self >= 1 && self <= MAX_WIDTH)`). A literal
such as the 32 above is checked when the program is compiled. A width
that is computed needs a cast, which checks it when the program runs:
`Sort.bitVector((bits * 2) as Width)`.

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
| Arrays               | `select`, `store`, and `ifThenElse` of two arrays                                                     |

The operations have the meaning SMT-LIB gives its bit-vector functions
(`bvadd`, `bvult`, …). Three of those meanings differ from a machine's:

- Dividing by zero is defined. The unsigned quotient is all ones and the
  remainder is the dividend; the signed ones follow from those.
- The most negative number divided by -1 is itself.
- A shift by the width or more shifts everything out. A machine takes
  the amount modulo the width, so mask the amount first to model one.

## Arrays

An array has a bit-vector element at every bit-vector index. Its sort is
`Sort.array(index, element)`, SMT-LIB's `(Array index element)`. An
array is a variable, which stands for an unknown array, or one of two
terms over arrays:

- `store(array, index, value)` is `array` with one element replaced;
- `ifThenElse(condition, a, b)` is one array or the other.

`select(array, index)` is the element at an index, a bit-vector. A
formula is about elements: two arrays cannot be compared with `equal`.

```zena
// A field `count` of every object, as an array from object to value,
// and what `this.count += 1` makes of it.
let count = terms.variable('count', Sort.array(Sort.bitVector(32), Sort.bitVector(32)));
let self = terms.variable('this', Sort.bitVector(32));
let other = terms.variable('other', Sort.bitVector(32));
let before = terms.select(count, self);
let after = terms.store(count, self, terms.add(before, terms.bitVectorConstant(1, 32)));

// Is `other.count` what it was? Not if `other` is `this`:
let kept = terms.equal(terms.select(after, other), terms.select(count, other));
solver.check(fixed([terms.not(kept)])); // Satisfiable, with other == this
solver.check(fixed([terms.distinct(self, other), terms.not(kept)])); // Unsatisfiable
```

What is known of an unknown array is that it is a function: two reads at
equal indexes give equal elements. After `Answer.Satisfiable`,
`element(array, index)` reads an element of any array term. An element
of an array variable that no formula read is 0.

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

Two rules are there for formulas about a loop that counts, where one
side is the other a step later:

```zena
// x * y + y: the product of the two unknowns is `x * y` again
rewriter.rewrite(terms.multiply(terms.add(x, one), y));
// x + z: what a sum adds and subtracts cancels
rewriter.rewrite(terms.add(terms.add(x, y), terms.subtract(z, y)));
```

- A constant added to one factor of a product is multiplied out. A sum
  of two unknowns is not: `(a + b) * (c + d)` is one multiplier, and
  four when multiplied out.
- A sum of up to sixteen terms drops each term it both adds and
  subtracts, and keeps one constant.

One rule looks at more. An equality between two sums or products is
decided by multiplying both sides out as polynomials, with coefficients
modulo 2 to the width:

```zena
// true, at any width, with no search
rewriter.rewrite(terms.equal(terms.multiply(terms.add(x, one), y), terms.add(terms.multiply(x, y), y)));
```

- Two sides with the same polynomial are equal, and two that differ by
  a constant are never equal. Anything else is left for the search.
- A remainder counts as the dividend minus the quotient times the
  divisor, so `(x / y) * y + x % y == x` is decided too.
- Anything that is not a sum, product, negation, shift left by a
  constant or remainder is one unknown of the polynomial.
- The rule only answers equalities. It replaces no term by its
  multiplied-out form, which would be a larger circuit.

## What is fast and what is not

`bench/queries.zena` proves a few claims and prints what each cost, in
conflicts of the SAT solver and in time. Unchecked, at `-O2` on
wasmtime:

| Claim                                                    | Width | Search alone      | With rewriting |
| -------------------------------------------------------- | ----- | ----------------- | -------------- |
| `x >> amount <= x`                                       | 64    | 249, 4 ms         | the same       |
| `x + y == (x ^ y) + 2 * (x & y)`                         | 64    | 2,110, 12 ms      | the same       |
| `0 <= lo <= hi` implies `lo <= lo + (hi - lo) / 2 <= hi` | 64    | 4,842, 40 ms      | the same       |
| `x <= 15` and `y <= 15` implies `x * y <= 225`           | 32    | 6, 1 ms           | the same       |
| `(x / y) * y + x % y == x`, unsigned                     | 8     | 6,077, 83 ms      | none           |
| the same, signed                                         | 8     | 25,891, 424 ms    | none           |
| `(x + 1) * y == x * y + y`                               | 6     | 5,321, 45 ms      | none           |
| the same                                                 | 8     | 226,573, 3,158 ms | none           |
| the last four                                            | 64    | not attempted     | none           |

Additions, comparisons, shifts, division by a constant and bounds on a
product are cheap at any width.

A claim that two multiplications, or a multiplication and a division,
agree is expensive by search: the size of the search multiplies with
each added bit, seventy times for two more bits in the rows above. The
rewriter decides the ones in the table without a search, at any width,
by multiplying both sides of the equality out ([Rewriting](#rewriting)).
A claim about products that is true for another reason is still a
search.

Checking the answers roughly doubles the time of a search.

## Other solvers

`SmtLibWriter` writes formulas as an SMT-LIB 2 script, which Z3, cvc5
and Bitwuzla read:

```zena
let script = new SmtLibWriter(terms);
script.assert(terms.unsignedLess(x, y));
script.checkSatisfiable();
script.toString();
// (set-logic QF_BV)
// (declare-const x!0 (_ BitVec 32))
// (declare-const y!1 (_ BitVec 32))
// (define-fun t2 () Bool (bvult x!0 y!1))
// (assert t2)
// (check-sat)
```

Each term is written once, as a definition, and named where it is used.
A script with an array in it sets the logic `QF_ABV`.

`bench/compare.zena` uses it to compare this solver and its rewriter
with Z3 on random formulas, a third of them over arrays. On 9,619
questions the two gave the same answer to every one.

## How it works

`BitBlaster` gives a boolean term one literal of the SAT solver and a
bit-vector term one literal per bit. Each operation becomes a circuit of
gates over its arguments' literals: an adder for `add`, a comparator for
`unsignedLess`. `zena-lang:sat` then searches for an assignment of the
literals.

An array has no literals. A `select` of a `store` becomes a choice: the
stored value where the two indexes are equal, and the element of the
array stored into where they are not. That leaves reads of array
variables, each of which gets new literals, and for every two reads of
one variable the clauses that make equal indexes give equal elements.
The clauses grow with the square of the number of reads of one
variable.
