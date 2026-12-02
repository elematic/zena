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
- `src/coverage.zena`: `clausesWithoutBody`, the clauses that are in the
  source of the files verified and in no body the verifier was handed.
- `src/main.zena`: the main library, which re-exports the others.
- `test-files/`: Zena programs the tests verify.
- `packages/cli/zena/verify.zena`, outside this package: the
  `zena verify` command, which runs a `Verifier` over the files it is
  given and prints the results.
- `dev/dump.zena`: prints the ZIR the verifier receives for a file,
  with the variable names of its values. Start here when the translation
  of a function looks wrong.

## How a body becomes formulas

The compiler's `compileForVerification`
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

In the verifier's compile, lowering makes every clause a check, `static`
and `debug` ones included: a condition, a `br_if`, and a block that
reports the failure. It records each in `IrSources.clauses`
(`IrClauseCheck`, `packages/compiler/src/lib/codegen/ir/ir.zena`): the
clause, the `br_if`, the block the `br_if` goes to when the condition
holds, and for an invariant its loop's header. The translation reads
the records (`#readClauseChecks`):

- the edge to the failing block is never followed;
- an `ensures` is recorded as a check with one question: a formula that
  is true when execution reaches the `br_if` with the condition false;
- an `invariant` is recorded as a check whose questions are made once
  every block is translated (next section);
- after an unmarked clause the condition is assumed, because the program
  checks it when it runs;
- after any other `ensures` or `invariant` the condition is assumed
  where the clause's own boolean variable is true
  (`ClauseCheck.established`), and that variable says "this clause is
  proved". No build checks a `static` clause and a release build does
  not check a `debug` one, so nothing may rest on one that is not
  proved;
- a `static requires` is assumed in the body: each caller has to prove
  it. (Checking that at the call is not built yet.) A `debug requires`
  is never assumed: a release build does not check it, and the
  function's own body cannot prove it.

`Verifier` then asks the solver each question of a check. A clause is
proved when every one is `Unsatisfiable`, and the first one with an
answer is the failure reported.

Each question is asked with the variables of the clauses proved so far
supposed true. A proof may need a clause that comes later in the body,
as one invariant of a loop may need another, so the clauses not yet
proved are asked about again while a round proves one. Nothing is
circular in that: a clause joins the supposed ones only after its own
proof, which used only clauses proved before it.

## How an invariant is proved

By induction over the turns of its loop (`#askAboutInvariants`). The
check sits where the loop is about to test its condition, and its
formulas are over the header's parameters, which stand for the loop's
variables at the start of any turn. There is a question for each edge
into the header: the check's failure, with the header's parameters
replaced by that edge's arguments (`Terms.substitute`).

- For an edge that enters the loop, that asks whether the invariant
  holds when the loop begins (`Stage.OnEntry`).
- For an edge that comes back, it asks whether a turn keeps it
  (`Stage.AfterTurn`). The edge's own formula says how the turn went.
  What is supposed of the turn's start is this invariant, and the
  loop's other invariants where the program checks them.

Four things this rests on:

- **The loop of a check is the one lowering recorded for it**
  (`IrClauseCheck.header`). With the wrong loop the questions would be
  about another header's edges and could all be `Unsatisfiable` for a
  false invariant. Lowering puts a loop's invariants first thing in its
  header, for all five kinds of loop, and a `continue` or a `for` loop's
  update comes back to the header, so every turn passes the check.
- **A loop's variable reaches a turn as a parameter of the header.** A
  variable that a closure captures and assigns lives in a heap cell
  instead. The verifier does not model the heap, so a read of it is an
  unknown, and an invariant about it is not proved.
- **Every variable belongs to the block that computes its value**
  (`#variableBlocks`), not to the block being translated when it was
  made: an unknown is made where a value is first read.
- **An unknown computed inside the loop is replaced by a new one** in a
  question (`#afterEdge`). The call that returned it in the turn before
  need not return the same in this turn. Left shared, a proof could rest
  on the two being equal. `test/verify_test.zena` checks this on
  `sampled`.

## Rules that keep it sound

- **Unknown means free.** Whatever the translation does not model has to
  be a new unknown, never a guess. A proof then holds whatever the
  unknown is. The cost is a clause reported as not proved. A report
  knows to say so when the question it answered mentions a variable
  that is not one of `Translation.arguments`.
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

`test/verify_test.zena` verifies `test-files/ensures.zena` and
`test-files/loops.zena` and checks each clause's verdict, and for
failures that the example really breaks the clause. A file is compiled
once and shared by the tests.

The test program links the whole compiler, so compiling it takes most
of a minute. Running it takes under a second.

To check a new example by hand, run `./target/release/zena verify -v`
on it, after `./target/release/zena build ./packages/cli:build` when
this package has changed, and `dev/dump.zena` to see the ZIR.
