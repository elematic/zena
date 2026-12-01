## smt

### Added

- The package: a solver for formulas over booleans and bit-vectors of up
  to 64 bits, on the SAT solver of `zena-lang:sat`. `Terms` builds shared
  formulas (`Term`, `Sort`, `TermKind`): boolean connectives, bitwise
  operations, wrapping addition and subtraction, signed and unsigned
  comparisons, slicing and widening. `SmtSolver` asserts formulas, checks
  them under assumptions with a conflict budget, and reads the values of
  a satisfying assignment.
- Checked answers: a satisfying assignment is confirmed by `Evaluation`,
  which computes a term's value from its meaning, and an "unsatisfiable"
  answer by replaying the SAT solver's proof.
- `BitBlaster`, which turns terms into clauses, for a caller that drives
  the SAT solver itself.
- Multiplication, unsigned and signed division and remainder, and the
  three shifts, with SMT-LIB's meanings for division by zero and for a
  shift by the width or more.
- `Rewriter`, which replaces a term by a simpler one with the same
  value, and `SolverOptions`: a solver rewrites formulas before turning
  them into clauses unless made with `{rewrites: false}`, and is checked
  unless made with `{isChecked: false}`.
- The rewriter decides an equality between two sums or products by
  multiplying both sides out as polynomials: `(x + 1) * y == x * y + y`
  and `(x / y) * y + x % y == x` are true without a search, at any
  width.
- `SmtLibWriter`, which writes formulas as an SMT-LIB 2 script for
  another solver to read.
- The `clauses` option of `SmtSolver`, and the matching argument of
  `BitBlaster`: a `Formula` of `zena-lang:sat` that is given a copy of
  every clause made, to write as a DIMACS file.
