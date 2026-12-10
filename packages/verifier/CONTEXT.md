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
- `src/writes.zena`: `WriteBounds`, which fields and module variables
  a call of each function may write, what it may read, and why.
- `src/constructors.zena`: `Constructors`, the functions that make
  each class's objects, for the classes whose constructors may be read
  for what every object of the class has.
- `src/effects.zena`: `effectsOf`, a function's bound as the four
  facts of the checker's purity analysis, and `describeCause`.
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
- `dev/effects.zena`: prints what each function of the files it is
  given does to the program's state, beside the checker's answer.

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
  it, which is asked at the call (see "How a call is read"). A `debug requires`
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

## When a failure is a real one

A question with an answer gives values that break the clause. Those
are the function's integer arguments, and often also values of things
the translation does not know: a field of an object the function was
handed, a call's result, which edge a cast took. A run may never see
the second kind, so the answer by itself shows nothing.

`Verifier.#isReal` asks a second question. With the arguments held at
the answer's values, can any values of the unknowns avoid the failure?
With no answer to that, every run with those arguments that gets to
the check fails there, and the result is exact (`ClauseResult.isExact`,
`canFail`). A question about the arguments alone needs no second one.

The unknowns of the second question have to be ones a run could have.
`Translator.#grant` keeps what is true of them in every run that gets
past a point, and each question takes what was granted before it
(`Question.granted`):

- an object just made is not null and is none of the older references
  (`#madeNew`);
- its fields hold what it was made with, where the translation
  supposes that (`#translateAllocation`, `#constructed`);
- a call that returned kept each `ensures` the translation supposes
  (`#readClauses`);
- an object whose field was read was made by a constructor of its
  class (`#supposeMade`). A view's facts of this kind are handed to
  the body the view is for (`supposedOfObjects`), and a question about
  a callee's `requires` takes them: the clause read the field, and
  without the fact the second question could be avoided by an object
  no constructor made. `overTheLimit` is the report that shows it.

What it rests on:

- **Only facts no run goes on without are granted.** A condition that
  narrows a path because the run would otherwise have stopped is not
  one: a divisor that was not zero, a callee's unmarked `requires`
  past the call, an unmarked clause of the body past its check. Whether
  a run gets past those is the question. Granting one would make "the
  run stops earlier" read as "the clause fails".
- **A question takes what was granted before it, never after.** What a
  call ensures is true of the runs that get past the call. A check
  before the call is reached by other runs too, the ones in which the
  call then throws. The fixture's `stopsLater` is called a real failure
  with the later facts granted, and is not one. The walk translates a
  block after every block that can run before it in a turn, so "before
  it in the walk" takes in every fact on a path to the question, and
  the others are about points such a path does not pass, where their
  `reached` is false. A question about a callee's `requires` takes what
  was granted before the call's own facts.
- **Each fact is also on its path** (`#grant` returns `reached` with
  the fact). So the values of the first answer make what is granted
  true, and the second question is not about an empty set of runs.
  `#isReal` checks that on the answer and calls the failure not real
  when it does not hold, as for an invariant's question, whose formula
  is rewritten for an edge and whose facts are not.
- **A clause's mark is held at the answer's value**, like an argument.
  With it true the path supposes the clause, and a run in which the
  clause is false is then no run of that path.
- **"Gets to the check" is part of the claim.** The translation follows
  a call as if it returns and does not model a cast that fails. A run
  in which a callee throws before the check does not fail the clause.
  That was so for a failure about the arguments alone too.

## What a report shows

`ClauseResult.describe` is the sentence `zena verify` prints. Besides
the arguments (`example`), a failure's result holds:

- **The fields the failure read as they were at the call** (`atCall`).
  `Translator.#noteRead` keeps a field read when its value is an
  element of a field's array at the entry, at a reference the function
  was handed or one read the same way (`#isOfCallState`), and when its
  source node is a path of names (`pathOf`): `this.count`,
  `holder.item.count`. The text is the source's, so a private field
  reads `this.#held` and not as the struct names it. A read after a
  write, after a call, or in a loop is of another array and is not
  kept: the report would call a later value the one at the call.
- **The same for a read in a callee's clause**, written as the caller
  writes it. The clause's path starts at one of the callee's names for
  its parameters, `this` among them. `#readClauses` pairs each with the
  caller's name for the argument (`#nameOf`: a variable that holds the
  value, or `this`), and the view hands each read back to the caller
  (`CalleeView.noteRead`), which spells the path from the caller's
  name: `this.#held` in `take`'s clause is `slot.#held` at
  `slot.take()`. An argument with no name of its own, such as one read
  out of a field, gives its reads no spelling, and they are not kept.
- **Which parameters have to be one object** (`sameObjects`). The
  solver makes two references equal as freely as not. So after an
  answer, `Verifier.#ask` looks for another with every object
  parameter of the question a different object, and uses it when there
  is one. Only when there is none does the report name the group, as
  in "counter and other the same object".
- **Whether the failure rests on the state at the call alone**
  (`restsOnCallState`): every unknown of the question is a reference
  parameter or a field's array at the entry (`Translation.callState`).
  A caller that brings that state about gets the failure, and the
  sentence says so in place of the list of what the verifier does not
  know. It is still no fault for an unmarked clause: whether an object
  can be in that state is not known without a clause that says so.

All of it is read from the first answer, before `#isReal` asks its
question, which replaces the answer.

A result also says which constructors were involved. "What a
constructor says of every object" below explains where the verifier
uses a constructor. The examples here are in
`test-files/constructors.zena`.

- **`ClauseResult.constructorsNeeded`: for a proved clause, the classes whose
  constructors the proof needs.** `Table.rowCount` returns `this.rows`
  and ensures `result >= 0`. That is true only because `Table`'s
  constructor has `requires (rows >= 0 ...)`. So the result lists
  `Table`, and the report ends "The proof needs the constructor of
  'Table' (line 11)."
- **How the verifier finds those classes.** For each class whose
  constructors it used in a function, the translation makes one
  boolean variable (`ClassFacts.enabled`, `Translator.#factsOf`). Every
  formula that comes from that class's constructors has the form "if
  the variable is true, then ...". When the verifier asks the solver
  about a clause, it tells the solver that all of these variables are
  true, so the verdicts are the same as they were without the
  variables. After a clause is proved, `Verifier.#findConstructorsNeeded`
  asks the solver about the same clause again, and this time tells it
  that one class's variable is false. That switches off everything
  the verifier knew from that class's constructors. If the solver can
  no longer prove the clause, the proof needs that class, and the
  class is added to `constructorsNeeded`.
- **A class is tested this way only if the solver used its variable
  in the first proof.** The verifier hands the solver a list of
  assumptions with each question, and the class variables are among
  them. After a proof, the solver lists the assumptions that the
  proof used (`SmtSolver.failedAssumptions`, kept in
  `Proof.assumptionsUsed`). A class whose variable is not in that
  list cannot matter, so the verifier asks no second question for it.

  The solver's list can be too long: it can contain an assumption
  that the proof could have done without. So being in the list does
  not show that a class is needed, and the verifier asks the second
  question for each class in the list. `tableRows` shows the
  difference between a constructor the verifier used and one a proof
  needs. It returns `table.rows` and ensures `result == table.rows`.
  The formulas for `table.rows` include what `Table`'s constructor
  guarantees, so the verifier used the constructor. The clause is
  proved with `Table`'s variable false as well, so
  `constructorsNeeded` is empty.

- **A clause can be proved from an earlier clause of the same
  function.** `tableCeiling` has `static ensures (result < 1000)`
  followed by `static ensures (result < 2000)`. Once the first is
  proved, the solver may assume it when proving the second. The first
  needs `Table`'s constructor. So when the verifier switches off
  `Table`'s constructor to test the second clause, it also stops the
  solver from assuming the first clause. Otherwise the second would
  still be proved from the first, and `constructorsNeeded` would wrongly be
  empty.
- **Two classes that are each enough are both left out.** Suppose a
  clause is true because of `Table`'s constructor, and separately
  true because of `Span`'s. With either one switched off, the other
  still proves the clause, so neither class is added to `constructorsNeeded`
  and the report says only "is proved." That fits what the list is
  for: an edit to one of those two constructors cannot undo this
  proof.
- **`ClauseResult.constructorsUsed`: for a clause that is not proved,
  the classes whose constructors the verifier had used** in the
  question for which the solver found the reported failure. These are
  the classes whose variable appears in that question's formula. The list is left empty for an exact
  failure (`isExact`, "When a failure is a real one"), whose report
  ends after the values, as in "It fails for n = -1.". The verifier
  has then shown that every call with those arguments fails, whatever
  the fields of the objects hold. What a constructor guarantees is
  about those fields, so the list would add nothing.
- **A constructor is printed as its line number.** When it is in a
  different file from the clause, the file's path is printed too
  (`#constructorsOf`).

A function's name is `displayName`'s: a method's is `Class.method`
with the class as the source names it. The compiler's own name has the
class's key, which ends in a number that differs between compiles.

## How an open operation is read

In a compile of libraries, lowering records each operation that a
client's class could change (`IrSources.members`, `IrSources.calls`,
`IrSources.equalities`, `IrSources.typeTests`; library-proofs.md, "Open
operations"). In another program the instructions of such an operation
are other instructions, so `Sites` (`src/writes.zena`) marks them, and
nothing reads them:

- **No instruction of an operation gets a term.** Its result is then an
  unknown where something reads it. A terminator among them is still
  followed, on a condition that is unknown, so both ways are taken.
- **A read forgets nothing.** A getter changes nothing unless it is
  declared `mutating` (pure-functions.md), which the checker does not
  enforce yet. Until it does, a proof in a library compile holds for
  the subclasses whose getters keep to that.
- **A write, and a call, forget every mutable field** at the
  operation's last instruction, and count as writing anything in the
  function's own bound.
- **A call's clauses are read as a direct callee's are**
  (`#translateOpenCall`), from the method the call names: an override
  may not add a `requires`, and it checks the clauses it takes on in
  its own body (contracts.md, "Methods without a body"). For an
  abstract method the method the call names is a vtable slot's stub
  with no node, and `#openCallee` finds the body made of its clauses
  through the class's member table (`MethodInfo.contractSource`).
- **An `==` on an open class, and a test or cast against an
  interface, are reads.** In this compile the first is identity when
  no class declares `operator ==`, and the second is answered from the
  classes that implement the interface here. A client's class can
  change both. Read from its instructions, `a == a` on an open class is
  proved to hold, which the fixture's `sameShape` shows it must not
  be. A cast's result is an unknown too, though it is the value cast:
  nothing reads a field through an interface.

A program's compile records none of these but its calls that go
through a class's vtable ("How a call is read"), and every class is as
the program has it.

A generic function or class arrives at a stand-in class for each type
parameter (`T$standIn`, library-proofs.md, "Stand-in type arguments"),
which is open, so a value of type `T` is read through the same
records. A test of such a value against a class, `value is Shape`, is
recorded as a type test too, and is a read whose result is not known:
the stand-in is no `Shape`, and a client can pass one. The fixture's
`eitherWay` is proved because both answers give its result, and
`neverShape` is the clause a reading of the stand-in's own answer
would prove. `displayName` gives such a function its declaration's
name.

## Records, and calls through an interface

Lowering records two more kinds of operation, in every compile for the
verifier and not only a compile of libraries. Neither is lowered
differently in another program. They are recorded because their
instructions, a vtable's slot read and a `call_ref`, do not say what
is read or called. `Sites` marks both, so none of their instructions
gets a term.

- **A record's field read** (`IrSources.recordReads`) is the element,
  at the record, of an array for every record's field of that name
  and width (`#translateRecordRead`, `#recordArray`). A record never
  changes, so the array is one unknown for the whole body, as an
  immutable field's is, and is part of `Translation.callState`. The
  name is the key, and not a `WasmField`, because the read goes
  through the record type's dispatch: which struct is behind it is not
  known where the read is.
- **A record's making** is a `struct_new` of a struct with no class and
  no interface. Each of its immutable named fields is granted to hold
  the value given, in the array of its name (`#translateAllocation`).
- **A fat pointer has the term of the object in it.** `iface_pack`
  wraps an object and `iface_instance` takes it back out (ir.md,
  "Interfaces"), so both give the term of their operand. That is how
  a read through a record's pointer finds what its struct was made
  with. Two pointers to one object are still two pointers, so a
  `ref_eq` with a pointer packed in the body gets no term, and a
  `ref_is_null` of one is false.
- **A call through an interface** (`IrSources.interfaceCalls`) is
  marked as a read when the member promises to change nothing
  (`promisesNoChange` in `src/writes.zena`): a method declared
  `readonly`, which the checker holds every implementation to, or a
  getter that is not `mutating`, which it does not hold them to yet.
  Any other is marked as a call, which forgets every field at its last
  instruction. For a member with overloads the declaration lowering
  records is the signature the call names, and its `readonly` and its
  clauses are what the checker holds a method that implements that
  signature to (`overloadsTakenBy`, checker/classes.zena). The
  fixture's `Dial` has one `readonly` signature and one that is not,
  and a clause on one of them.
- **Its clauses are read at its last instruction**
  (`#translateInterfaceCall`), when the member's declaration has a
  body made of them (next section): from the heap before that
  instruction to the heap after it, with the value held as the
  interface as the receiver. Without one the result is an unknown.

Getting `promisesNoChange` wrong in the direction of "changes nothing"
keeps a fact across a call that breaks it. The fixture's `bumps` is the
clause that would then be proved.

## How a call is read

A direct call (`IrOp.call` of a function whose body the verifier was
handed) is known by the callee's recorded clauses (`#translateCall`).
`Verifier` keeps every body it receives, of every library, and verifies
only when its results are asked for, so a callee's body is at hand
whichever arrived first.

A method without a body that has clauses arrives as a body made only of
them (`WasmFunction.isClauseOnly`, whose `node` is the declaration; ir.md
§4.2). Its return block is reached by no edge, so `receive` keeps it for
calls and does not verify it: its `ensures` would read as proved. Its
clauses are then not in `clausesSeen`, and a clause nothing else checks
is reported as not verified.

`Verifier` keeps these functions by their declaration's node id
(`#declared`), and a call that dispatches reads one as a callee's body:
a call through an interface by the declaration lowering recorded
(`IrInterfaceCallSite.declaration`), and a call of an abstract method
by the class's member table. Two things differ from a callee with a
body of its own:

- **No edge reaches its return block.** A view is given that block, so
  `#orderBlocks` walks it after the blocks the entry reaches, and
  `#translateBlock` translates it with no edge into it. After them,
  because an `ensures` reads the `old` values the entry made.
- **What is supposed rests on every implementation.** Each one checks
  the unmarked clauses it takes on, and its own verification reports
  the others. The fixture's `Leaky.level` is the implementation that
  breaks a clause, and is reported in its own body.

In a program's compile a call of a method that a subclass overrides is
a `call_ref` through the class's vtable, and lowering records it in
`IrSources.calls` as it does an open call, so it is read the same way:
by the clauses of the method it names. Each record also names the
declaration (`IrCallSite.declaration`), the abstract one for a slot's
stub, so the member-table lookup above can read that instead.

Lowering also tells the verifier which bodies it left out at a stand-in
and why (`leftOut`, kept in `leftOutBodies`): the construct and what it
does, as a phrase that follows "the body". `clausesWithoutBody` gives
each clause of such a function its record (`MissingClause.leftOut`),
and `zena verify` prints the phrase after the clause: "is not
verified: its function's body casts `value` to the class `Shape`".

The callee's body is translated once more for the call, as a
`CalleeView`: into the caller's `Terms`, with the callee's entry
parameters bound to the call's arguments and the one parameter of its
return block bound to the call's value. From the view's formulas:

- each `requires` of the callee is a `ClauseCheck` of the caller with
  one question at `Stage.AtCall`, and with the callee's name and the
  call's place for the report. Past the call an unmarked one is
  supposed, since the callee checks it, and any other once it is proved
  at this call;
- each unmarked or `static` `ensures` of the callee is supposed past
  the call. A `debug` one is not.

What this rests on:

- **A view's unknowns are the caller's.** Whatever the view does not
  know (a call in a clause, the callee's own body) becomes an
  unknown of the caller's block that holds the call (`makeUnknown`), so
  a call inside a loop gets new unknowns in each turn like any other
  value the loop computes.
- **The return block is taken as given.** In a view the block every
  return goes to is reached, and its parameters are the call's result
  or unknowns. What the body computes on the way there is not part of
  the contract, and using it would be reading the callee's body.
- **Arguments match parameters one to one** (ir.md), and a callee with
  several returned values, or one whose widths do not match, gets
  nothing bound: its clauses then say nothing about this call's values,
  which is safe.
- **A `static ensures` is supposed without knowing it was proved.** It
  is the callee's obligation, and the callee's own verification reports
  it. A build cannot have an unproved one.
- **A view sees no callees of its own.** A call inside a callee's
  clause is an unknown there.
- **A constructor's clause is about the object it made, which is not
  the return block's parameter.** In a constructor's body `this` is
  the value of its `struct_new`, and the clauses in the return block
  read that value. So for a class's constructor the view also binds
  the value every edge hands the return block, when a `struct_new`
  made it, to the call's value (`objectReturnedBy`), and
  `#referenceOf` reads a view's bound values. Without it the clause
  is about an unknown object and says nothing of the call's
  (`clampedValue` in the fixture). That the object returned is `this`
  is the language's rule for a constructor. What the `struct_new` was
  given is not read here: the view's entry block is translated and
  its facts dropped. For a field without `var` of a class of the files
  verified it is read where the field is read ("What a constructor
  says of every object"), which is what proves `clampedSmall`, and
  `probeCount` stays not proved. An extension class's constructor is
  left out: it returns the value of its `super(...)`, and cannot have
  an `ensures` yet.

The whole callee is translated for each call of it, which is simple and
costs a pass over the callee per call. Translating only the blocks its
clauses need is a later saving.

## How fields are read

A reference is a bit-vector of 32 bits (`REFERENCE_WIDTH`), with 0 for
null. Only equality is ever asked of one, so the width loses nothing. A
reference is kept apart from an integer (`#references`, `#bits`): a
report shows integers, and an example with a reference in it is not
exact, since the verifier cannot choose which objects exist.

A field is an array from reference to value (`zena-lang:smt`,
`Sort.array`), keyed by its `WasmField`, which a class and its
subclasses share. The fields a body names are numbered before the walk
(`#collectState`), with those of the callees whose clauses it reads,
and `#heap` holds each one's array where the walk has got to.

- **An immutable field has one array for the whole body**, an unknown.
  Nothing changes it.
- **A mutable field's array is an unknown at the entry**, and a
  `struct_set` replaces it by a `store`. The solver then handles two
  names for one object: a read through another reference gives the
  stored value where the references are equal.
- **Every edge carries the heap of the block it leaves**
  (`#edgeHeaps`). A block starts with the heap of the edge taken, an
  `ifThenElse` over the edges' formulas where the arrays differ, as a
  block parameter is over the edges' arguments (`#enterHeap`).
- **A loop header starts the fields the loop may write with new
  unknowns** (`#loopWrites`), recorded in `Loop.heapVariables`. In an
  invariant's question they are replaced by the arrays the edge arrives
  with (`#afterEdge`), as the header's parameters are by the edge's
  arguments. A field the loop does not write keeps its array. Getting
  `#loopWrites` wrong in the direction of "not written" would let a
  fact about a field survive a loop that changes it: every instruction
  that changes `#heap` has to be listed there too.
- **A call forgets the mutable fields in its callee's bound**
  (`#forgetHeap`, `#boundOf`), or every one when the callee has none.
  An edge taken after code this body does not hold forgets them all:
  the catch of a `try_br`, and the edge out of a `yield_` or an
  `await_`.
- **A callee's view gets two heaps**: the caller's at the call for its
  entry, and the forgotten one for its return block. Its `requires` and
  its `old` values are computed in the first, and its `ensures` in the
  second. The callee's own writes in between are translated and not
  used, like everything else on the way to its return block.
- **A `struct_new` gives a new unknown reference**, with its mutable
  fields stored and its immutable fields supposed. It is not null and
  is none of the references the translation has a term for by then
  (`#madeNew`), and the same holds for what a constructor call
  returns. The terms are read from `#references` before the new one is
  made. That is sound for a term of a block on another path, which
  stands for nothing on this path and may take any value, and for a
  loop: in a turn, the header's parameter holds an object of an earlier
  turn, and a question about the next turn replaces this turn's object
  by a new unknown (`#afterEdge`), so "the new object is not the
  header's" becomes "the next turn's object is not this turn's". A
  reference read after the allocation is not in the list, and has to
  stay out: it may be the new object, read back out of a field
  (`sameThroughAField` in the fixture).

- **After a call of a constructor, the value of each field that the
  constructor stores a parameter in is known** (`#constructed`). After
  `new Counter(3)`, with the
  constructor `new(this.count)` or `new(count: i32) : count = count`,
  the object's `count` is 3. `#constructed` looks at the constructor's
  source node (`WasmFunction.node`) for a parameter written `this.x`
  and for an initializer-list entry that stores a parameter unchanged
  (`x = x`). It does not read the statements of the constructor's
  body.

  `#constructed` does this only when the class is in a file being
  verified (`Translator.#isVerified`). `zena verify` verifies the
  files of one package, so a class of another package is in a file
  that is not being verified. For such a class `#constructed` adds one
  fact and nothing about the fields. The fact is that the object
  `new` returned is a different object from every object that the
  function being verified already had a reference to (`#madeNew`).
  The reason is in docs/design/verifier.md, "Facts across a package
  boundary": a constructor's contract is its parameters and its
  clauses, and which field it stores a parameter in is neither. What
  such an object's fields hold is known only from the constructor's
  `ensures` clauses ("How a call is read").

  The tests stand in for two packages with two files:
  `constructors-client.zena` is verified without `constructors.zena`,
  whose classes it uses. `gaugeLevel` (the class stores the parameter
  with an initializer-list entry) and `markAt` (a `this.` parameter)
  are then not proved, and `pinAt` (the constructor has an `ensures`)
  is proved.

  One exception: for `new FixedArray<T>(n, v)`, `#arrayConstructed`
  still looks at how the array class's constructor is written, though
  the standard library is another package (#1607).

  An immutable field holds the argument for as long as the object
  lives, so its value is always known. There are two cases where a
  field's value is not known. Each has functions in
  `test-files/constructors.zena` whose `ensures` clause is untrue, and
  which the verifier would wrongly prove without the limit.

  - **A `var` field, unless the constructor has no body and the class
    has no superclass.** In Zena a constructor sets its fields first,
    then runs the superclass's constructor, then its own body
    (`new(w: f64) : width = w, super(w) { ... }`). So code can run
    after the field is set and assign it again: the constructor's own
    body, or the superclass's constructor, whose body may call a
    method that the subclass overrides. The functions are
    `doubledValue` and `taggedCount`.
  - **A field with two entries in the initializer list**
    (`settersOf`). Take `new(this.width, scale: i32) : width = width * scale`.
    In the syntax tree the `this.width` parameter is itself an entry
    `width = width`, placed before the written entries. The written
    entry `width = width * scale` runs after it, so the field ends up
    holding `width * scale` and not the argument. The checker accepts
    two entries for one field (#1619). The functions are `scaledWidth`
    and `twiceFirst`.

## What a constructor says of every object

An object a function did not make was still made by a constructor of
its class (docs/design/class-invariants.md, "Facts from
constructors"). `test-files/constructors.zena` has a clause for each
point below.

- **A constructor is read as the function it is lowered to.** The
  function takes the constructor's arguments, checks its `requires`,
  computes each field's value and makes the object with one
  `struct_new` (`Maker.allocation`). `Constructors`
  (`src/constructors.zena`) finds these functions by a class's
  struct. Nothing is read from the source, so an entry of the
  initializer list that replaces what a `this.` parameter gave is read
  as what it is.
- **At a `struct_get`, the object read is supposed made**
  (`#supposeMade`): by a constructor of the class of the struct the
  read names, and of each struct above it. A subclass's function runs
  the superclass's checks and initializers through `<ctor-init>`,
  lowered from the same declaration, so the superclass's function
  speaks for a subclass's object too. A read is where the fact is
  wanted, and an object nothing reads costs nothing.
- **"Made by a constructor" is a view of its function**
  (`#pastAllocation`): the body translated as a callee's is, with the
  value of the `struct_new` bound to the object, and the formula for
  going on past that instruction taken (`Translator.watch`). The
  `requires` checks on the way narrow it: an unmarked one is supposed
  and a `debug` one is not, as in any body. The allocation gives each
  immutable field its operand (`#translateAllocation`). A class with
  several constructors gets the "or" of their formulas.
- **Two things the function shows are not true of a subclass's
  object**, and the view leaves them out (`Translator.watch`). Its
  `struct_new` stores the class's own vtable, and a subclass's object
  has another. And a `static requires` is every caller's to prove,
  while the constructor the compiler makes for a subclass that
  declares none is a caller nothing asks (#1627): the clause is
  supposed for a `final` class only (`Maker.takesStatic`).
  `positiveN` is the false clause proved without that, and `strictN`
  the one a `final` class still gets.
- **The view starts from a state of unknowns** (an empty `State`).
  The constructor ran earlier, so a mutable field, a module variable
  that can change or an array's element it read is unknown, and its
  own list of `Fill`s is dropped. What never changes is the caller's:
  immutable fields' arrays, lengths, a module `let` given a literal.
  `slotUnderLimit` is the false clause proved if the module variable
  were read as it is now.
- **An argument stored as it is in an immutable field is bound to the
  field's read**, and gets no unknown. `rows * columns` in an
  initializer is then the term a clause's `this.rows * this.columns`
  is. With an unknown for each argument the solver has to find that
  two multipliers of equal numbers agree, and gave up on
  `Table.size`.
- **The view is given the bodies of the compile**, so a call in an
  initializer is known by its callee's clauses and
  `new FixedArray<T>(n, v)` by its length. It asks for no facts from
  constructors itself (`CalleeView.madeBy` answers true), which ends
  the reading for a class whose initializer reads another object of
  the class.
- **An object's formula is made once for a body** (`#madeBy`,
  `#made`) and granted in each block that reads a field of the
  object. A clause view asks its caller for it. One set of unknowns
  for the constructor's arguments does for every read, since the term
  is one object in a run. For a loop, see the comment on `#madeBy`:
  a formula the header's check rests on, about an object of the loop,
  was made in the header, so `#afterEdge` rewrites its unknowns with
  the object's. `widest` is the clause for an object that a loop's
  variable holds.
- **Which classes are read is `Constructors`' to say**, and its file
  comment lists the conditions: the function of every constructor is
  at hand; no `struct_new` of the struct, or of one under it, is
  outside those functions, and no function without a body here
  returns one; the class has a field; the class is not generic and no
  extension class; and the class is in a file being verified
  (`Verifier.includes`), which is the rule of
  docs/design/verifier.md, "Facts across a package boundary". Getting
  one wrong in the direction of "read" supposes a fact of an object
  that does not have it. `taggedN`, `wideWidth` and the test of
  `constructors-client.zena` are the clauses for the last three.
- **A constructor the compiler makes has no function here** (#1627):
  a case class's own, the one of a class that declares none, and the
  one a subclass that declares none gets from its superclass. Such a
  class is not read. The constructors counted are the checker's
  (`ClassType.constructors`), which has the compiler's too, and not
  the declaration's: `Cell` declares one constructor and has two, and
  `cellRow` is the false clause proved by counting the declaration's.
  `presetN` is true and not proved.
- **Two of the conditions have no clause that fails without them.**
  A type test is lowered to `ref.test`, so nothing the translation
  reads gets to the vtable field, and a class with no field has no
  other read. `sameMark` and `rootIsMarked` are there for when one
  does.
- **The object is not one of the references its constructor read**
  (`#madeNew` in the view). They were there before it was. So a field
  without `var` does not hold its own object (`linkIsAnother`).

Not done: the relation between a subclass's `super(...)` arguments
and the superclass's fields (the value comes back through `mv.get`,
which has no term), and a report that says why the verifier did not
use a class's constructors.

## How arrays are read

`FixedArray<T>` and `ImmutableArray<T>` are WebAssembly arrays, so
their operations are instructions: `array_len`, `array_get`,
`array_set`, and `array_new_fixed` for a literal.
`test-files/arrays.zena` has a clause for each point below.

- **A length is the element, at the array, of one array of lengths**
  (`#lengthsArray`), an unknown for the whole body, as an immutable
  field's array is: a length never changes. It is granted to be at
  least zero as an `i32` (`#grantLength`), which rests on no array
  having 2^31 elements (verifier.md, "What is trusted").
- **The elements of an array type are one array from a key to an
  element** (`#elementsSort`), and the key is the array's reference
  above the index (`#elementKey`). The solver's arrays have one index,
  so two are made one.
- **An array type whose elements can be assigned has a place in the
  heap** after the module variables (`#arrays`, `#elementSlotOf`), per
  `WasmArray`: such a type has no subtype, so arrays of two types are
  two arrays. An `array_set` replaces it by a `store`.
- **An array type whose elements cannot be assigned shares one array
  per element width** (`#immutableElementsOf`), which nothing stores
  into and no call forgets.
- **Past a read or a write the index is in bounds**
  (`#pastElementAccess`): the instruction traps otherwise. The
  comparison is unsigned, as WebAssembly's is, and with the length at
  least zero it gives `i >= 0 && i < length`.
- **A new array is a new reference** (`#translateArrayAllocation`,
  `#madeNew`) with its length granted. A literal's elements are
  stored, or granted for an immutable type, which is sound because the
  array is new.
- **"Every element is the value" is said one index at a time.** The
  solver has no array that holds one value everywhere and no
  quantifier. So an array made with one value is kept (`Fill`,
  `#noteFill`): the array, the value, and the type's elements as they
  were when it was made. Each later read of an element of that type,
  at index `i`, grants that those elements held the value at the array
  and `i` (`#grantFills`). A read of the new array then finds the
  value under the stores made since, and a read of another array is
  not touched. A callee's view shares its caller's list. Said of too
  much, this proves the fixture's `filledWithAnother` or
  `filledIsOverwritten`, which are false.
- **A call forgets an array type's elements whole** when its callee's
  bound says it may write an element of an array of that type
  (`#mayWriteElements`): any array, or the ones handed over as some of
  its parameters, whose types the arguments have. Which elements are
  written is not kept, so there is nothing like `#writtenAt` here.
  `array_copy` forgets its destination's type the same way.
- **`#loopWrites` lists `array_set`, `array_copy` and
  `array_new_fixed`**, each of which changes `#heap`.
- **`new FixedArray<T>(n, v)` is a call** of the class's constructor,
  whose body is the `array_new`. It is known by the constructor's
  declaration, `new(length, value) : super(__array_new(length, value))`
  with no body (`arrayConstructorOf`, `#arrayConstructed`), as a
  class's constructor is by its parameters and initializer list: the
  result is new, has that length, and is a `Fill` of that value. The
  callee's body is looked at for one thing, that the `__array_new` is
  the compiler's and not a function of the program with that name
  (`makesArrayAs`). An extension class is told from a class by
  `ClassType.isExtension`: its constructor's function has a struct
  too.

## How module variables are read

A module variable is a `WasmGlobal`, read by `global_get` and assigned
by `global_set`. A mutable one has a place in `#heap` after the fields
(`#slotOf`), which holds its value where the walk has got to, so
everything above about a mutable field's array holds for it: an unknown
at the entry, the value of the edge taken at a join, a new unknown at
the header of a loop that may assign it, and a new unknown after a call
whose bound names it. `test-files/globals.zena` has a clause for each.

- **A `global_set` replaces the value**, and a `global_get` gives the
  value the heap has (`#translateGlobalWrite`, `#translateGlobalRead`).
  No array is needed: a module variable is one place, so nothing else
  names it.
- **A global that WebAssembly declares immutable has one unknown for
  the whole body** (`#immutableGlobal`), as an immutable field has one
  array.
- **A module `let` given a literal is the literal** (`canChange`, and
  `constantOf` in the compiler's `codegen/verification.zena`). Every
  module variable is a mutable global in WebAssembly, so the compiler
  marks the ones the source cannot assign (`WasmGlobal.isLetBinding`).
  Only an integer or boolean literal is the global's own initializer.
  Start code sets any other, so a function that runs before it reads
  the type's default, and such a `let` is read as a `var` is. Reading
  it as fixed would also be wrong for an `async` function that start
  code begins and that goes on after it. The fixture's
  `computedIsNotKnown` and `negativeIsNotKnown` are the clauses a
  wider rule would prove.
- **A callee's view gets the caller's values** with the fields' arrays
  (`State`), before the call and after it.
- **A read in the body is kept for reports** under the name the source
  reads the variable by (`#bindGlobalRead`), when its value is the one
  at the call. A read in a callee's clause is not: the callee's name
  for a module variable need not be one the caller can write.
- **A reference read out of a module variable** is in the list a new
  object differs from only when it was read before the allocation, as
  for a field. `newMayBeCurrent` is the false clause a wider rule
  would prove.

## What a call may write

`src/writes.zena` gives each function of the compile a `WriteBound`,
from the bodies `Verifier` kept. It is computed once, when the results
are first asked for, since a bound takes in the bounds of the functions
its function calls and every body has to be at hand.

- **A body's own writes are its `struct_set`s and its `global_set`s.**
  An allocation is no write to an object that was there. A module
  variable is in a set or not (`StateSet.hasGlobal`): there is no
  "of which object" to keep.
- **A write is kept with where it happens** (`FieldPlaces`,
  `originOf`). The object written is one of the function's entry
  parameters, seen through casts; or an object the body made, by a
  `struct_new`, an array allocation or a constructor call; or anything
  else. A write to an
  object the body made is left out of the bound: no caller has a
  reference to it when it calls. A write through anything else, such
  as a reference read out of a field or a block parameter that joins
  two values, may be to any object. A wrong "this is an entry
  parameter" or "the body made this" is unsound: the fixture's
  `writesInside` is the clause that would then be proved.
- **A callee's write to its parameter is the caller's write to the
  argument** (`CallSite.origins`): the caller's own parameter, an
  object the caller made, or any object.
- **In the caller's formulas** (`Translator.#writtenAt`) a field
  written only of the objects handed over keeps its array, with an
  unknown value stored at each of those arguments. Reads through other
  references then see the old value exactly when they are other
  objects.
- **A bound has two sets.** `returning` is what the function may have
  written when it returns, and is what a caller forgets after a call.
  It leaves out the blocks that cannot reach a return, such as the one
  that reports a failed clause, whose call of the runtime would
  otherwise make every function with a clause write everything.
  `leaving` is what it may have written when it returns or throws.
- **A function that catches takes its callees' `leaving` sets.** It
  goes on, and returns, after a callee wrote and then threw. The
  fixture's `afterACatch` is a false clause that is proved without
  this.
- **Unknown code writes anything**: a `call_ref`, and a call of a
  function with no body among the ones the compile lowered. The one
  exception is a helper the compiler makes and marks as changing
  nothing (`WasmFunction.isInertHelper`): `get_string_literal`, which
  every string literal calls. It gets an empty bound. Without it a
  string literal forgets every field (`literalKeeps` in the fixture).
- **The sets only grow**, so taking callees' bounds in until nothing
  changes ends, also for functions that call each other.

## What a function does to the state

A bound holds more than the verifier's formulas use, for
`src/effects.zena`, which reads a bound as the four facts the
checker's purity analysis keeps (docs/design/unit-analysis.md,
"Effects on ZIR beside the checker's"). Nothing rests on them yet.

- **A set also holds the elements of arrays and linear memory**
  (`StateSet.elements`, `memoryCause`). Elements are kept with of
  which array, as a field is with of which object. The translation
  has no model of either, so it reads neither.
- **`WriteBound.reads` is what a function may read** of state that can
  change and was there at the call: a mutable field, a module variable
  that can change (`canChange`), an element of an array whose type
  lets one be assigned. It follows callees as the writes do. A read of
  an open member, and a call through an interface of a member that
  promises to change nothing, may read anything (`Sites.endsARead`).
- **`WriteBound.suspends`** is set by an `await_` or a `yield_`, in the
  body or in a callee.
- **Everything in a set has its `Cause`**: the instruction that put it
  there, and for a call the cause it has in the callee's set. A cause
  is made when a thing is first added, from the cause the callee's
  set has by then, so a chain ends at an instruction that writes or
  reads and never goes round. `describeCause` writes one as "calls
  'bump', which assigns the module variable 'count'".
- **`dev/effects.zena`** prints both analyses' facts for the functions
  of the files it is given, and counts where they differ. Run it
  after a change here: a function only the checker says changes
  something would be a hole in the bounds.

A bound comes from a body and not from a declaration. A proof can then
rest on the body of another function, and an edit there can undo it.
verifier.md accepts that for a call of one known function. A call
that dispatches needs a declared bound, which is the `readonly` of
pure-functions.md and is not built.

Whether a field is mutable is the WebAssembly struct field's mutability
(`WasmField.isMutable`). That an immutable one never changes then rests
on WebAssembly's validation, which rejects a `struct.set` of it, and
not on how the compiler chose.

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
  says so unless the failure is the same whatever the unknowns are
  ("When a failure is a real one").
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
