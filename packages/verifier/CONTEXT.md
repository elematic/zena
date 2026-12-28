# The Verifier (For AI Agents)

`packages/verifier` is the package `zena-lang:verifier`: the static
verifier of `docs/design/verifier.md`, in its first version. It takes
the ZIR the compiler lowers for a function, turns it into formulas, and
asks the solver of `packages/smt` whether a clause can fail.

The package depends on the compiler and is not part of it. The compiler
is built by the bootstrap, an older compiler, and the solver's packages
use the language as it is now.

## Layout

- `src/translate.zena`: `translate`, an `OpenBody` as formulas. A formula per
  block for "execution reaches here", a term per integer or reference value,
  and the list of clause checks found.
- `src/open-ir-helpers.zena`: pre-reachability Open ZIR helpers (semantic
  type width classification, canonical field/global/array keys, and uniform
  Open ZIR instruction and call resolution), strictly free of `wasm.zena`
  and `wasm-module.zena` imports.
- `src/verify.zena`: `Verifier`, which runs directly over an `OpenProgram`
  (`verifyProgram`), runs `OpenValueAnalysis` pre-filtering, translates each
  `OpenBody`, asks the solver about each check, and produces `ClauseResult`s.
- `src/constructors.zena`: `Constructors`, the Open ZIR constructor functions
  that make each class's objects (for facts every object of a class has) and
  lazily lowered per-class invariant bodies (`lowerInvariantClauseToOpenIr`).
- `src/coverage.zena`: `clausesWithoutBody`, the clauses that are in the
  source of the files verified and in no body the verifier was handed.
- `src/boundary.zena`: `Boundary`, which functions code outside the
  files verified cannot call.
- `src/proofs.zena`: source-hashed `zena-proofs.json` proof records
  (`ProofRecord`, `ProofStore`, `normalizeSource`, `proofHashFor`,
  `buildProofRecord`, `parseProofRecord`, `stringifyProofRecord`,
  `hasSpecClauses`).
- `src/report.zena`: verification coverage reports (`VerificationReport`,
  `computeReport`, `emptyReport`, `formatReportText`, `formatReportJson`)
  reporting SPARK Silver safety obligations, prover breakdown, analysis
  reach, and informational public API specification coverage.
- `src/main.zena`: the main library, which re-exports the others (including
  `OpenWriteBounds`, `openEffectsOf`, and `describeOpenCause` from the
  compiler's `codegen/ir/open-writes` and `codegen/ir/open-effects`).
- `test-files/`: Zena programs the tests verify.
- `packages/cli/zena/verify.zena`, outside this package: the
  `zena check --verify` command and `zena build --verify` pre-reachability
  verifier hook, which run a `Verifier` directly over an `OpenProgram` and
  print the results.
- `dev/dump.zena`: prints the Open ZIR (`printOpenBody`) the verifier
  receives for a file, with the variable names of its values and the file
  the compiler records each function in. Start here when the translation
  of a function looks wrong.
- `dev/effects.zena`: prints what each function of the files it is
  given does to the program's state (`OpenWriteBounds` / `openEffectsOf`).

## How a body becomes formulas

`OpenProgram` (`packages/compiler/src/lib/codegen/ir/open-program.zena`)
collects declarations (`collectOpenProgramUnits` for `check --verify`,
`collectReachableOpenProgram` for `build --verify`) and lowers each function
once to pre-reachability Open ZIR (`OpenBody` with `OpenSources`: the source
node each instruction came from and the variables each value belongs to).
Read/write bounds come from `OpenWriteBounds` (`open-writes.zena`), effect
summaries from `openEffectsOf` (`open-effects.zena`), and abstract-interpretation
pre-filtering from `OpenValueAnalysis` (`open-value-analysis.zena`).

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
- a cast to a refinement type is such a check, of the type's `where`
  clause (`ContractKind.Where`), in the function that has the cast.
  Its result is never a fault (`ClauseResult.isCast`): the cast is how
  the program asks whether the value passes. `test-files/casts.zena`
  has the cases. The clause is written at the type, so lowering
  records the cast with the check, as what the condition is checked of
  (`IrClauseCheck.subject`), and the result is placed at the cast
  (`ClauseCheck.site`);
- a `where` clause's check of anything but a cast is what a refinement
  type says of a value (`IrClauseCheck.isFact`): its subject is a
  parameter or an expression. In this compile alone, lowering emits
  the conditions of
  each parameter of a refinement type at the function's entry, and of
  each value of one after the expression that gives it: a call, a
  read of a field, an element or a variable, an `if`
  (`lowerRefinementFact`; refinement-types.md, "The verifier's
  obligations", says which expressions are left out). So a fact can
  sit anywhere in a body, a loop's header included, between the
  header's parameters and the loop's test.
  `test-files/refinement-values.zena` has the cases, `countToPort`
  the one for a header. Such a check is no `ClauseCheck` and
  gets no question: the path past it has its condition
  (`#translateBranch`), as the path past an unmarked `requires` has,
  since a value has the type only after a cast, a test or the checker
  found that it passes, and the condition reads nothing that can
  change. The condition is not granted ("When a failure is a real
  one"). `Digit`'s condition calls `isBelowTen`. Where that body is
  not read, a granted condition would make the call's unknown result
  true for any argument, and `belowTen` would be a fault for
  `n = 18`, which is no `Digit`. A call in the condition is a call of
  the body, so a clause that rests on the condition can have the
  callee's body read. `test-files/refinement-parameters.zena` has the
  cases. What the condition rests on at a call from a host is #1727;
- after any other `ensures` or `invariant` the condition is assumed
  where the clause's own boolean variable is true
  (`ClauseCheck.established`), and that variable says "this clause is
  proved". No build checks a `spec` clause and a release build does
  not check a `debug` one, so nothing may rest on one that is not
  proved;
- a `spec requires` is assumed in the body: each caller has to prove
  it, which is asked at the call (see "How a call is read"). A `debug requires`
  is never assumed: a release build does not check it, and the
  function's own body cannot prove it.

**A clause that the program may not run has to have a value**
(`ClauseFormula`, `#translateBranch`). An instruction that traps
narrows the path past it ("How a body becomes formulas"), and so does
a call whose body is read. For an unmarked clause that is right: the
program computes the condition, and a run stops where the computing
traps. No build computes the condition of a `spec` clause, and a
release build computes no `debug` one. `test-files/static.zena` has
`share`, with `spec requires (div(total, n) >= 0)`: a call with `n`
0 goes on into the body. So for a `static` or `debug` clause:

- **The question is asked of the path to the check's first
  instruction** (`IrClauseCheck.first`, kept in `#clauseBegan`), and
  the clause holds when the path gets to the `br_if` with the
  condition true. `sharedByNone` calls `share(10, 0)`, and the clause
  is reported there as failing every time. With the path to the
  `br_if` in the question, no run with `n` 0 gets to the check, and
  the clause is proved.
- **The path past a clause that is not supposed goes on from the
  first instruction**, without what the condition's instructions
  narrowed. `afterDebug` has `debug requires (div(10, n) > 0)` and
  `ensures (result != 0)`, which is false in a release build.
  `afterDebugLoop` is the same for an invariant.
- **A `spec requires` is supposed with its path**: every caller
  proved that the computing gets to the `br_if`, so `share` is proved
  to return a number that is not 0.
- **An `old(e)` of such an `ensures` is handled the same way**
  (`OldValue`). Lowering computes `e` at the function's entry
  (`IrSources.olds`). The path past those instructions goes on from
  where they start (`#pastOld`), and that their computing gets to its
  end is part of what the clause has to hold. `afterOld` is the
  fixture's. Lowering records an `old(e)` by its node and not by its
  clause, so `#readClauseChecks` finds the clause by walking each
  condition as lowering does.

- **The question supposes every fact that is true whether or not the
  condition is computed** (`#supposed`). Only what can stop the
  computing has to be shown. Everything that `#grant` keeps is such a
  fact ("When a failure is a real one"): a length is not negative, a
  new object is none of the older ones, a call that returned kept its
  callee's `ensures`. `lengthIsNatural` has
  `spec ensures (values.length >= 0)` and `halfIsBounded` has
  `spec ensures (half(n) <= 1000)`, where `half` ensures that. Both
  were not proved while the question had only the path to the check's
  first instruction. The facts wanted are the ones kept since that
  instruction (`#supposedInClause`), and for an `old(e)` the ones kept
  while `e` was computed (`OldValue.supposed`): the path to the first
  instruction has the earlier ones already.
- **That a call whose body was read returned is granted and is not
  such a fact** (`#keepSupposed`, `#readBody`). `alwaysPositive` has
  `spec ensures (positive(n))`, and `positive` throws unless
  `n > 0`. With the fact supposed, the clause is proved by reading the
  body of `positive`.
- **A value whose type has no null is not null**
  (`#pastNullCheck`), which WebAssembly's validation holds every
  instruction to. A read of a field, a length or an element still
  narrows the path by "the reference is not null". For a value of
  such a type that is also supposed, and `lengthIsNatural` needs it:
  `values` is a parameter of type `FixedArray<i32>`. The fact is
  granted too ("When a failure is a real one").
- **A `ref_as_non_null`, and a `ref_cast` to a type without null,
  narrow the path by "the reference is not null"**, as the
  instructions trap otherwise. A cast that fails because the object
  is of another class is still not modelled.

A call in a condition whose body is not read is taken to return, as a
call anywhere is.

`Verifier` then asks the solver each question of a check. A clause is
proved when every one is `Unsatisfiable`, and the first one with an
answer is the failure reported.

Each question is asked with the variables of the clauses proved so far
supposed true. A proof may need a clause that comes later in the body,
as one invariant of a loop may need another, so the clauses not yet
proved are asked about again while a round proves one. Nothing is
circular in that: a clause joins the supposed ones only after its own
proof, which used only clauses proved before it.

The first question about a clause also supposes the facts that the
translation proposed for the body's loops, which no clause states.
"Facts proposed for a loop" says when a proof may rest on one.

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
  supposes that (`#translateAllocation`);
- what a callee's body granted, when the body is read for the call
  (`#readBody`), and that the body returned: the formula for "the
  translation of that body got to a `ret`" (`#translateCall`; "How a
  callee's body is read");
- a call that returned kept each `ensures` the translation supposes
  (`#readClauses`);
- a value whose type has no null is not null, where an instruction
  reads through it (`#pastNullCheck`). In `test-files/fields.zena`,
  `Offset.shifted(n)` returns `this.base + digit(n)`, and `digit`
  requires a range for `n`. The call comes after the read of
  `this.base`. Without the fact, a null `this` would avoid the
  failure, and the call would not be a fault. `shiftedOr` casts a
  reference that may be null, and there the failure is not certain;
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
  clause is false is then no run of that path. A fact proposed for a
  loop has a boolean variable of the same kind
  (`LoopFact.established`). In this second question it is held false
  unless the fact is proved ("Facts proposed for a loop").
- **"Gets to the check" is part of the claim.** The translation follows
  a call as if it returns and does not model a cast that fails. A run
  in which a callee throws before the check does not fail the clause.
  That was so for a failure about the arguments alone too. A call
  whose body is read is followed the same way: that its body got to a
  return is granted ("How a callee's body is read").

## Failures in a private function

docs/design/verifier.md, "Failures in a private function", is the
design. `test-files/private.zena` has a function for each point
below, and `test-files/private-start.zena` the one about start code.

- **`Boundary` says which functions are private**
  (`src/boundary.zena`). It is made from the `Program` and the
  libraries at the edge (`LibraryCheck.libraries`), and set on the
  verifier after the compile (`Verifier.boundary`). Without one no
  function is private, which is how most tests run. A top-level
  function is private when no library at the edge exports it, and a
  member when its name starts with `#`. A constructor is never
  private, and neither is a function whose name the initializer of a
  module variable or of a static field mentions: the verifier is not
  handed start code. `Boundary` keeps those by name, so another
  function with the same name is not private either, which is safe.
- **`Calls` lists the calls of each function** (`src/verify.zena`),
  from the `call` instructions of the bodies handed over. A function
  that a `ref_func` or a `ret_call` names has no list: it is used as
  a value, or tail-called, and is treated as not private.
- **A body that is read hands its checks to the caller**
  (`InnerCheck`, `Translation.inner`, `#checkAtCall`). `#readBody`
  keeps each check of the body it read, and each one that the body
  itself kept from a body read inside it. The questions are rewritten
  for the caller: the failure is "execution gets to the call, and
  the check fails in the body", and what the question takes as
  granted is what the caller had granted before the call, with what
  the body granted where the call is reached. A check is found again
  by the way to its body and its number in that body's list
  (`CheckPlace`).
- **`Verifier.#settlePrivate` runs after every function is
  verified.** For each failure that is certain
  (`ClauseResult.canFail`) of an unmarked or `debug` clause in a
  private function, `#settle` goes through the calls. `#askAt`
  translates the caller with the private body read at the call,
  finds the inner check, and asks about it as `#verify` asks about a
  clause of the caller's own: a first question, then one for each
  level with the bodies read that the answer depends on.
- **The failure is a fault when it is certain at a call in a
  function that is not private**, or in a private function two calls
  up (`isReachedFromPrivate`). The result then has the caller, the
  call's place and the caller's arguments (`reachedFrom`,
  `reachedAt`, `reachedWith`), and the report shows those and not
  the private function's own example, which no call may pass. With
  no such call the result is `isUnreached`, and `isFault` is false.
- **Where the question cannot be asked, the result is left as it
  is**, a fault: the body is not read at a call (`#readableBody`),
  or the check is an invariant's. A view of a body returns before
  the questions of its invariants are made, so the inner check has
  none.
- **A call at which the solver reaches its limit does not lead to
  the failure.** Only a failure that is certain counts.
- **The marks of a read body's `static` and `debug` clauses are
  unknowns of the caller.** `Proved` is kept by the caller's own
  checks, so a clause of the private function that is proved there
  is not supposed in the question. The question can then only find
  fewer failures certain.

## What a report shows

`ClauseResult.describe` is the sentence `zena check --verify` prints. Besides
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
- **A read in a refinement type's condition is written with the
  value's name** (`#whereCheckAt`, `subjectName`). The condition of
  `type Range = {lo: i32, hi: i32} where (self.lo <= self.hi)` reads
  `self.lo`. For a parameter `range: Range` the report says
  `range.lo`, which is also what a read in the body is called, so the
  field is listed once. A value with no name, such as a call's result,
  gives its reads no spelling. `test-files/refinement-records.zena`
  has the cases: `wide` is the report, and `narrowWidth` is a clause
  that the condition does not prove, because `hi - lo` can overflow.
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
and `zena check --verify` prints the phrase after the clause: "is not
verified: its function's body matches on `value`".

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
- **A `spec ensures` is supposed without knowing it was proved.** It
  is the callee's obligation, and the callee's own verification reports
  it. A build cannot have an unproved one.
- **A view reads no clauses of a callee of its own.** A call inside
  a callee's clause is known there by its callee's write bound, and
  its result is an unknown, or the result of an earlier call with the
  same arguments and state ("Calls with the same result"). For a call
  inside a `requires`, the callee's body is read where a question
  needs it ("Calls in a callee's `requires`").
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
  says of every object"), which is what proves `clampedSmall`.
  `probeCount` is about a field with `var`. Its second question reads
  the constructor's function, and that proves it ("How a callee's
  body is read"). An extension class's
  constructor is left out: it returns the value of its `super(...)`,
  and cannot have an `ensures` yet.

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

- **A call of a class's constructor returns a new object**
  (`#constructed`, `#madeNew`), for every class, whichever file it is
  in. That is the language's rule for `new`. At a call of a
  constructor, unlike at a `struct_new` of the body being translated,
  nothing is supposed about what the object's fields hold. That is
  known from the constructor's `ensures` clauses ("How a call is
  read"), and from the constructor's function when a clause is not
  proved without it (next section).

  One call is still known by the source text of its constructor. For
  `new FixedArray<T>(n, v)`, `#arrayConstructed` looks at how the
  array class's constructor is written, though the standard library
  is another package (#1607).

## How a callee's body is read

docs/design/verifier.md, "Reading a callee's body", is the design.
What is built is two levels (`LEVELS` in `src/translate.zena`), for
every call that can run only one function. The first level is the
calls written in the function being verified. A call inside the body
of one of their callees is the second level, and a call inside the
body of a callee of the second level is known by its clauses.
`test-files/fields.zena` has a clause for each rule below that
decides a verdict about a `new`, and `test-files/bodies.zena` has one
for each rule about any other call.

- **A clause gets a second question only when the first does not
  prove it** (`Verifier.#verify`). The first translation of a body
  reads no callee's body. Each clause it leaves not proved, with a
  failure that is not certain (`ClauseResult.isExact` is false, "When
  a failure is a real one"), is asked about again from a translation
  that reads the bodies of the calls the clause depends on. A clause
  the solver reached its limit on gets no second question.
  `clampedValue` is proved by the constructor's `ensures` and reads no
  body. `madeAndWrong` fails whatever the new object holds. Its second
  question is the one for a failure that is certain, two points below.
- **A callee's `requires` with a value that no body gives gets no
  second question** (`ClauseCheck.hasUnknownOfItsOwn`).
  `#readClauses` collects the variables that the `Translator` of a
  callee's clauses makes for one call, and sets the flag on a
  `requires` whose condition has one that belongs to no call which
  that `Translator` kept ("Calls in a callee's `requires`"). One kind
  is the result of a call whose callee's body may not be read
  (`#readableBody`), such as a function of another package. The other
  is an instruction that the translation has no term for, such as a
  comparison of floats. `takesBelowHalf` in `clause-calls.zena` has
  `requires (ratio < 0.5 && n == 4)`, and at
  `takesBelowHalf(0.25, double(2))` the body of `double` is not read:
  the comparison of floats stays unknown whatever `n` is. A field
  read gets no such variable: its value is an element of the caller's
  array for the field. Most of the clauses of this package that the
  first questions leave are of this kind, nearly all of them what a
  method of `Terms`, of `packages/smt`, requires. `packages/smt` has
  hardly any (docs/design/verifier.md, "What is built, and what it
  costs", has the counts).
- **A failure that is certain gets a second question that reads
  every call which may be read** (`Verifier.#reading` with
  `readsAll`). Such a
  failure has no unknown in its answer, so it depends on no call. A
  body can still undo it, by saying for which arguments its call
  returns. `mustBePositive(n)` throws unless `n > 0`, returns nothing
  and writes nothing. In `afterMust` the first question answers with
  a negative `n`, for which the call throws. With the body read, the
  path past the call has `n > 0`, and the clause is proved.
  `afterMustWrong` is a failure that stays certain, and
  `afterMustSeven` one whose report has to name 7 and not the first
  answer's negative `n`. When the second question finds a failure,
  its answer replaces the first one. `afterPositive` calls a callee
  that has `ensures (n > 0)`, which is what a callee that may not be
  read needs: there the first answer stands.
- **A clause that the second question does not prove gets a third,
  which reads calls of the second level** (the loop over `level` in
  `#verify`). The second question's translation reads bodies for
  calls of the first level, and lists the calls inside those bodies
  that it could have read (`Translation.readable`, next points). The
  third question is to the second what the second is to the first.
  Its translation reads the body of each call that the second
  question depends on, of the first level or of the second. When the
  second answer is a failure that is certain, it reads the body of
  every call of both levels that may be read. No third question is
  asked when its translation would read no body that the second
  question's did not, and none after a question on which the solver
  reached its limit of steps (`Verdict.GaveUp`). `madeCount` returns
  `makeTally(1).count`, where the `new` is inside the body of
  `makeTally`. It and `quadrupleOfThree` are proved by the third
  question. The proof of `secondInside` reads the body for one of the
  two calls inside `secondOf`. In `afterRelayed` the call that
  throws is inside the body of `relayed`: the second answer is still
  a negative `n`, and the third question proves the clause.
  `countDownFromOne` is proved, and `countDownFromTwo` is not: there
  `countDown(0)` is a call of the third level, whose body is not
  read.
- **`#readableBody` says whether a call's callee may be read.** The
  callee is the function a `call` instruction names, so the call runs
  that function and no other. A call that dispatches is a `call_ref`,
  which `Sites` marks, and it never gets to `#readableBody`. The
  callee may be read when four things hold:
  - It is in a file being verified (`#isVerified`).
  - Its body is the function's own statements. For a method that is
    declared without a body, the verifier is handed a body made only
    of the method's clauses (`isClauseOnly`), and that body is not
    read.
  - A call of it returns what the body's `ret` hands over
    (`returnsAtOnce`). A call of an `async` function returns a
    `Future`, and a call of a generator an iterator. The body the
    verifier is handed for such a function is the function's
    statements, which run later, and its `ret` hands over the value
    the `Future` will hold. If the verifier took that value for the
    call's value, two calls of an `async` function that returns 3
    would both have the value 3, and so would be the same `Future`.
    `sameFuture` is the false clause that would then be proved.
  - No return anywhere in the body is a tail call (`returnsPlainly`).
    `ret_call` and `ret_call_ref` are the instructions for one: each
    calls another function and returns what that call returns. No
    instruction of the body has that result as its value, so
    `#readBody` has nothing to hand the caller, and does not read
    such a body. Lowering writes a tail call only in the functions
    the compiler makes to pass a call on (an interface's trampoline,
    the wrapper of a closure or of a decorated accessor), so this
    refuses no function written in source. `#readBody` reads a body
    whose returns are `ret` or `ret_multi` instructions. A
    `ret_multi` returns a list of values.

  `zena check --verify` verifies the files of one package, so a function of
  another package is not read. A function's contract is its parameters
  and its clauses, and what its body computes is neither
  (docs/design/verifier.md, "Facts across a package boundary"). The
  tests stand in for two packages with two files.
  `constructors-client.zena` is verified without `constructors.zena`,
  whose classes and functions it uses: `gaugeLevel`, `markAt` and
  `twiceOfThree` are then not proved, and `pinAt` and `thriceOfThree`,
  whose callees have an `ensures`, are proved. The test helper
  `verified(file)` does not say which files are being verified, and
  then every file of the compile is a file being verified, the
  standard library's too. So a proof in such a test can read the
  constructor
  of `FixedArray`, which `zena check --verify` on a package never reads.

- **A translation lists each call whose callee's body it could have
  read and did not** (`Translation.readable`). The translation gives
  the solver a variable for each value it does not know. With each
  call it lists the variables it made because it did not read the
  body: one for the call's result, and one for each field or module
  variable whose value `#forgetHeap` dropped because the callee may
  write it. A call is named by the way to it (`ReadableCall.path`, a
  list of `CallStep`s): a call instruction of the body being
  verified, and for a call of the second level, after it the call
  instruction of that callee's body. A call of the second level is
  listed only by a translation that read the body it is in.
- **Which calls a translation reads is a `Reading`**: the calls of
  the body being verified whose callees' bodies are read, and for
  each of them the calls of its callee's body that are read too.
  `Verifier` keeps each translation it made for a body with its
  solver and its `Reading` (an `Asked`). Two clauses that need the
  same `Reading` share one `Asked`: `#readingOf` looks for a kept one
  before it translates the body again.
- **A clause depends on a call when a formula of one of its questions
  has one of those variables in it** (`dependedOn` in
  `src/verify.zena`). An `ensures` has one question, and an invariant
  has one for each edge into its loop's header. Two kinds of formula
  are left out of that
  search. They have a call's result in them on every path past the
  call, whether or not the code there uses the result: the formula
  that says a later new object is not this one (`#madeNew`), and the
  formula for what the call's own callee ensures. The translation
  records both kinds in `Translation.callFacts`. The translation
  supposes such a formula by making it one operand of an "and" whose
  other operand is "execution reaches here" (`#grant`).
  `partsOutside` walks a question's formulas for the variables in
  them, and where a recorded formula is an operand of an "and" term,
  any one, it does not walk into it. Without this, every clause of a
  function that
  makes ten objects would read ten constructors. `secondOfTwo` makes
  two objects and reads a field of the second, and its proof reads the
  second one's constructor alone.

  `partsOutside` does walk into a recorded formula that it reaches any
  other way. `Terms` keeps one term for each distinct formula, so the
  term that the translation supposes after a call can also be the
  condition of a clause. `keeps` has `requires (tally.count == 5)` and
  `ensures (tally.count == 5)`, and writes nothing, so `tally.count`
  is the same before and after the call and the two conditions are one
  term. The question about the `requires` at `keeps(new Tally(5))` is
  "not" of that term. The term reads `count` of the object the `new`
  made, so the question depends on the `new`. `madeThenKept` is the
  fixture's function for it: what `keeps` requires at the call in it
  would not be proved if `partsOutside` skipped a recorded formula
  wherever it found one. An `&&` in a condition is lowered to a
  branch and not to an "and" term, so `wanted && tally.count == 5` is
  walked into as well (`madeThenKeptWhen`).

- **Reading one body can make a clause depend on another call**
  (`Verifier.#reading`). `wrappedWidth` returns
  `new Wrapped(new Scaled(3, 2)).inner.width`. Its first question
  uses the result of the outer `new` alone. Once `Wrapped`'s function
  is read, the formulas say that the field `inner` holds the result
  of the inner `new`, so the question uses that result too. So
  `Verifier.#reading` translates the body again with one more callee read, and
  looks again, until a translation reads every call the clause
  depends on. Only then is the solver asked: a clause gets one second
  question. Clauses that depend on the same calls share a translation
  and its solver. For the second question, that method looks for
  the calls that the clause depends on among the calls of the first
  level only, and for the third among the calls of both (`dependedOn`
  with `level`).
- **A callee's body is read by a second `Translator`** (`#readBody`).
  It is set up like the `Translator` that reads a callee's clauses
  ("How a call is read"): it writes into the caller's `Terms`, the
  callee's parameters are the call's arguments, and at the callee's
  entry each field holds what it holds in the caller at the call. One
  thing differs (`Translator.readForCall`). The `Translator` for
  clauses is told that execution reaches the callee's return block,
  and does not work out how. The `Translator` that reads the body
  follows the body's own paths, and at each `ret` or `ret_multi`
  instruction it keeps a `Return`: the formula for "execution got
  here", the values returned (`valuesReturnedAt`), and what each
  field holds there.
- **The caller takes three things from those `Return`s.** The first
  is the values returned (`returnedValues`): for a body whose returns
  are `ret` instructions, the call's one value, and for a body whose
  returns are `ret_multi` instructions, a list (next point). A body
  can have several returns, so the value at each position is an
  `ifThenElse` over the returns' formulas: the value of the return
  that execution got to. Each
  field and module variable that the caller keeps track of holds what
  it held at the return (`stateAtReturn`). "The call returned" is
  "execution got to one of those `ret` or `ret_multi` instructions"
  (`returned`).
- **A call of a function whose returns are `ret_multi` instructions
  has no value of its own.** The caller reads each value with an
  `mv_get` instruction, which names the call and the position of the
  value in the list returned. `bothOf(n)` returns `(n, n + 1)` with a
  `ret_multi`, and in `sumOfBoth` two `mv_get` instructions follow
  the call. When the body is read, `#readBody` keeps the terms of
  the values returned in a map whose key is the call's instruction
  (`#returnedAt`). `#translateProjection` then gives each `mv_get`
  of that call the term at the position that the `mv_get` names.
  `sumOfBoth`, `halfOfEight` and `sumOfBothTwice` in
  `bodies.zena` are proved that way, and `sumOfBothWrong` is a
  failure that is certain. When the body is not read, an `mv_get`
  has no term. Its value is then one new variable, made the first
  time something reads it, as for any instruction without a term.
  That variable is listed with the call (`#projections`,
  `#keepResult`). So a clause that reads one of the values depends
  on the call, and gets a further question that reads the callee's
  body.
- **The callee's clauses are still read** (`#readClauses`), after the
  body. Each `ensures` is then a formula about the value and the
  fields that the body gave. The caller supposes it, the same as when
  no body is read.
- **A body that is read never tells the caller less than the
  callee's clauses and write bound do** ("What a call may write" has
  the bound). The second question about a clause reads every call the
  clause depends on. If the translation of one of those bodies kept
  less than the first question had about that call, a clause that is
  proved by reading another body alone would stop being proved. Three
  rules prevent that, and `bodies.zena` has a function for each:
  - **An object the body made is none of the caller's references**
    (`CalleeView.older`, `#olderReferences`). The reference that a
    `struct_new` in a body that is read gives is granted to differ
    from every reference the caller had a term for at the call, as a
    constructor call's result is (`#madeNew`). `madeIsAnother` is the
    function.
  - **That the body returned is granted** (`#translateCall`). The
    formula "the translation of the body got to a `ret`" narrows the
    path past the call. It can rest on an unknown of the body, such
    as what a loop leaves in its variables. `#isReal` asks whether any
    values of the unknowns avoid a failure ("When a failure is a real
    one"). With the formula only narrowing the path, values with
    which the body does not get to a `ret` would avoid every failure
    past the call, and no failure there would be certain. A call that
    is not read is followed as if it returns, so a call that is read
    is too: the formula is granted, of a run that got past the
    callee's `requires`. "When a failure is a real one" says that a
    condition which narrows a path is not granted, and this one is.
    The reason is that a call which is not read has no such condition
    at all, so a failure past any call is already a claim about the
    runs in which the call returned. Granting the formula hides no
    call that cannot return. The path past the call has the formula
    too, so the solver's answer has arguments with which the body
    gets to a `ret` for some values of the body's unknowns, and the
    grant only stops other values of those unknowns from avoiding the
    failure. With the body of `mustBePositive` read, no answer has a
    negative `n`, which is how `afterMust` is proved.
    `filledWrong` is a failure that is certain
    whether or not the body of `fillTo` is read. In `fields.zena`, the
    function `main` has another: what `drained` requires, at
    `drained(counter)`, which comes after `fill(counter)`, a call
    whose body has a loop.
  - **Past the call, a field's array is the array before the call
    wherever the write bound allows** (`#fieldAfterRead`,
    `storesInto`). "How fields are read" has the arrays: one from
    reference to value for each field. Past a loop that assigns a
    field, that array is a new unknown, for every object. The
    callee's bound says more: which of the objects that the callee was
    handed it may write the field of. The array that the body left is
    either the array before the call with some values stored into it,
    or something else, such as that new unknown. In the first case
    the caller goes on with the body's array. In the second it goes on
    with the array before the call, and stores into it, at each
    argument whose field the bound says the callee may write, the
    value that the body's array has there.
    `otherKept` and `otherKeptToo` are the functions. The elements of
    a `FixedArray` type ("How arrays are read") have no such rule: the
    caller goes on with the elements the body left, or with the ones
    before the call when the bound says the callee writes no element
    of that type.
- **A call inside a body that is read is translated the same way as
  a call written in the body being verified** (`#translateCall`). The
  `Translator` that reads a body knows the way from the body being
  verified to its own (`Translator.#path`) and which calls of its
  body are read (`Translator.#reading`, the part of the `Reading`
  under its call). Where the `Reading` names a call, a third
  `Translator` reads that callee's body, set up as the second was.
  Otherwise the call is known by its callee's clauses and write bound
  ("What a call may write"), and is listed with the variables made
  for it (`Translation.readable`). One `Translator` lists no call and
  reads none: the one that reads a body for a call of the second
  level, which is the last (`LEVELS`). The `Translator` of a callee's
  clauses lists none either. The three rules of the point "A body
  that is read never tells the caller less" hold at every level. An
  object made in a body two levels down is none of the references
  that the body one level down had when it made its call, and none
  that the body being verified had when it made its own. Each
  `Translator` keeps a list of facts that no run goes on without
  (`#grant`, "When a failure is a real one"). The list of a
  `Translator` that reads a body is added to the list of the
  `Translator` of the body that has the call, at each level.
- **The `Translator` that reads a body keeps track of every field,
  module variable and array type that its caller keeps track of**,
  whether or not the body's own instructions name them. A
  `Translator` keeps track of a field by giving it a number before
  the walk. `#collectState` numbers the fields that the body's
  instructions name ("How fields are read"). For a body that is read,
  `run` then numbers what else `CalleeView.heapBefore` has. `addThree(tally)` calls `tally.add(1)`
  and `tally.add(2)`, and no instruction of its body names `count`.
  The caller's clause reads `count`. Because the `Translator` of
  `addThree` keeps track of `count`, each call of `add` gets a
  variable for what it left there, and the question depends on those
  calls. Without that, `count` after the call would be what the write
  bound of `addThree` gives, a new variable. No call that the
  translation lists has that variable, because the body of `addThree`
  was read. So the question would depend on no call, and `addedThree`
  would get no third question.
- **The initializer list and the constructor body of each class
  above a subclass are functions that the subclass's function
  calls** (`<ctor-init>`, `<ctor-body>`). A class's `<ctor-init>`
  checks the constructor's `requires` and returns a list of values
  with a `ret_multi`, also when the list has one value: one
  for each field that the class declares, then the arguments of its
  `super(...)` call. A class has a `<ctor-body>` only when its
  constructor has a statement in its body or an `ensures`. The
  subclass's function calls the `<ctor-init>` of every class above it
  itself, the nearest first. It hands the nearest one the arguments
  of its own `super(...)` call, and each one after that the
  `super(...)` arguments that the one before returned. It then makes
  the object with one `struct_new` and calls each `<ctor-body>`, the
  topmost class's first. Because the subclass's function makes all of
  those calls itself, they are all of the second level where the body
  being verified has the `new` of the subclass, however many classes
  are above the subclass. Both kinds of function are read like any
  other. `raisedReading` is proved from what the
  statements of `Floor`'s constructor body leave in `level`, and
  `raisedIsThree` from what `Floor.<ctor-init>` returns for `level`.
  `Lowest` extends `Lower`, which extends `Floor`: the proof of
  `lowestIsThree` reads `Lower.<ctor-init>` and `Floor.<ctor-init>`.
  A call that dispatches is never read,
  at either level. In `fields.zena`, the body of `Shape`'s
  constructor calls `describe`, and the subclass `Tagged` overrides
  `describe` to assign its field `count`. `taggedCount` says that
  `count` still holds what `new Tagged(3, 5, 7)` gave it, which is
  false. It is reported as not proved. It would be proved if the call
  of `describe` inside `Shape`'s `<ctor-body>` were taken to write
  nothing.
- **A body that is read has the checks of its function's unmarked
  clauses in it**, on the way to its `ret` ("How a clause is found").
  After such a check the translation supposes the condition, so past
  the call the caller's formulas have the condition as the body's
  instructions compute it. That is more than the callee's clauses
  give when a condition contains a call. For the `Translator` of the
  clauses, the call's result is a variable that no other formula
  mentions. In the body, the call in the condition is a call of the
  second level, which the third question may read. `Graded`'s
  constructor has `ensures (isLow(this.grade))`, and `gradedIsLow`
  is proved that way: its proof reads the constructor's function and
  the body of `isLow`.

  A read of an inherited field on a subclass is a call too, of an
  accessor that the compiler makes (`Scored.get#count`), and
  `zena check --verify` does not read that accessor's body. The compiler
  records the accessor as a function of `zena:core/stringable.zena`
  and not of the file `Scored` is in (#1610; `dev/dump.zena` prints
  the file of each function), so `#isVerified` refuses it.
  `scoredCount` needs no body: the accessor call in the constructor's
  `ensures (this.count >= 0)` and the accessor call in `scoredCount`
  have one result ("Calls with the same result"). `lowestStep` has no
  clause that names the accessor `Lowest.get#step`, so it reads
  `step` through `Lower.stepped()`, a method of the class that
  declares the field.

- **The statements of a constructor's body are in its function.**
  `Doubled`'s body doubles a field with `var`, and the function has
  the instruction that assigns the field (`struct_set`).
  `doubledIsSix` is proved, and `doubledValue`, which says 3, is
  reported as failing every time. The function stores what the
  initializer list computes, so `scaledIsSix` is proved, and of two
  entries for one field it stores the second (`twiceSecond`; the
  checker accepts two, #1619).
- **A loop that has a call whose callee's body is read writes what
  that body writes** (`#loopWrites`, `#noteWrites`). `#loopWrites`
  lists the fields a loop may write, and the loop's header starts each
  of them with a new variable ("How fields are read"). For a call it
  takes the callee's write bound, which leaves out the fields of an
  object the callee made, since no caller had the object before the
  call. When the body is read, the translation of the loop does store
  into those fields: `lastDoubled` makes a `Doubled` in each turn, and
  the constructor's function assigns `value`. So for such a call
  `#noteWrites` also lists the fields that the callee's instructions
  store into, and those of the callees read inside that body, down
  the `Reading`. `lastMade` makes its object two levels down.
  `#collectState` goes through the nested calls of the `Reading` in
  the same way: it also numbers each field that an instruction names
  in a body that is read.
- **Every translation of a body has the same list of checks**
  (`Translation.checks`, one `ClauseCheck` for each clause the body
  checks), in the same order, whatever bodies it reads. Each
  translation has its own boolean variable per check for "this clause
  is proved" (`ClauseCheck.established`), so one translation's
  variable means nothing in another. `Verifier` therefore records the
  clauses proved by their position in the list (`#askIn`).
  `Verifier.#readingOf` compares the check at the clause's position in a translation that
  reads bodies with the check at that position in the first
  translation, and throws when the two are for different clauses.
- **A result says which bodies its question read**
  (`ClauseResult.bodiesRead`), and `ClauseResult.describe` prints them
  after "is proved". A proof that read a body rests on it.

## Calls with the same result

docs/design/verifier.md, "The same call gives the same result", is
the design. `test-files/same-calls.zena` has a clause for each point
below.

- **Two direct calls of one function get one variable for their
  result** when the callee changes nothing and both calls have the
  same arguments and see the same state (`SameResults`,
  `#translateCall`). `smallChecked` tests `isSmall(n)` and then calls
  `takesSmall(n)`, which has `requires (isSmall(n))`. The call in the
  body and the call in the clause get one variable, so the clause is
  proved, and no body is read.
- **A call is kept by a list of terms** (`#inputsOf`): the terms of
  its arguments, then the term that the heap holds for each field,
  module variable and array type that the callee may read. `Terms`
  keeps one term for each distinct formula, so two calls with the
  same list have the same arguments and see the same state. The
  solver is not asked whether two arguments are equal. Two arguments
  that are equal in every run and are two terms make two calls.
- **`WriteBound.resultDependsOn` says for which callees.** It is null
  when the callee may write something that a caller sees
  (`returning`), may suspend, or may read linear memory or state that
  is not known. `sameTicket` calls a function that assigns a module
  variable, and its clause is false. `lateTwice` calls one that calls
  a host function, and its clause is not known. Each would be proved
  without the rule. A
  body made of a method's clauses says nothing of what an
  implementation reads, so `#stateOfResult` gives null for one.
- **Only a call that returns one integer is kept.** A function that
  returns an object may make a new one each time (`sameTally`).
- **What the callee reads is `WriteBound.readsReturning`**: the reads
  of the blocks that can reach a return, with each callee's
  `readsReturning`. `WriteBound.reads` would not do. A read of an
  array's element has a path on which the index is out of bounds and
  a host function is called for the stack trace, so `reads` is "any
  state" for nearly every function. A function that catches takes its
  callees' whole `reads`: it goes on after a callee read something and
  then threw. `sameCode` is the false clause that is proved without
  that.
- **A write between two calls makes them two calls.** The write
  changes the heap's term for the field, so the two lists differ:
  `addTwice`, `addAfterOther`, where the other object may be the same
  one, and `underThenLowered` for a module variable. A field's term
  is the array for every object, so a write to that field of any
  object counts. A loop's header gives a new variable to everything
  the loop may write, so a call before a loop and a call in it are
  two calls when a turn writes what the callee reads (`addInLoop`),
  and two calls in one turn can be one (`addWhileOpen`).
- **`#collectState` numbers the state that each callee's result
  depends on** (`#addStateOfResult`), whether or not an instruction of
  the body names it. The heap then has a term for it, and a write to
  it by any callee is seen. `#inputsOf` gives null where some of that
  state has no place in the heap, such as the elements of an array
  whose type is not known.
- **One table is shared by the `Translator` of the body being
  verified and every `Translator` made for it**
  (`CalleeView.sameResults`): for a callee's clauses, for a body that
  is read, and for a constructor's function read for "made by a
  constructor". So a call three calls down, where no body is read,
  can be a call written in the function being verified (`agrees`).
  `portIsSmall` is proved from the constructor's
  `requires (isSmall(n))`. `cappedStill` is not: the constructor's
  view starts from unknown state ("What a constructor says of every
  object"), so the module variable that `underThreshold` read then is
  another term.
- **The `Translator` of a callee's clauses and the one of a
  constructor's function are given the write bounds.** A call in a
  clause then forgets only what its callee may write. Without the
  bounds it forgot every mutable field, and the second call in
  `requires (a.isOpen() && b.isOpen())` would see another state than
  any call in the caller.
- **An argument whose term stands for two values is not used**
  (`SameResults.twoValued`). A fat pointer has the term of the object
  in it ("Records, and calls through an interface"), so one term can
  be the pointer at one call and the object at another, and a callee
  can tell the two apart.
- **The `Translator` that finds no earlier call makes the variable as
  it would without the table** (`#bitsOf`). The variable then belongs
  to the block of that call, as before.
- **When a body is read for a call, the body's value is granted to
  equal the shared variable** (`hasAgreement` in `#translateCall`).
  What the body says of the call is then said of every call with that
  result. In `smallThree` the body of `isSmall` is read for
  `let small = isSmall(3);`, and that proves what `takesSmall(3)`
  requires. `smallThirty` is the same with 30, and is reported as
  failing every time.

Two calls with the same list give the same bits for a float only if
the machine's arithmetic gives the same NaN each time
(docs/design/verifier.md, "What is trusted"). A float is no argument
here, and a callee can still compute with one inside.

## Calls in a callee's `requires`

docs/design/verifier.md, "Unfolding", is the design.
`test-files/clause-calls.zena` has a clause for each point below.
`takesSmall` there has `requires (isSmall(n))`, and `isSmall(n)`
returns `n < 10`.

- **A call inside a callee's `requires` is read or kept as a call of
  the body being verified is** (`Translator.readClausesFor`,
  `#translateCall`). The `Translator` of a callee's clauses
  (`#readClauses`) is given the bodies of the compile
  (`#bodiesForRequires`) and the part of the `Reading` for the
  clauses of its call (`Reading.ofClauses`). Where the `Reading`
  names a call inside a `requires`, another `Translator` reads the
  callee's body (`#readBody`). Otherwise the call is kept with the
  variables made for it, and `#readClauses` adds it to the caller's
  `Translation.readable`. `smallThree` returns `takesSmall(3)`. Its
  second question reads the body of `isSmall` and proves what
  `takesSmall` requires.
- **Only a call inside a `requires` check is read or kept**
  (`#isInRequires`): an instruction from the first of the check's
  condition to its `br_if`. The `Translator` of the clauses
  translates the callee's own statements too, and takes nothing from
  them. A call in an `ensures` is not read.
- **A step of the way to a call says whether the next step is in the
  callee's body or in its clauses** (`CallStep.intoClauses`). The way
  to the call of `isSmall` in `smallThree` is two steps: the call of
  `takesSmall`, into its clauses, and the call of `isSmall`.
- **Clauses are no level** (`levelOf`). The call of `isSmall` there
  is of the first level, as the call of `takesSmall` is. `isTiny`
  calls `isSmall`. At `takesTiny(3)`, which requires `isTiny(n)`, the
  call of `isSmall` is of the second level, and the third question
  proves the clause (`tinyThree`). In `minuteTwo` the same call is
  one level further down and is not read.
- **The question about a `requires` takes what the `Translator` of
  the clauses had granted when it got to the check**
  (`ClauseFormula.granted`). With a body read for a call in the
  condition, that includes that the body returned, and that its value
  is the one every call with those inputs has ("Calls with the same
  result"). Without those facts, `takesSmall(30)` would not be a
  failure that is certain: the second question of `#isReal` could
  avoid it with another value for the shared result (`smallThirty`).
- **Past the call, the path has the path to each check that the
  callee runs**, and not only the condition (`isRun` in
  `#readClauses`). That path has what a body read for a call in the
  condition says: that the call returned, and the fact about the
  shared result. Without it, reading the body would tell the code
  past the call less than the unknown result did: a later call with
  the same inputs has the shared result, and only that fact ties it
  to the body's value. A check that comes after a `static` or `debug`
  `requires` is on a path that supposes that clause, so for such a
  check the caller takes the condition alone, as before.
- **What a body read in a `requires` granted is not granted past the
  call.** So a failure past the call that rests on such a body is
  not reported as certain. For the same reason the question for a
  failure that is certain (`readsAll` in `Verifier.#reading`) leaves
  these calls unread: reading one could only make the failure one
  that the body's unknowns avoid.
- **A `spec requires` needs the call in it to return.** The
  question about such a clause is asked of the path to the check's
  first instruction ("How a clause is found"), and that a body which
  was read returned is nothing it supposes. `positive(n)` throws
  unless `n > 0`. `takesPositive` has `spec requires (positive(n))`:
  `positiveOne` is proved, and `positiveZero` is a fault.
- **The body of a function is read at every call of it in a callee's
  `requires` at once** (`Verifier.#reading`, `ReadableCall.callee`).
  A clause depends on its own call in its own condition. Many calls
  in one body have clauses that call the same few functions, as
  `requires (this.sort(a) == this.sort(b))` at each call of a method
  of `Terms`. Read one call at a time, each clause would get a
  translation and a solver of its own. With this rule, clauses that
  need the same functions share one. `SmtSolver.#readAssignment` in
  `packages/smt` has 17 clauses, and makes 30 translations with the
  rule and 41 without.
- **`#collectState` numbers the state of the bodies read in a
  callee's `requires`** (`Reading.ofClauses`), as it does for a body
  read at a call. `Gate.isOpen` reads a field, and `passNew` and
  `passClosed` are the fixture's.

What it costs is in docs/design/verifier.md, "What is built, and what
it costs": with the rule, `zena check --verify` on `packages/smt` proved 14
clauses more, and took 4.0 seconds where it took 1.65.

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
- **One thing the function shows is not true of a subclass's
  object**, and the view leaves it out (`Translator.watch`). Its
  `struct_new` stores the class's own vtable, and a subclass's object
  has another.
- **A `spec requires` of the constructor is supposed of every
  object**, as an unmarked one is. Every caller has to prove it, and
  every caller is asked. A subclass's constructor calls the
  superclass's `<ctor-init>` in a body the verifier is handed, also
  when the compiler made that constructor because the subclass
  declares none. `Forwarded` in the fixture is such a subclass: the
  call in its constructor does not meet `Positive`'s clause and is
  reported at `class Forwarded`, and `positiveN` is proved, as every
  proof supposes a `spec` clause that another check has to prove.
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
- **A constructor the compiler makes is read as a declared one is**:
  a case class's own, the one of a class that declares none, and the
  one a subclass that declares none gets from its superclass. The
  compiler hands over a function for each. The constructors counted
  are the checker's (`ClassType.constructors`), which has the
  compiler's too, and not the declaration's: `Cell` declares one
  constructor and has two, and `cellRow` is the false clause proved
  by counting the declaration's. One case is not in the checker's
  table: a class with no superclass that declares no constructor has
  an empty table and the one function `<constructor>`
  (`coversItsClass`). `dotSize` and `presetN` are the clauses.
- **Two of the conditions have no clause that fails without them.**
  A type test is lowered to `ref.test`, so nothing the translation
  reads gets to the vtable field, and a class with no field has no
  other read. `sameMark` and `rootIsMarked` are there for when one
  does.
- **The object is not one of the references its constructor read**
  (`#madeNew` in the view). They were there before it was. So a field
  without `var` does not hold its own object (`linkIsAnother`).

Not done in this view: that a superclass's field of a subclass's
object holds what the subclass's `super(...)` call passed for it.
`#pastAllocation` translates the subclass's function with every call
known by its callee's clauses. So the value that the call of
`<ctor-init>` returns for a superclass's field, which the function
reads with an `mv_get`, is a new variable. That limits only what is
supposed of an object that a function was handed. A function whose
own body has the `new` of the subclass learns what `<ctor-init>`
returned from its third question ("How a callee's body is read").
Also not done: output that says what each proof used,
constructors included (docs/design/verifier.md, "Open questions",
"What a proof used").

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

`compiler/codegen/ir/open-writes` (`OpenWriteBounds`) gives each function of
the `OpenProgram` an `OpenWriteBound`. It is computed once when `Verifier.verifyProgram`
runs, since a bound takes in the bounds of the functions its function calls.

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
  A block inside a `try` can reach a return through the catch block,
  by an exception that no edge shows, so `blocksThatReturn` counts an
  edge from each block of a `try` to its catch block. The fixture's
  `afterItsOwnThrow` is a false clause that is proved without it.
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
`compiler/codegen/ir/open-effects` (`openEffectsOf`), which reads a bound as
the four facts the checker's purity analysis keeps. One of them is used in
proofs: `readsReturning`, for calls with the same result.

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
- **`WriteBound.readsReturning` is what it may read on a path that
  returns**: the reads of the blocks that can reach a return
  (`blocksThatReturn`), with each callee's `readsReturning`, or the
  callee's whole `reads` in a function that catches.
  `resultDependsOn` gives it for a function whose calls can share a
  result ("Calls with the same result"). Leaving a read out of it
  lets a write between two calls go unseen, and a false clause is
  then proved.
- **A set also holds the types of the arrays whose elements are in
  it** (`StateSet.elementTypes`, and `hasUnknownElementType` for an
  array whose type the instruction does not give). The heap has the
  elements of an array type as one term, so that is what a call's
  result is kept by.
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
  What is supposed of the turn's start is this invariant, the loop's
  other invariants where the program checks them, and the facts
  proposed for the loop that the question supposes ("Facts proposed
  for a loop").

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

## Facts proposed for a loop

docs/design/verifier.md, "Loop facts the verifier finds", is the
design, and has the argument for why the facts proved are true. Its
words differ from this file's. A fact here is a guess there, an
answer is a counterexample, to suppose is to assume, the header is
the top of the loop, and a parameter of the header is a loop
variable. A fact that the verifier has given up on is "out" here and
"dropped" there. The functions of
`test-files/loops.zena` whose names end in `Found` are the fixtures.

- **The translation proposes conditions for each loop of the body
  being verified** (`#proposeLoopFacts`, `#loopCandidates`), when it
  translates the loop's header. Each is a bound on one integer
  parameter of the header: the parameter is not below a value, or it
  is not above one. The value is of two kinds. One is the argument
  that the edge into the loop hands the parameter, for a loop that
  exactly one edge enters. The other is what a `<`, `<=`, `>` or `>=`
  instruction of the loop compares the parameter with, when that
  value has a term at the top of the loop (next point). A `Translator` that reads a
  callee's body proposes none.
- **`#atTop` makes the term of what an instruction of the loop would
  compute at the top of the loop**, where it computes its value from
  the state alone: a constant, a value that a block outside the loop
  computes, the length of an array ("How arrays are read"), a field, a
  module variable, and a sum, a difference or a product, each of such
  values. So the test `i < this.items.length - 1`, which the loop
  computes in each turn, gives `i <= this.items.length - 1`. The
  instructions are in blocks that the walk has not reached when the
  header is translated, so `#atTop` makes the term from the header's
  heap. `lengthFound`, `forLengthFound`, `belowLastFound`,
  `limitFound`, `Shelf.slotsFound` and `Shelf.twiceItemsFound` are the
  fixtures. In `otherLengthFound` a turn assigns the variable that
  holds the array, so the array is a parameter of the header, and in
  `Shelf.steppedFound` one operand of the difference is. Nothing is
  proposed for either. The result of a call has no such term, so the
  `length` of a `GrowableArray` gives no bound.
- **Whether a turn changes the bound is not looked at.** For a field
  with `var`, the term is what the field holds at the top of a turn:
  an element of the header's array for the field, which is a new
  variable when the loop may write the field ("How fields are read").
  The condition is then about each turn's start, and the solver says
  whether a turn keeps it. `Shelf.usedFound` and `quotaFound` have a
  loop that leaves the bound alone. `Shelf.raisedFound` has one that
  assigns the field and keeps the condition. In `Shelf.drainedFound`,
  `spentFound` and `Shelf.otherUsedFound` a turn breaks the
  condition, and the clause of each is false. A turn of
  `Shelf.calledFound`, `Shelf.keptFound` and `Shelf.callbackFound`
  calls code that can assign the field, through `this`, through a
  module variable that holds the shelf, or from a function value. A
  turn of `awaitedFound` awaits, and another task can assign the field
  while the function is suspended. In each the header's array for the
  field is a new variable and the edge back brings another, so the
  condition is not proved. Looking for the loop's
  writes in `#atTop` would also be wrong: which fields a loop may
  write depends on which callees' bodies the translation reads
  (`#loopWrites`), and every translation has to propose the same
  conditions (below).
- **The header grants what is known of a bound's reads**
  (`BoundReads`, `#proposeLoopFacts`): a length is not negative
  (`#grantLength`), and an object whose field is read through a type
  without null was made by a constructor (`#supposeMade`). Both are
  otherwise granted where an instruction reads the length or the
  field, which is after the header. Without them `i <= values.length`
  and `i <= this.slots` are not known to be true when the loop is
  entered with `i` 0. `Shelf.slotsFound` needs the second:
  `Shelf`'s constructor requires `slots >= 0`.
- **Which bounds a parameter gets depends on its step** (`#stepOf`,
  `Step`). The step says what the arguments are that the edges back
  to the header hand the parameter `i`. It is `Step.Up` when each is
  made from `i` by adding constants above zero: `i` itself, such a
  value plus a constant above zero, or a parameter of another block
  of the loop whose own arguments are such values. That block is the
  join after `if (c) { i += 1; }`, or the header of a loop inside
  this one, whose parameter counts as `i` itself while its own
  arguments are looked at (`#stepTo`). `Step.Down` is the same with
  constants subtracted. A parameter that goes up gets "not below the value at
  entry" and "not above the value compared with", and one that goes
  down the other two. A parameter whose every argument is `i` itself
  (`Step.Same`) is changed by no turn, and gets all four. A parameter
  with any other argument has `Step.Unknown` and gets no bound. That
  leaves out conditions that a turn would break, and some true ones,
  such as a lower bound for a variable that a turn adds a positive
  variable to. No proof rests on the step being right: every
  condition is proved by the solver.
- **Each condition is a `LoopFact`** in `Translation.loopFacts`, with
  a boolean variable (`established`) and the questions of an
  invariant ("How an invariant is proved"): one for each edge into
  the header. The questions are made from an `InvariantCheck`, as an
  invariant's are. The header's formula is the "and" of "execution reaches
  here" and, for each fact, "`established` is false, or the condition
  holds". Every block of the loop gets its formula from the header's.
  So a fact says nothing in a question until its variable is supposed
  true, and is supposed at the start of every turn once it is.
- **Every translation of a body has the same facts in the same
  order.** A body is translated once with no callee's body read, and
  again for each set of callees' bodies that a clause needs read
  ("How a callee's body is read"). `Verifier` records the facts proved by
  their places in the list (`Proved.loopFacts`), as it does the
  clauses, so the lists have to agree. `#loopCandidates` proposes no
  condition twice for a loop, and it tells that two are the same from
  their instructions (`#isSameValue`), not from their terms.
  Two bounds can be the results of two calls. A translation that
  reads the callees' bodies can have one term for both where the
  first translation has two. If two conditions were the same when
  their terms are, that translation would propose one condition
  fewer. `#readingOf` throws when two translations have lists of
  different lengths.
- **`Verifier.#askIn` first asks about a clause with the facts
  supposed that are neither proved nor out** (`Proved.openIn`),
  besides the proved ones, in whichever translation it asks. Before
  `#settleLoopFacts` has run for the body, that is every fact, and
  afterwards none. An answer to the question is an answer to the same
  question without those facts: supposing a fact only takes runs
  away. With no answer, the question is asked again without those
  facts. Only when that has an answer does
  `#settleLoopFacts` ask about the facts, and the clause is asked
  about a last time with the ones proved.
- **The facts are proved together** (`#settleLoopFacts`), in rounds.
  In a round each fact's questions are asked with every fact that is
  not out supposed, the fact itself among them. A fact with a
  question that has an answer, or one that the solver reaches its
  limit on, is out (`Proved.failedLoopFacts`). The questions of
  another fact may have supposed it, so another round follows. The
  rounds end with one that puts none out, and the facts that are not
  out are then proved. `tallyFound` needs facts to be supposed before
  they are proved: the outer loop's fact rests on the inner loop's,
  which comes after it in the list.
- **A fact's own questions suppose no fact at the arrival they are
  about.** A question about a turn has the header in it twice. The
  turn's start is in the formula of the edge that comes back, which
  comes from the header's formula and so has every fact. The arrival
  at the turn's end is the check's `reached`, its formula for
  "execution gets to the check", rewritten for the edge
  (`#afterEdge`). The `reached` of a fact's `InvariantCheck` is the
  header's formula before any fact is added to it. Were it the
  formula with the facts, a question about one fact after a turn
  would suppose the other facts after that turn, and two false facts
  could each be proved from the other.
- **`#settleLoopFacts` runs once for a body.** After it every fact is
  proved or out, so no later question supposes a fact that is not
  proved. Both outcomes hold for every translation of the body. A
  fact that is proved is true of every run, whichever translation
  proved it. A fact that is out stays out: it is not asked about
  again in a translation that reads more bodies. It might be proved
  there, so a proof can be lost. No example of one is known.
- **Whether a failure is certain is asked without the facts that are
  not proved** (`#isReal`, "When a failure is a real one"). The
  variable of such a fact is held false in that question. Supposed
  true, the fact would be one more condition for getting to the
  check. Values of the loop's variables that break the fact would
  then not get to the check, and would count as avoiding the failure.
  No fixture's verdict rests on this.
- **A fact that is not proved does not decide which bodies are
  read** (`dependedOn`, `partsOutside` with `notSupposed`). A clause
  depends on a call when a question's formula has a variable made for
  the call ("How a callee's body is read"). A fact can name a call's
  result: `i >= start()` for a loop that begins at `start()`. The
  fact is part of the formula of every block past the header, so
  every clause past the loop has the call's variable in its question.
  If that counted, each of them would read the body of `start`. So
  `partsOutside`, which looks through a question's formulas for such
  variables, does not go into a fact that is not proved. Once the
  fact is proved, a clause past the loop does depend on the call.
  This rule changes which bodies are read and no fixture's verdict.

What it costs, measured on this package: nothing that shows in the
time of `zena check --verify`, which is 28 seconds with the facts and without
them. A clause that is proved without the facts gets two questions
where it got one. Asking about every fact of every function with an
unproved clause took 38 seconds, and the verdict of no clause of the
package depended on a fact.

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

A test program links the whole compiler, so compiling one takes most
of a minute, whichever test file it is built from. So the `test` script
builds one program for all of them, `test/all.zena`, which imports each
`test/*_test.zena` file's `tests` and runs them one after another. It
has a test that fails when a `*_test.zena` file is not among its
imports: add the import with the file. A file is still a test by itself
(`./target/release/zena test packages/verifier/test/report_test.zena`),
at the cost of a build of its own. Running every test takes about 20
seconds.

To check a new example by hand, run `./target/release/zena check --verify -v`
on it, after `./target/release/zena build ./packages/cli:build` when
this package has changed, and `dev/dump.zena` to see the ZIR.

## Pre-filter, strict traps, and proof records

- **`ValueAnalysis` pre-filter (`Verifier.useValueAnalysis`, default `true`)**:
  Before translating a body to SMT formulas, `Verifier.#verify` runs
  `compiler/codegen/ir/value-analysis` (`collectGuards = false`, with
  `allowGetter` bounded to the verified package scope). Checks already proved
  by fixed rules (and verified pure and trap-free when `static` or `debug`)
  are marked proved immediately without calling `SmtSolver`; when every check
  of a function settles and no traps are requested, `translate(...)` is
  skipped altogether. `Verifier.valueAnalysisProved` and
  `Verifier.solverQueries` expose counts for tests and measurements.
- **Strict trap checking (`Verifier.checkTraps`, `--verify=strict`)**: When
  `checkTraps` is enabled, `translate(...)` also records `TrapCheck`
  obligations for raw array index accesses (`ArrayBounds`) and integer
  `div`/`rem` instructions (`DivisionByZero`, `DivisionOverflow`).
  `ValueAnalysis.isTrapProvedSafe` pre-filters traps proved safe by ranges
  and orderings; the rest are asked of `SmtSolver` and reported in
  `Verifier.trapResults`.
- **Spec-only and `--trust-spec` modes**: `Verifier.specOnly` and
  `Verifier.onlySpecFor` skip non-`spec` clauses before running
  `ValueAnalysis` or `translate`, and `onlySpecFor` files are excluded from
  `Constructors` and `allowGetter` so dependency internals are never read.
  `Verifier.recordedSpecLookup` resolves dependency `spec` clauses from
  `zena-proofs.json` before invoking the solver; `Verifier.trustSpec`
  records uncached `spec` clauses as `ClauseResult.isTrustedSpec` so the
  CLI can print the skipped obligations.
- **Source-hashed proof records (`src/proofs.zena`)**: Each `ProofEntry` in
  `zena-proofs.json` is keyed by a SHA-256 hash (`proofHashFor`) over the
  normalized source (comments stripped, whitespace collapsed outside string
  literals) of the function, its clause, any refinement `where` conditions,
  called functions' signatures and contracts, and any `bodiesRead` bodies the
  proof depended on — independent of ZIR encoding, compiler version, or solver
  limits. `compilerVersion` and `solverLimit` are stored as metadata alongside
  each verdict so compiler upgrades do not invalidate dependency records.
