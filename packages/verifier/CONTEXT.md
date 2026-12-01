# The Verifier (For AI Agents)

`packages/verifier` is the package `zena-lang:verifier`: the static
verifier of `docs/design/verifier.md`, in its first version. It takes
the ZIR the compiler lowers for a function, turns it into formulas, and
asks the solver of `packages/smt` whether a clause can fail.

The package depends on the compiler and is not part of it. The compiler
is built by the bootstrap, an older compiler, and the solver's packages
use the language as it is now.

## Layout

- `src/translate.zena`: `translate`, a body as formulas. A formula per
  block for "execution reaches here", a term per integer value, and the
  list of clause checks found.
- `src/verify.zena`: `Verifier`, the `LoweredBodySink` that translates
  each body it is handed and asks the solver about each check, and
  `ClauseResult`, what it found.
- `src/main.zena`: the main library, which re-exports the others.
- `test-files/`: Zena programs the tests verify.
- `packages/cli/zena/verify.zena`, outside this package: the
  `zena verify` command, which runs a `Verifier` over the files it is
  given and prints the results.
- `dev/dump.zena`: prints the ZIR the verifier receives for a file,
  with the variable names of its values. Start here when the translation
  of a function looks wrong.

## How a body becomes formulas

The compiler's `lowerForVerification`
(`packages/compiler/src/lib/codegen/verification.zena`, ir.md §4.2)
hands over each function's ZIR before any pass has run, with
`IrBody.sources`: the source node each instruction came from, and the
variables each value belongs to.

- **Blocks are walked from the entry**, each after every block with an
  edge to it. A block's formula is the "or" of its incoming edges'
  formulas, and an edge's formula is its source block's formula at the
  branch, "and" the branch's condition for that edge.
- **A block parameter** is the argument of the edge that was taken: a
  chain of `ifThenElse` over the incoming edges' formulas.
- **An edge back to a block still being walked** marks a loop header.
  A header's parameters are new unknowns and its formula comes from the
  edges that enter the loop: this is "the loop has run any number of
  times".
- **A value of type `i32` has two views**: a bit-vector, and a boolean
  when a comparison made it. `#truthOf` and `#bitsOf` convert on demand,
  so `br_if` on a comparison uses the comparison itself.
- **An instruction the translation does not know** makes no term. Its
  value becomes a new unknown where something reads it.
- **An instruction that traps for some operands** narrows the formula
  for what follows it: past a division, the divisor was not zero.

## How a clause is found

Lowering compiles a checked clause to a condition, a `br_if`, and a
block that calls `$contractFailed`. The `br_if`'s source node is the
`ContractClause`. The translation recognizes that shape:

- the edge to the failing block is never followed;
- an `ensures` is recorded as a check: the formula for reaching the
  `br_if`, and the formula for the condition;
- after an unmarked clause the condition is assumed, because the program
  checks it when it runs. After a `debug` one nothing is assumed,
  because a release build does not check it.

`Verifier` then asks the solver for values that reach the check with
the condition false. `Unsatisfiable` proves the clause.

This shape is temporary. Lowering is to get clause operations of its
own (the design's "open ZIR"), which will carry `static` clauses and the
clauses at call sites, and the recognizer above goes away when it does.

## Rules that keep it sound

- **Unknown means free.** Whatever the translation does not model has to
  be a new unknown, never a guess. A proof then holds whatever the
  unknown is. The cost is a clause reported as not proved, and
  `Translation.unknownCount` is how a report knows to say so.
- **Exactly one edge out of a block is taken.** A branch the translation
  cannot read gets an unknown boolean per edge
  (`#translateUnknownBranch`). Giving both edges the block's own formula
  would let a parameter at the join silently take the first edge's
  argument on every path.
- **Machine semantics, written out.** ZIR's shifts take their amount
  modulo the width, and its divisions trap. Terms follow SMT-LIB, where
  a shift past the width gives zero and division by zero has a value.
  The translation masks the amount and narrows the path. Do the same
  for any operation whose two meanings differ.
- **Instructions are matched by name.** `operationOf` lists each `IrOp`
  it knows. Do not compute an operation from an op's position in the
  enum: a reordering there would change what the verifier proves, and
  nothing would fail.

## Testing

`test/verify_test.zena` verifies `test-files/ensures.zena` and checks
each function's verdict, and for failures that the example really
breaks the clause. A file is compiled once and shared by the tests.

The test program links the whole compiler, so compiling it takes most
of a minute. Running it takes under a second.

To check a new example by hand, run `./target/release/zena verify -v`
on it, after `./target/release/zena build ./packages/cli:build` when
this package has changed, and `dev/dump.zena` to see the ZIR.
