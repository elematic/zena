# Checks, Analysis and Proof

Status: **An overview, with proposals.** This document explains how a
compiler can know that something is true of a program, what Zena does
today, what other languages do, and how the compiler's passes could be
arranged so that more is known earlier. It defines the terms the other
documents use. [Decisions](#decisions) lists what is already decided
in other documents, what this document proposes, and what is open. The
document proposes a compiler pass that decides facts by fixed rules,
which it calls value analysis. A prototype of that pass is measured in
[Value analysis](#value-analysis); the prototype is on the branch
`verifier-ranges` and is not part of any build.

The detailed designs are in other documents, and this one links to
them: [contracts.md](contracts.md),
[refinement-types.md](refinement-types.md), [verifier.md](verifier.md),
[class-invariants.md](class-invariants.md),
[pure-functions.md](pure-functions.md),
[library-proofs.md](library-proofs.md) and [ir.md](ir.md).
[formal-verification.md](formal-verification.md) is an earlier survey
of proof assistants and of Dafny, SPARK, F\* and Lean. A proof
assistant is a tool in which a person writes a proof step by step and
the tool checks each step. This document does not repeat that survey.
It covers the ground between a type checker and a proof assistant,
which is where most of Zena's choices are.

## Overview

Take one method of the standard library's growable array:

```zena
push(value: T): void {
  if (this.#length == this.#buffer.length) {
    this.#grow();
  }
  this.#buffer[this.#length] = value;
  this.#length += 1;
}
```

Everyone who reads this class knows that `#length` is never negative.
Nothing in the program says so. So the compiler knows nothing about
`xs.length - 1` either. A person knows that the only bad value is
`-1`, for an empty array. To the compiler the expression is an `i32`
that could be any number.

There are three ways for the fact "`#length` is never negative" to
become something the language knows:

1. **Check it when the program runs.** Give the field the type
   `NonNegative` and test every value assigned to it. A wrong value
   stops the program at the assignment.
2. **Decide it in the compiler by fixed rules.** The compiler follows
   the code: the element write on the line before succeeded, so
   `#length` was a valid index, so `#length + 1` is at least 1 and
   does not overflow. No search is involved, and the answer comes in
   the time a type check takes.
3. **Prove it with a solver.** A separate tool turns the function into
   a logical formula and asks an automatic prover whether any input
   breaks the claim. This can prove far more than fixed rules, takes
   longer, and sometimes fails for reasons that are hard to explain.

Zena has the first and the third today: contract clauses and
refinement types are checked when the program runs, and `zena verify`
proves what it can with a solver. The second exists only for types and
for `null`. Most of this document is about the second way: how far
fixed rules can go, what it would mean for the build to require them,
and what the compiler needs so that they can run early and cheaply.
The document calls a compiler pass that applies such rules **value
analysis**.

The goal behind all of it is a language that is easy to use and much
safer than a traditional object-oriented or imperative language. Those
two aims pull against each other, and
[The goal and its costs](#the-goal-and-its-costs) says how this
document measures the pull.

## The goal and its costs

A safety feature has three costs, and a design is judged on all three:

- **Build time.** A check the compiler makes on every build has to be
  fast and has to take about the same time every build. A programmer
  who waits ten seconds after each edit stops running the tool.
- **What the programmer has to write.** Every fact the programmer must
  state is work, and facts that are obvious to a person are the most
  irritating to state. "A length is not negative" should not need a
  line of source at each use.
- **What the programmer has to understand when it fails.** An error
  that says "this value may be -1 here, because `pop` can run on an
  empty array" is usable. An error that says "could not prove the
  clause" is not, even when it is correct.

The studies of static analysis in industry agree on the third cost.
Engineers at Google and at Facebook report that developers act on a
finding when it arrives while they are working on the code, names one
place, is almost always right, and says what to do. They ignore tools
that report late, report many false alarms, or cannot say why
([Sadowski et al.][google-analysis], [Distefano et al.][fb-analysis],
[Johnson et al.][why-not]). Facebook's number is the one to remember.
One analysis, with the same findings, had a fix rate near zero when
its reports were a list produced overnight, and over 70% when the same
reports appeared in code review.

The same three costs explain where existing languages sit. A type
checker is fast, asks for types the programmer mostly wanted to write
anyway, and gives errors that name a line. A proof assistant can prove
anything and costs a great deal on all three. The languages in
[Other languages](#other-languages) are different attempts to get more
than a type checker gives for less than a proof assistant costs.

SPARK is a subset of Ada with a prover
([Languages with a second tool that proves](#languages-with-a-second-tool-that-proves)).
AdaCore and Thales, who have brought SPARK into large projects,
describe adoption in levels ([SPARK adoption guidance][spark-levels]).
The levels are useful for Zena because they separate what is cheap
from what is expensive:

| Level    | What is shown                                              |
| :------- | :--------------------------------------------------------- |
| Stone    | The code is in the checkable subset of the language        |
| Bronze   | Variables are initialized and data flows as stated         |
| Silver   | No run-time error: no overflow, no index out of bounds     |
| Gold     | Chosen key properties hold, such as "the result is sorted" |
| Platinum | The code does everything its specification says            |

Their advice is to aim for Silver first and to spend Gold on the units
that need it; Platinum is "not recommended during initial adoption".
Zena's type system already gives
most of Stone and Bronze. A length that is never negative and an index
that is in bounds are Silver. [Value analysis](#value-analysis) is aimed
at Silver, and `zena verify` at Gold.

## Terms

The documents on this subject use many terms from compilers and from
program verification. Each is defined here once, in the sense this
repository uses it.

### Knowing a fact

- **Fact.** Something true of a value at a point in the program, in
  every run that gets there: "`n` is at least 1 here", "`node` is not
  null here".
- **Run-time check.** Code the compiler puts in the program that tests
  a condition when the program runs and stops the program, by throwing
  or trapping, when the condition is false.
- **Trap** and **throw.** A WebAssembly trap ends the program and
  cannot be caught. A throw raises an `Error` that a `catch` can
  handle. An index out of bounds on a WebAssembly array traps; a
  failed contract clause throws a `ContractError`.
- **Static.** Done by the compiler or a tool before the program runs.
  **Dynamic** means done while it runs.
- **Sound.** An analysis is sound when everything it reports as true
  is true in every run. A sound analysis may fail to show a fact that
  is true. Every analysis in this document has to be sound, because
  the compiler acts on the results.
- **Complete.** An analysis is complete when it shows every fact that
  is true. No useful analysis of real programs is both sound and
  complete, so each one gives up some true facts. The question for a
  design is which ones.
- **Decidable.** A question is decidable when a procedure always
  answers it in finite time. Whether a Zena expression has type `i32`
  is decidable. Whether a loop keeps `i < n` true is not, in general.
- **Predictable.** Not a standard term. This document uses it for an
  analysis whose answer and running time a programmer can anticipate
  from the code in front of them. Fixed rules are predictable. A
  search is not.

### Kinds of analysis

- **Type checking.** Giving every expression a type by rules that
  follow the shape of the code, and refusing a program where the rules
  do not fit. Zena's checker is `packages/compiler/src/lib/checker/`.
- **Narrowing**, also called **flow typing** or **occurrence typing**.
  Giving a variable a more specific type inside the code a test
  guards: after `if (x != null)`, `x` is not null. The checker does
  this today. The theory is in [Tobin-Hochstadt and
  Felleisen][occurrence], who designed it for Typed Racket, and
  TypeScript's handbook has a readable account of the same idea
  ([Narrowing][ts-narrowing]).
- **Dataflow analysis.** Computing a fact for every point in a
  function by following its control flow until the facts stop
  changing. The classic framework is [Kildall's][kildall].
- **Abstract interpretation.** The general theory of dataflow
  analysis: run the program on summaries of values in place of the
  values. The summary of an integer might be a range. The theory says
  when such an analysis is sound and guarantees that it ends
  ([Cousot and Cousot][cousot77]). [Møller and
  Schwartzbach][spa-book] is a free textbook, and [Rival and
  Yi][rival-yi] is a shorter introduction.
- **Abstract domain.** The kind of summary an abstract interpretation
  uses. [What value analysis can track](#what-value-analysis-can-track)
  lists the useful ones.
- **Interval analysis**, also **range analysis.** Abstract
  interpretation where the summary of a number is a lowest and a
  highest value.
- **Widening.** What an abstract interpretation does to end at a loop.
  If a counter's range grows on every pass over the loop (`0..1`,
  `0..2`, `0..3`), the analysis stops counting and moves the upper
  bound straight to the largest value of the type.
- **Value analysis.** Zena's name for a compiler pass that decides
  facts about values by fixed rules, with no solver: an abstract
  interpretation of each function over ranges and a few other
  summaries. Frama-C uses the name for the same kind of pass. The same
  idea appears below as "the second way", "fixed rules" and "a weak
  prover". [Value analysis](#value-analysis) describes the prototype.
- **Flow-sensitive.** An analysis is flow-sensitive when the fact it
  has for a variable can differ from one point to another. Narrowing
  is flow-sensitive. A variable's declared type is not.
- **Relational.** A fact is relational when it relates two values:
  `i < xs.length`. A range is not relational: it relates one value to
  constants.
- **Verification.** Showing, for every possible input, that a program
  meets a stated property. In this repository the word means the
  solver-based tool, `zena verify`.
- **Verification condition.** The logical formula a verifier builds
  from a function and a claim. The claim holds when the formula has no
  solution that breaks it.
- **SAT solver** and **SMT solver.** A SAT solver searches for values
  of boolean variables that make a formula true. An SMT solver does
  the same for formulas over numbers, arrays and other structures.
  Zena's are `packages/sat` and `packages/smt`. [De Moura and
  Bjørner][smt-cacm] is a readable introduction.
- **Counterexample.** The values a solver finds that break a claim.
  `zena verify` prints them: "fails for `n = -1`".
- **Modular verification.** Verifying a function against the stated
  contracts of the functions it calls, never their bodies. A change to
  one body then cannot break the proof of another function. The rules
  for proving a statement from its parts are [Hoare's][hoare69], and
  the division of duties between caller and function is Meyer's
  [design by contract][meyer92].

### Stating a fact

- **Contract.** What a function promises and demands, written with the
  function. In Zena these are clauses ([contracts.md](contracts.md)).
- **Precondition** (`requires`). What must be true when a function is
  called. Making it true is the caller's job.
- **Postcondition** (`ensures`). What the function promises is true
  when it returns.
- **Loop invariant** (`invariant`). A condition that is true each time
  a loop is about to test whether to go round again. A verifier cannot
  see what a loop does after "any number of turns", so it relies on
  the invariant. [Furia, Meyer and Velder][loop-invariants] survey how
  invariants are found.
- **Class invariant.** A condition that is true of every object of a
  class whenever outside code can see the object
  ([class-invariants.md](class-invariants.md)).
- **Refinement type.** A type with a condition:
  `type NonNegative = i32 where (self >= 0)`
  ([refinement-types.md](refinement-types.md)). The term is from
  [Freeman and Pfenning][freeman-pfenning], and [Jhala and
  Vazou][refinement-tutorial] is the modern tutorial.
- **Proof obligation**, or **obligation.** One thing that has to be
  shown: "this assignment gives the field a value that is not
  negative".
- **Marker.** In Zena, the word before a clause that says who is
  responsible for it: none, `debug` or `static`
  ([What Zena does today](#what-zena-does-today)).
- **Specification.** All the contracts and types of a piece of code
  taken together: what it is supposed to do, as opposed to how.

### The compiler

- **Pass.** One walk over the whole program, or over each function,
  that computes something or changes the representation.
- **Syntax tree**, or **AST.** The program as the parser leaves it: a
  tree of declarations, statements and expressions.
- **Intermediate representation**, or **IR.** A form of the program
  between the syntax tree and the output, designed for analysis.
  Zena's is **ZIR** ([ir.md](ir.md)).
- **Lowering.** Translating a function into a form closer to the
  output: from the syntax tree to ZIR, and from one form of ZIR to a
  more concrete one.
- **Control-flow graph**, or **CFG.** A function as a graph. Each node
  is a **basic block**, a run of instructions with no branch in the
  middle. Each edge is a possible jump from the end of one block to
  the start of another.
- **SSA**, static single assignment. An IR in which every value is
  defined exactly once. `i += 1` does not change `i`; it defines a new
  value. A fact about a value then stays true wherever the value is
  used, which is what makes dataflow analysis simple
  ([Cytron et al.][ssa-cytron]).
- **Block parameter.** Where two paths meet and each brings its own
  value for a variable, the block takes a parameter and each edge
  passes an argument. Other compilers call this a phi function;
  [Appel][appel-ssa] shows they are the same thing.
- **Dominates.** Block A dominates block B when every path to B goes
  through A. A fact established in A holds in every block A dominates.
- **Reachability.** Working out which functions, classes and generic
  instantiations the program can actually use, starting from its entry
  points. Zena uses rapid type analysis, **RTA**
  ([Bacon and Sweeney][rta]).
- **Monomorphization**, also **specialization.** Compiling a separate
  copy of a generic function for each type argument it is used with.
- **Virtual call.** A call that picks its target at run time from the
  object's class. **Devirtualization** is replacing one with a direct
  call when only one target is possible.
- **Open ZIR** and **concrete ZIR.** The two forms of ZIR in the
  pipeline this document proposes. Open ZIR (matching
  [library-proofs.md](library-proofs.md) and
  [verifier.md](verifier.md)) is what lowering makes from one function
  by itself under an open-world assumption: generic type parameters
  are still open, and answers that need the whole program, such as
  which function a method call runs, are left as names. Concrete ZIR
  has those answers filled in. (This leaves **template ZIR** for the
  generic-body copying optimization in
  [template-zir.md](template-zir.md).) Both steps are called lowering
  here ([Lowering in two stages](#lowering-in-two-stages)).
- **Bounds-check elimination.** Removing an index check that the
  compiler has shown cannot fail. Zena has two kinds of index check.
  One is inside the WebAssembly instruction that reads an array
  element: the engine makes that check, and Zena cannot remove it. The
  other is code in a Zena library, such as the test at the top of
  `GrowableArray`'s index operator that throws for an index past
  `length`. Zena can remove the second kind, and can report at compile
  time an access of either kind that is not shown to be safe.

## Three ways to know a fact

### Checking at run time

The compiler emits a test. `requires (n > 0)` becomes a comparison and
a throw at the top of the function; `x as NonNegative` becomes the
same for the type's condition.

A run-time check needs nothing from the programmer beyond the
condition, and it is always right about the run it is in. Its limits
are that it finds a fault only on the inputs that are actually tried,
that it costs time in every run, and that it turns a wrong value into
a stopped program, which is better than a wrong answer and still a
failure.

Eiffel built a language around this ([Meyer][meyer92]). A contract is
documentation that is executed, so it cannot go stale. Zena's unmarked
clauses work the same way.

### Deciding by fixed rules

The compiler follows the code with a fixed set of rules and keeps what
it learns. Type checking is the familiar case. Three properties make a
rule-based analysis something a build can require:

- **Local.** It needs the function and the signatures of what the
  function calls, and nothing else.
- **Predictable.** The rules are fixed and there is no search, so the
  same code gives the same answer in about the same time.
- **Explainable.** A failure names one line and one missing fact.

Type checking, null checking, definite initialization and Rust's
borrow checking all have the three properties. Each of them proves
something about every run of the program. They are proofs, and nobody
calls them verification, because they never surprise the programmer.

The cost is that fixed rules give up on true facts that need
reasoning the rules do not have. A programmer then has to restructure
the code or state the missing fact.

### Proving with a solver

A verifier builds a formula that says "some input breaks this claim"
and asks a solver for a solution. No solution means the claim is
proved. A solution is a counterexample.

A solver can relate many values, reason about arithmetic, and follow a
chain of facts no fixed rule anticipated. The price is in two of the
three properties above:

- **It is not predictable.** The solver searches. Most questions take
  milliseconds and some never finish. A small edit that has nothing to
  do with a proof can make the proof time out. [Zhou et
  al.][mariposa] measured this on 17,043 solver questions from six
  verified systems. They changed each question in ways that should not
  matter, such as renaming symbols and reordering assertions, and the
  solver's answer changed for 2.6% of them. In a project with
  thousands of proofs, an unrelated edit then regularly breaks one.
- **It is hard to explain.** When a proof fails without a
  counterexample, the tool can say only that it did not find a proof.

The retrospective on Spec#, Microsoft's verified dialect of C#, is the
best account of what this costs programmers ([Barnett et
al.][specsharp]). Its authors write that a demonstration gives
programmers "a romantic enthusiasm that does not correspond to
verification reality".

### The space between

Three ideas sit between these and recur throughout this document.

**A proof removes a check.** Ada puts a check on every assignment to a
type that has a range, such as its `Natural`. SPARK's prover runs separately, and a project that has
proved a check may compile without it. The program is safe either way;
proof only makes it faster. [Flanagan][hybrid] calls the general idea
hybrid type checking: prove what can be proved, refuse what is shown
to be wrong, and check the rest when the program runs. [Bader, Aldrich
and Tanter][gradual-verification] apply the idea to verification:
where the programmer leaves a specification imprecise, the verifier
accepts it and a run-time check enforces it.

**A weak prover is required.** Wuffs has a prover so simple that it
never searches, and requires every check to pass it. What it cannot
show, the programmer states. The build stays fast and nothing is
checked at run time.

**A slow proof becomes a fast check.** Finding a proof is the hard
part: the loop invariant, the intermediate bound. Checking that each
step follows from the one before is easy. A slow tool can find the
facts once and write them into the source as clauses, and a pass of
fixed rules can re-check them on every build.

## What Zena does today

- **Types and narrowing.** The checker gives every expression a type
  and narrows by tests: `null`, classes, enum and sealed cases, tuple
  shapes, and refinement types (`if (n is Port)`). It keeps a small
  flow graph for narrowing a `var` local, for use after a move, and
  for what may be held across an `await`
  (`packages/compiler/src/lib/analysis/flow.zena`).
- **Contracts, checked when the program runs.** `requires`, `ensures`
  and `invariant` clauses, and `old(e)` ([contracts.md](contracts.md)).
- **Refinement types.** `type Port = i32 where (self > 0 && self <
65536)`. A literal is checked at compile time. `n as Port` runs the
  condition, and `n is Port` tests it. A plain `i32` is not accepted
  where a `Port` is expected: the programmer writes the cast
  ([refinement-types.md](refinement-types.md)).
- **`zena verify`.** A separate command. It lowers a package to ZIR,
  turns each function into formulas and asks the solver about each
  clause and each cast ([verifier.md](verifier.md)). No build runs it.

Each clause has one of three markers, which say who is responsible
([verifier.md](verifier.md), "Builds"):

| Marker   | When the program runs            | Proof                     |
| :------- | :------------------------------- | :------------------------ |
| none     | checked, in every build          | attempted, never required |
| `debug`  | checked in test and debug builds | attempted, never required |
| `static` | never                            | required                  |

So for an unmarked or `debug` clause, Zena today has the Ada and SPARK
arrangement: a run-time check that a separate tool tries to prove. A
`static` clause is the Dafny arrangement: no check, and the proof has
to exist.

What Zena does not have is the second way of the overview. Nothing in
a build decides a fact about a number. Apart from a literal, no clause
and no value of a refinement type is ever shown to pass by the
compiler itself.

## The example of a length

The question that started this document was how to say that
`GrowableArray.length` is never negative. Typing the private field
makes the fact a type:

```zena
type NonNegative = i32 where (self >= 0);

final class GrowableArray<T> {
  var #length: NonNegative = 0;

  length: NonNegative {
    get {
      return this.#length;
    }
  }
  …
}
```

The name of the type is open. Ada calls its equivalent `Natural`, and
the Checker Framework's qualifier is `@NonNegative`.

Every reader of `xs.length` now has the fact for free. The cost moves
to the four places that assign the field: the initializer, the
constructor, `push` and `pop`. What does `this.#length += 1` mean when
the right-hand side is a plain `i32`? There are four possible rules.

| Rule | A plain `i32` assigned to a `NonNegative`              | Who does this         |
| :--- | :----------------------------------------------------- | :-------------------- |
| A    | An error until the programmer writes `as NonNegative`  | Zena today            |
| B    | Accepted, and the compiler inserts the run-time check  | Ada                   |
| C    | Accepted with no check, and a solver proof is required | Dafny, Liquid Haskell |
| W    | Accepted only if the build's fixed rules prove it      | Wuffs                 |

Under rule A, the class has to repeat a cast at each write:
`this.#length = (this.#length + 1) as NonNegative;`. The cast repeats
what the field's type already says, even when the surrounding code
already shows the value is non-negative.

Rule B avoids the cast by silently inserting a run-time check whenever
a plain `i32` is used where a `NonNegative` is expected. That trades
away two things Zena relies on: visibility of checks and throws, and
compile-time separation between refinement types.

This document proposes a variant of rule W, applied uniformly across
all packages
([Refinement types and explicit checks](#refinement-types-and-explicit-checks)).
A small, specified set of fixed flow rules checks each assignment to a
refinement type. When the rules prove the predicate, the compiler
accepts the value with no cast and no run-time check. When they do not,
the compiler reports an error naming the missing fact, and the
programmer either adds a guard, adds a solver-proved `static assert`,
or writes an explicit `as` cast to check the condition at run time.
Every run-time check stays visible in the source, and there is no
split between strict and non-strict packages.

A trial on the real class shows what fixed rules can prove. In
the trial the field has the type `NonNegative` under today's rule A,
so each assignment is written with a cast. The prototype of
[value analysis](#value-analysis) was then run over the class, to
see which casts its rules show can never fail. Those are the
assignments the flow rules would accept with no cast. The trial was a
measurement and is not in the repository.

- Value analysis shows that the constructor's cast cannot fail (an
  array's length is not negative), and `push`'s (the element write on
  the line before succeeded, so `#length` is at most one below the
  largest `i32`).
- Value analysis does not show it for `pop`, and that is correct:
  `pop()` on an empty array does produce -1. `pop` needs a
  precondition
  ([Failure of a precondition](#failure-of-a-precondition)).
- No clause had to be added anywhere.

Typing the public getter `NonNegative` stopped 38 places from
compiling, among roughly 4,000 Zena files in the repository:

| Count | Kind                                                                                                                              |
| ----: | :-------------------------------------------------------------------------------------------------------------------------------- |
|    30 | `var i = xs.length;` followed by arithmetic on `i`                                                                                |
|     7 | A generic call such as `equal(xs.length, n)`, where `T` is inferred as `NonNegative` and the plain `i32` argument is then refused |
|     1 | An HTML template whose hole accepts an `i32` and not a `NonNegative`                                                              |

[Local variables](#local-variables) is about the 30. The 7 need a rule
for type inference: when one argument has a refinement type and
another has its base type, `T` is inferred as the base type.
TypeScript does the same with literal types: for
`equal<T>(a: T, b: T)`, the call `equal("a", s)` with `s: string`
infers `T` as `string`. The 1 is fixed by letting a template's hole
take a refinement of the type it accepts.

## Other languages

Each language below is a different answer to the same question: where
between a type checker and a proof assistant to stand. The table
summarizes, and the notes after it say what Zena can take from each.

| Language or tool            | What is proved before the program runs    | By what                      | Run-time checks                    |
| :-------------------------- | :---------------------------------------- | :--------------------------- | :--------------------------------- |
| Java, C#, Go, Swift         | Types                                     | Fixed rules                  | Bounds, null, casts                |
| TypeScript                  | Types, with narrowing by tests            | Fixed rules                  | (JavaScript's own)                 |
| Kotlin                      | Types, with narrowing by tests            | Fixed rules                  | Bounds, casts, interop null checks |
| Rust                        | Types, ownership, borrowing               | Fixed rules                  | Bounds, overflow in debug builds   |
| Go's `prove` pass, LLVM     | Ranges and orderings, to remove checks    | Fixed rules                  | Those it cannot remove             |
| Checker Framework (Java)    | Declared qualifiers such as "is an index" | Fixed rules                  | Java's own                         |
| Wuffs                       | Every bound and every overflow            | Fixed rules, required        | None                               |
| Eiffel                      | Types                                     | Fixed rules                  | Contracts                          |
| Ada                         | Types                                     | Fixed rules                  | Ranges, contracts                  |
| SPARK (Ada with proof)      | Absence of run-time errors, and contracts | Solver                       | Optional once proved               |
| .NET Code Contracts         | Contracts, where it can                   | Fixed rules                  | Contracts, optional                |
| Liquid Haskell, Flux (Rust) | Refinement types                          | Solver, restricted logic     | None                               |
| Dafny, F\*, Verus           | Full contracts                            | Solver                       | None                               |
| Lean, Rocq                  | Anything that can be stated               | Proofs the programmer writes | None                               |

### Languages that check when the program runs

**Eiffel** introduced design by contract: `require`, `ensure` and
class invariants are executed, and a build can switch levels of
checking off ([Meyer][meyer92]). Two of its rules are worth keeping.
A failed precondition is the caller's fault and a failed postcondition
is the function's. And a function's body never tests its own
precondition a second time, because the contract already did. Meyer's
book calls the second rule the non-redundancy principle: "Under no
circumstances shall the body of a routine ever test for the routine's
precondition" (_Object-Oriented Software Construction_, 2nd edition,
section 11.6).

**Ada** has ranged types (`subtype Natural is Integer range 0 ..
Integer'Last`) and, since Ada 2012, contracts and subtype predicates.
An assignment that is out of range raises `Constraint_Error`. No cast
is written. This is rule B.

### Languages with a second tool that proves

**SPARK** is a subset of Ada with a prover, GNATprove. It generates
the same checks Ada would run, as proof obligations, and hands them to
SMT solvers. A project picks a level
([The goal and its costs](#the-goal-and-its-costs)) per unit.

SPARK's library shows a limit worth knowing. The formal containers
have their contracts written in SPARK and their implementation written
outside it. GNATprove proves that a program uses a container
correctly, against the contracts. It does not prove that the container
does what its contracts say; that part is trusted
([SPARK user's guide, "SPARK Libraries"][spark-libraries]). A proved
standard library is more than SPARK itself has.

**.NET Code Contracts** had a static checker, Clousot, "based on
abstract interpretation instead of solely relying on a theorem prover"
([Fähndrich and Logozzo][clousot]). Its array-bounds domain,
Pentagons, is described in
[What value analysis can track](#what-value-analysis-can-track). Code
Contracts is not supported in .NET 5 and later, and its repository is
archived ([Code Contracts][code-contracts]). The Spec# retrospective
is worth reading for why a contract system added to an existing
language and library was hard to sustain.

**Frama-C**, for C, has both kinds of prover over one annotation
language: Eva is an abstract interpreter, and WP is a solver-based
verifier. A project runs Eva first and sends what is left to WP. This
is the arrangement [verifier.md](verifier.md) calls "provers in turn".

### Languages where proof is the build

**Dafny** verifies every method before compiling it. Assigning an
`int` to a `nat` needs no cast, because the assignment is a proof
obligation. `nat` is itself a refinement of `int`, which Dafny calls a
subset type: `type Pos = i: int | i > 0 witness 1`. The compiled
program has no checks except where the programmer writes `expect`,
which is Dafny's run-time check. The price is that every build waits
for the solver, and that an unrelated edit can break a proof
([Proving with a solver](#proving-with-a-solver);
[Leino][dafny], [Leino, _Program Proofs_][program-proofs]).

**Liquid Haskell** and **Flux** restrict core refinements to
quantifier-free linear arithmetic and uninterpreted functions, which
avoids quantifier instantiation and makes solver queries far more
predictable in practice than Dafny's (though combinatorial search can
still make hard queries slow — just as bit-vector arithmetic is
theoretically decidable yet still subject to search blowup). Both also
infer many refinements so that the programmer writes fewer ([Rondon,
Kawaguchi and Jhala][liquid-types], [Vazou et al.][liquid-haskell],
[Lehmann et al.][flux]). Flux is the closest existing design to
refinement types in a language with mutation: a mutable local's
refinement changes at each assignment, and loop invariants are
inferred.

**Whiley** is a research language that has flow typing and a verifier
in one compiler. Its verification is a step the programmer turns on
([Whiley][whiley], [Pearce][whiley-flow]).

### Compilers that decide by fixed rules

**Wuffs** is Google's language for decoders of file formats such as
PNG and GIF. It compiles to C with no run-time checks, and it has no
solver ([Wuffs][wuffs]).

- A type can carry a range: `base.u32[..= 4095]`.
- Every array index, every arithmetic operation and every assignment
  into a ranged type has to be shown safe at compile time.
- The compiler uses interval arithmetic on each expression, and a list
  of facts it collects from `if` and `while` conditions and from
  assignments.
- When that is too weak, the programmer supplies the missing fact with
  an `assert`, naming one rule from a fixed list where a rule is
  needed: `assert n_bits < 12 via "a < b: a < c; c <= b"(c: width)`.
  An assert has no effect when the program runs. A loop states its
  invariants with `pre`, `inv` and `post`.
- There is no conversion that is checked when the program runs. A
  conversion to a ranged type has to be shown safe like everything
  else.

The compiler checks reasoning and never searches for it. Its
documentation describes it as "a proof checker, not an SMT solver or
automated theorem prover", and as "fast (and dumb) instead of smart
(and slow)" ([bounds checking][wuffs-bounds],
[assertions][wuffs-assertions]). That is why it is fast and why its
errors are explainable.

The cost shows in the same documentation: "a bare `i = i + 1` will
never pass", because nothing shows that the result stays in the
variable's range. The programmer writes `if i <= 4 { i = i + 1 }`.

**Go's compiler** has a pass named `prove` that runs on SSA. It keeps
a table of what it knows about single values and about the order
between pairs of values, learned from the branches that dominate each
block, and uses it to delete bounds checks and branches whose outcome
is known, a test of `p != nil` among them ([prove.go][go-prove]). A
companion file finds loop counters and their limits. The pass never
rejects a program. **LLVM** has passes of the same kind, and lets a
front end hand it facts: a range for a loaded value, or any condition
through `llvm.assume` ([LangRef][llvm-range]). [Bodík, Gupta and
Sarkar][abcd] is the paper to read on removing bounds checks this way.

**The Checker Framework's Index Checker** for Java is the closest
precedent to what this document proposes for Zena ([Kellogg et
al.][index-checker], [manual][index-checker-manual]). Fields,
parameters and returns carry declared qualifiers: `@NonNegative`,
`@IndexFor("xs")`, `@LTLengthOf("xs")`. Local variables carry none: a
dataflow pass works out what is known of each local at each point
(the manual's "Type refinement" section). There is no solver. The
authors ran it on large Java programs and found real bugs with few
annotations per thousand lines. One limit: the manual says the checker
"does not check for arithmetic overflow", so an index computed by
arithmetic that wraps is accepted. Zena's pass cannot make that
choice, because the compiler would act on the result.

**Rust's borrow checker** is the largest example of a required,
rule-based proof. It also shows where such a proof should run. Rust
added MIR, an IR that is a control-flow graph
([Introducing MIR][rust-mir]), and then moved borrow checking onto it:
"Whereas previously lifetimes were based on the abstract syntax tree,
we now propose lifetimes that are defined via the control-flow graph"
([RFC 2094][rust-nll]). Swift does the same. Its mandatory passes run
on SIL, its IR, and report errors such as a use of an uninitialized
variable ([SIL][swift-sil]).

### What to take from them

- Nothing between "types" and "full contracts with a solver" is common
  in a general-purpose language. Wuffs and the Index Checker are the
  two that require a rule-based proof of numeric facts, and both stay
  usable by keeping the rules small.
- The systems that programmers kept using do the cheap analysis first
  and make its result visible where the programmer is working.
- Every solver-based system has the stability problem. The ones that
  manage it either restrict the logic (Liquid Haskell) or confine the
  solver to a separate step that does not block a build (SPARK).

## Classes of proof

Obligations differ in what it takes to settle them. Three classes are
useful:

1. **Facts along control flow.** "After `if (n == 0) return`, `n` is
   not 0." One pass over the function with fixed rules.
2. **Arithmetic without loops or objects.** "If `lo <= hi` then
   `lo + (hi - lo) / 2 <= hi`." A solver usually answers at once and
   occasionally does not.
3. **Everything else.** What a loop computes, what an object's fields
   hold after a call, what is true of every element of an array.

An obligation also has a **footprint**: how much of the program a
proof of it reads.

1. The function, and the signatures and contracts of what it calls.
2. Other function bodies in the same package.
3. The whole program, for example the set of classes that implement an
   interface.

`zena verify` already tries the smallest footprint first and records
which bodies each proof read. In `packages/smt` it proves 52 of the
package's 179 clauses and casts: 38 need only the function and
signatures, and 14 read other bodies. (Fifty of the 52 are
obligations at calls, which is the count
[Value analysis](#value-analysis) uses.)

A statement in the source moves a proof inward on both scales. "The
length is never negative" as something to discover needs every method
of the class. As the type of the field, it becomes one small
obligation at each assignment, each in class 1 with footprint 1. This
is the main reason to state a fact as a type or a clause even when a
tool could find it.

## What value analysis can track

Interval analysis is often described with integers, and the scheme is
general. The pass keeps a small summary for each value, updates it at
each instruction, and refines it on each side of a branch.

| Kind of value                  | Summary                                 |
| :----------------------------- | :-------------------------------------- |
| Integers and floats            | A range                                 |
| Booleans                       | Known true, known false, or either      |
| References                     | Null, not null, or either               |
| Objects                        | The set of classes the object can have  |
| Enums and sealed classes       | The cases that remain                   |
| Arrays and strings             | A range for the length                  |
| Any value of a refinement type | "Has passed the check of type `R`"      |
| A call that changes nothing    | "The same call gave this result before" |

Null and class narrowing are the oldest members of this family, and
the checker does them today. The last two rows are how the pass
handles a condition it cannot compute with. It cannot derive
`isPrime(n)` from arithmetic. It can carry "`isPrime(n)` was tested
and was true" from the test to a use.

Summaries of one value cannot say `i < xs.length`. That needs a
**relational domain**, and there is a ladder of them, each more
precise and more costly:

- **Pentagons**: a range for each value, plus facts of the form
  `x < y`. Built for array bounds in Clousot, and nearly as cheap as
  ranges ([Logozzo and Fähndrich][pentagons]).
- **Difference bounds and octagons**: facts of the form
  `±x ± y <= c` ([Miné][octagon]).
- **Polyhedra**: any linear inequality. Precise, and too slow for a
  compiler.

Wuffs, Go and the Index Checker all use something at the Pentagons
level, and so would Zena.

Outside any such pass: a fact over many values at once (`rows *
columns == size`), a fact about every element of an array, and what a
loop computes beyond the bounds of its counter.

One property of machine integers shapes every rule. An `i32` wraps:
adding 1 to the largest value gives the smallest. So "`i` starts at 0
and is only incremented" does not show `i >= 0`. It is shown when
something bounds `i` from above, and a loop test such as `i < n` does
that. Wuffs refuses arithmetic that it cannot show stays in range,
which is why its programmers see errors about overflow.

### Facts that are not about numbers

A refinement type's condition can be about anything:

```zena
type AbsolutePath = String where (self.startsWith('/'));
```

Rules can handle such a type at three levels, each a separate piece of
work.

1. **The condition as a test that was passed.** The pass does not
   look inside `startsWith`. It carries "this value passed
   `AbsolutePath`'s condition" from a test to a use. After
   `if (p is AbsolutePath)`, or after `if (p.startsWith('/'))` by the
   rule that the same call gives the same result, `p` can be passed
   where an `AbsolutePath` is expected. This works for every
   refinement type and every predicate, and the prototype has it.
2. **The condition computed on a constant.** `'/usr/lib'` passes and
   `'usr/lib'` does not, and the compiler can say so by running the
   condition at compile time. The checker's evaluator for literals
   handles integers and comparisons today, and gives up on a call
   ([refinement-types.md](refinement-types.md), "The literal
   evaluator"). Evaluating calls of functions that change nothing
   would cover strings, and would also fold a call such as
   `equal(1, 1)` to its answer.
3. **A summary made for the kind of value.** For strings the known
   summaries are a constant, a known prefix or suffix, minimum length,
   the set of characters that may occur, and a regular expression
   ([Costantini, Ferrara and Cortesi][string-domains]). A small rule
   tracking constant prefixes, suffixes and minimum length across
   concatenation and template literals is simple enough to include in
   the specified flow rules: `'/' + name` and `` `/${dir}/${file}` ``
   then satisfy `AbsolutePath` with no cast and no solver. TypeScript
   expresses the same kind of string shape directly in its type system
   with template literal types such as `` `/${string}` ``
   ([Template literal types][ts-template]), which are useful on their
   own and pair naturally with string refinements in Zena.

Where no summary reaches, the fact comes from a signature. A function
`join(base: AbsolutePath, part: String): AbsolutePath` says that its
result is absolute. Its own body shows that by a cast or a proof, and
callers need no rule about strings.

The Checker Framework shows how far rules go without numbers. Beside
the Index Checker it has checkers for regular expressions, format
strings, values known to be constants, units of measure, and tainting,
which keeps untrusted input from reaching a place that needs trusted
input. Each is a set of qualifiers with fixed rules and the same
flow-sensitive refinement of locals, and none uses a solver
([Regex Checker][cf-regex], [Constant Value Checker][cf-constant],
[Tainting Checker][cf-tainting]).

### The name of the pass

The pass is called value analysis: it tracks what is known of each
value, of any type, and the term is established. Two names were
set aside. "Fast pass" says nothing of what the pass does, and "range
checker" is too narrow, since ranges are one summary among several.
Names in use for the same thing:

| Name                                                          | Who uses it             |
| :------------------------------------------------------------ | :---------------------- |
| Value range propagation                                       | GCC                     |
| Correlated value propagation                                  | LLVM                    |
| `prove`                                                       | Go's compiler           |
| Bounds checking, with a list of "facts"                       | Wuffs                   |
| Value analysis                                                | Frama-C (Eva)           |
| Flow-sensitive type refinement                                | The Checker Framework   |
| Flow analysis, the tool beside proof ([GNATprove][spark-run]) | SPARK                   |
| Abstract interpretation                                       | The research literature |

None is named for being rule-based.

## Value analysis

A prototype of the pass exists, in the verifier package, as the class
`RangeAnalysis`. The prototype is an abstract interpretation of one
function at a time. It reads the ZIR the verifier receives and is used
by no command. A development tool runs the prototype beside the solver
and compares the two answers on each obligation.

### Rules

The prototype has four rules and two readings of code that feed them.

1. **Ranges along control flow.** A constant, an array's length and a
   refinement type's condition give a value its first range. An
   operation gives its result a range from its operands, or the full
   range of the type when the operation can wrap. A branch narrows the
   range on each side. Where paths meet, the range covers both. A
   bound that keeps growing at a loop goes to the type's limit, which
   is widening. Past
   an array access, the index was in bounds.
2. **The same call gives the same result.** Suppose the code tests
   `if (isSmall(n))` and then calls a function that has
   `requires (isSmall(n))`. When `isSmall` changes nothing and nothing
   it reads was assigned in between, the two calls are one value. The
   verifier already computes, for each function, which fields and
   module variables a call may write and read, and the pass takes
   "changes nothing" from that ([verifier.md](verifier.md), "State
   and calls"). The Checker Framework carries a fact about a call from
   a test to a use in the same way, for a method marked `@Pure`
   ([manual][cf-purity]).
3. **Tests that are known to have passed.** In ZIR a boolean is an
   integer, and true is any value but zero. Past `if (isSmall(n))`,
   the pass records that the call's result is not zero. For
   `if (a != null && isSmall(n))`, ZIR has two paths that meet before
   the `if` branches. The pass sees that the combined result can be
   true only on the path where both tests passed, so inside the `if`
   it keeps the facts of that path. `||` is the mirror image.
   Narrowing in TypeScript and in Zena's checker treats `&&` and `||`
   the same way ([Narrowing][ts-narrowing]).
4. **The order of two values**, at the Pentagons level. The pass keeps
   facts of the form `a <= b` and `a < b`.
   - A branch's test gives one: inside `while (i < n)`, `i < n`.
   - Adding or subtracting a constant carries them: from `i < n`,
     `i + 1` does not wrap and `i + 1 <= n`.
   - A loop's variable keeps an order when every way into the top of
     the loop has it, and the other value is not computed again with a
     different result inside the loop. For `var i = 0; while (i < n) {
i += 1; }` with `n >= 0`, the entry has `0 <= n` and the turn has
     `i + 1 <= n`, so `i <= n` holds at the top of every turn. That is
     the loop invariant a programmer would otherwise write.
   - An order is between two values, and a value never changes, so no
     assignment or call takes an order away.

The two readings:

- **Every read of one array's length is one value**, since a length
  never changes.
- **A call of a getter that only returns a field is a read of the
  field.** `xs.length` on a `GrowableArray` is then the field
  `#length`, forgotten when something may assign the field. This reads
  the body of a function in another package, which the rule for
  packages does not allow a proof to do
  ([Packages](#packages)). A field declared with a public getter,
  `var(#length) length`, would put the same fact in the signature.

With the order rule the pass can answer two more questions, which the
measuring tool counts:

- **Is an array access in bounds?** The index is at least 0 by its
  range and below the array's length by an order.
- **Can a call trip the callee's entry guard?** An entry guard is a
  test that throws before the function has called or assigned
  anything, such as the range test at the top of `GrowableArray`'s
  index operator. At a call, the pass follows the callee's guard with
  what the caller knows of the arguments. A guard whose throw is never
  reached could be skipped for that call
  ([Failure of a precondition](#failure-of-a-precondition)). Following
  a guard reads the callee's body, as the getter reading does. Across
  a package boundary the rule for packages allows that only if the
  guard is written as a `requires` clause, which is part of the
  signature.

### Measurement

All counts are of the code as it is today, with no clause or type
added for the pass. "Solver proves" is what `zena verify` proves.

Obligations at calls, which are the `requires` clauses of callees:

| Package             | Obligations | Solver proves | The pass |
| :------------------ | ----------: | ------------: | -------: |
| `packages/sat`      |          20 |            12 |        6 |
| `packages/smt`      |         173 |            50 |       34 |
| `packages/verifier` |         271 |            17 |       16 |

On the verifier's own test programs:

| Kind              | Checks | Solver proves | The pass |
| :---------------- | -----: | ------------: | -------: |
| `ensures`         |    389 |           270 |       87 |
| Loop invariants   |     24 |            18 |        7 |
| `requires`, calls |    213 |           159 |       85 |
| Casts             |     12 |             7 |        3 |

Bounds and guards, where no solver result exists to compare with:

| Code                            | Array accesses shown in bounds | Entry guards shown never to throw, at calls |
| :------------------------------ | -----------------------------: | ------------------------------------------: |
| `packages/sat`                  |                      20 of 403 |                                     0 of 13 |
| `packages/smt`                  |                      23 of 105 |                                   18 of 165 |
| `packages/verifier`             |                      17 of 397 |                                   86 of 445 |
| The standard library it reaches |                   450 of 9,811 |                                             |

The last row counts the standard library functions that the verifier
package's compile lowers, a generic function once for each type
argument.

Time for the pass itself, without the compile that produces the ZIR:

| Code                | Lines  | Functions | The pass |
| :------------------ | :----- | --------: | -------: |
| `packages/sat`      | 2,805  |       128 |    87 ms |
| `packages/smt`      | 3,688  |       227 |   249 ms |
| `packages/verifier` | 11,933 |       474 |   910 ms |

The compile of the verifier package, which includes the compiler it
imports, takes about 18 seconds, so the pass adds about a twentieth.
The prototype is not optimized: it copies its facts at every branch
and analyses a callee again at every call of it.

Findings:

- **The pass never settled an obligation that the solver shows to
  fail**, on anything it was run on. That is the minimum for
  soundness, and it is evidence, not a proof of the pass.
- **Ranges alone do very little on real code.** With rule 1 only, the
  pass settled 4 of the 50 in `packages/smt`. Real clauses are
  predicates written as calls: `isBoolean(t)`, `#sameWidth(a, b)`,
  `!this.has(key)`. Rules 2 and 3 are what settle them, and the
  pattern they settle is "the code tested it, then called the function
  that requires it".
- **The order rule settles the counting loops.** The 7 loop invariants
  it settles are all bounds on a counter. The 11 it leaves say what
  the loop computes, such as `sum == i` or `q * b + rest == a`, and
  those are the solver's.
- **A counted loop over a `GrowableArray` never trips the index
  operator's guard**, and the pass shows it. All 104 guards shown
  never to throw are calls of that operator, and the ones read by hand
  are `xs[i]` inside a loop over `0..xs.length`. One of them shows
  what the order rule adds:

  ```zena
  if (a.length != b.length) {
    return false;
  }
  for (let index in 0..a.length) {
    if (a[index].inst != b[index].inst) { … }
  }
  ```

  `b[index]` is shown in range from `index < a.length` and
  `a.length == b.length`. The 519 guards left take their index from
  somewhere else: a field, a call, another array.

- **Few raw array accesses are shown in bounds, and for a collection
  class the reason is one missing fact.** A raw access is a read or
  write of a WebAssembly array's element. `GrowableArray` reads
  `this.#buffer[i]` after testing `i < this.#length`. The access is
  safe because `#length <= #buffer.length`, and nothing states that.
  None of the class's 8 accesses is shown in bounds. The missing fact
  is a class invariant relating two fields
  ([class-invariants.md](class-invariants.md)), and the pass has no
  way to state or keep one. `packages/sat` has a different reason: it
  reads each index out of one of its own flat arrays, so an index is
  in bounds because of how the package builds those arrays, which no
  single class invariant says.
- **Most obligations are proved by nobody**: 123 of 173 in one
  package and 254 of 271 in another. The values come from functions
  with no `ensures` and from fields with no stated fact. A stronger
  prover does not help with these. Statements in the source do.

The 16 obligations in `packages/smt` that the solver proves and the
pass leaves fall into three groups. In 7, the code tests
`isConstant(t)` and the clause says `kind(t) == TermKind.Constant`;
writing the clause with the same predicate would settle them. In 5, a
call returns an object and the clause reads a property of it. In 4, a
predicate is tested as `#sameWidth(a, b)` and required as
`#sameWidth(b, a)`.

### Rules still to add

- **A mutable class invariant between two fields**, such as
  `#length <= #buffer.length`: stated once, proved at constructor exit,
  method exit and before any call that could re-enter `this`, and
  assumed at method entry. Because Zena's `#` private fields are
  accessible only to the declaring class — never to outside code or
  subclasses — invariants over `#` private fields stay sound and
  modular. This is the largest gap the measurement shows, and the main
  design step needed in [class-invariants.md](class-invariants.md)
  before verifying the standard library.
- **What a called function reads.** The pass forgets every earlier
  call's result when any field is assigned. With the set of fields
  each function reads, which the verifier already computes, it would
  forget only the calls that read the assigned field.
- **A property of a call's result**: `sort(t).isBitVector` tested and
  then required.

## Refinement types and explicit checks

Suppose a value of a base type is used where a refinement type is
expected: `this.#length = this.#length + 1;` or `connect(n)` with
`n: i32` and `port: Port`. Under this proposal, one rule applies to
every package:

- **When the specified flow rules prove the predicate**, the compiler
  accepts the value with no cast and no run-time check.
- **When they do not**, the compiler reports an error. The programmer
  supplies a guard (`if (n is Port)` or `if (n > 0 && n < 65536)`),
  supplies a solver-proved `static assert`, or writes an explicit
  `as Port` cast to run the check when the program executes.

This replaces today's rule A (where every non-literal needs `as`),
while keeping rule A's guarantee that no check or throw is ever
inserted silently. [refinement-types.md](refinement-types.md) still
describes rule A, and this proposal is not built.

### How an obligation is written

Nothing new is added for the common cases. A value of the base type
used where a refinement type is expected is checked by the specified
flow rules, and `as` remains the explicit run-time check.

| The programmer writes                           | What happens                                                                 |
| :---------------------------------------------- | :--------------------------------------------------------------------------- |
| `this.#length = this.#length + 1;`              | Accepted with no check if the flow rules prove it; otherwise a compile error |
| `… = (this.#length + 1) as NonNegative;`        | Explicit run-time check (which value analysis or `--verify` may eliminate)   |
| `if (n is NonNegative) { … }`, or a range guard | Supplies the fact to the guarded code                                        |
| `static assert (mid >= 0 && mid < xs.length);`  | Proved by the solver (or cached proof); supplies the fact to the flow rules  |

The rule applies where a value meets a refinement type. Plain `i32`
arithmetic may still wrap, and `requires`, `ensures` and `invariant`
keep their markers. Unlike Wuffs, Zena keeps `as`, so a programmer
always has a visible escape hatch when a run-time check is cheaper
than a proof. And unlike a pure fixed-rule checker, a solver-proved
`static assert` bridges from fixed rules to full verification: when a
value's validity needs arithmetic outside the fixed rules (such as a
binary-search midpoint `lo + div(hi - lo, 2)`), the programmer writes
`static assert`, the solver proves it, and the flow rules accept the
refinement use below it with no run-time `as` cast.

### Distinct roles for `requires` and refinement types

Keeping refinement checks explicit gives Zena's two precondition
mechanisms distinct, complementary roles:

- **An unmarked `requires` clause** is for a precondition where callers
  should be able to pass plain values with no ceremony. The callee
  checks the condition at the call site when the program runs, and
  value analysis removes the check for calls where it proves the
  condition.
- **A refinement type** is for a validated value that travels through
  variables, fields, returns and collections. Callers supply a value
  that is already validated, either by proof or by an explicit `as`
  cast.

An alternative considered and rejected was Ada's rule B by default
(silently inserting a run-time check whenever a base value meets a
refinement type), paired with a per-package `strict` setting to turn
unproved conversions into errors. Rule B has three serious costs in
Zena:

- **Hidden throws and hidden work at non-call sites.** Under rule B,
  `let p: Port = n;`, `this.#length = n;`, `return n;` and `{port: n}`
  can all throw `ContractError` with no cue in the source. Because
  Zena's refinement predicates can be arbitrary pure expressions —
  such as `self.startsWith('/')`, a regular expression or
  `isSorted(self)` — an ordinary assignment could silently run an
  expensive check and throw.
- **Weakened type safety.** Suppose a program has both
  `type NonNegative = i32 where (self >= 0)` and
  `type Port = i32 where (self > 0 && self < 65536)`. Under rule B,
  passing `xs.length` (`NonNegative`) to `connect(port: Port)` widens
  `NonNegative` to `i32` and inserts a run-time check for `Port`. The
  mistake compiles silently and passes in tests whenever `xs` happens
  to have between 1 and 65,535 elements.
- **A dialect split.** With a per-package `strict` setting, `as` is
  redundant in a default package and mandatory in a strict one, and
  the same source line means "run a hidden check" in one package and
  "compile error" in another.

### Structural refinements and `distinct` domains

Programs use types over a base such as `i32` for two different
purposes: mathematical constraints (`Positive`, `NonNegative`, `Even`)
and domain barriers (`Port` versus `UserId`). Separating those two
concerns makes `distinct` and `where` orthogonal:

```zena
// Plain refinements are structural constraints over their base type:
type NonNegative = i32 where (self >= 0);
type Positive = i32 where (self > 0);
type PositiveEven = i32 where (self > 0 && self % 2 == 0);

// Domain barriers use `distinct`:
distinct type Port = i32 where (self > 0 && self < 65536);
distinct type UserId = i32 where (self > 0);
```

- **Plain `where` refinements are structural.** Any value of the base
  type whose known facts prove the target predicate is accepted,
  including a value of another refinement over the same base. A
  `Positive` passes where a `NonNegative` is expected, even if the two
  types are declared in different packages. A `PositiveEven` passes to
  both `Positive` and `Even` by splitting `&&`, so refinements can
  overlap in a graph rather than only forming a single-parent tree.
- **`distinct type` provides nominal separation.** Because `Port` and
  `UserId` are distinct types, passing a `Port` to
  `deleteUser(id: UserId)` is a compile error even though every `Port`
  is greater than zero, and passing `xs.length` (`NonNegative`) to
  `connect(port: Port)` is a compile error too.
- **Non-obvious relationships.** Fixed flow rules cannot infer
  semantic implications between unrelated predicates (such as
  `isPrime(n)` implying `n >= 2`, or `startsWith('/')` implying
  `length > 0` without a string rule). Three paths cover those cases:
  1. Declare one refinement on top of another:
     `type AbsolutePath = NonEmptyString where (self.startsWith('/'))`.
     Then `AbsolutePath` is a `NonEmptyString` by declaration, with no
     solver needed.
  2. Write a solver-proved `static assert (n >= 2);`, which supplies
     the fact to the flow rules below it.
  3. Write an explicit `as` cast when a run-time check is preferred.

This revises [refinement-types.md](refinement-types.md), which made
every refinement nominal and disallowed `distinct` on refinements when
no flow rules existed to relate predicates.

### Specified flow rules versus the optimizing pass

Because flow-proved conversion affects whether a program compiles, the
rules that govern it become part of the language specification: a
program that compiles today must keep compiling tomorrow, so a
specified rule can be added and never weakened.

Freezing an entire ZIR-based abstract interpreter — including
Pentagons ordering, bitmask tricks, loop widening heuristics, alias
invalidation and the exact shape of lowered ZIR — into the language
specification would make the compiler brittle. Any lowering refactor
could break user code.

This design therefore splits value analysis into two layers:

- **Specified flow rules** (what lets a value satisfy a refinement
  type without `as`): a small, documented, predictable set of local
  rules — compile-time evaluation on literals, `is R` narrowing,
  direct guards over comparisons and `&&`/`||`, pure-call congruence
  (`if (p.startsWith('/'))` on immutable values), simple
  constant-bounded integer ranges and loop counter bounds, simple
  string prefix/suffix/length tracking across concatenation and
  template literals, and `static assert` facts. These rules are few
  enough to specify cleanly and hold in one's head, like Wuffs' rules
  or TypeScript's narrowing.
- **Full value analysis** (the check-eliminating optimizer on ZIR):
  richer analyses such as Pentagons ordering, transitive chains,
  bitmask ranges, getter propagation and cross-function read/write
  summaries. Full value analysis removes redundant `requires` checks,
  explicit `as` checks and library guards, and feeds facts to the
  solver. Because it never changes which programs compile, it can
  evolve freely, as Go's `prove` pass does.

### The order of the work

Go's compiler inserts bounds checks and lets its `prove` pass delete
the ones it proves, so the pass can change freely while it matures.
Zena should stage the work the same way:

1. Build full value analysis first as a check-eliminating optimizer
   under today's rule A, removing proved `requires` checks, explicit
   `as` checks and array guards. Measure which checks survive in the
   standard library.
2. Specify and turn on the small set of flow rules that accept proved
   base values at refinement types without `as`, removing boilerplate
   casts such as `this.#length = (this.#length + 1) as NonNegative`
   without introducing hidden checks.

## Local variables

Thirty of the 38 breakages in the trial are this:

```zena
var place = own.length;   // inferred as NonNegative
while (place > 0 && comesAfter(own[place - 1], line)) {
  place -= 1;             // error: i32 is not assignable to NonNegative
}
```

The variable took its type from its initializer, and the type is then
too narrow for the next assignment.

The model proposed here separates two things that the example runs
together: the variable's type, and what is known about its value at a
point.

- **The assignable type of `place` is `i32`.** An unannotated `var`
  initialized from a structural refinement type takes the base type as
  its assignable type, the way TypeScript gives `let x = "a"` the type
  `string` and `const x = "a"` the type `"a"`
  ([TypeScript handbook, "Literal types"][ts-literal]). `let n =
own.length` keeps type `NonNegative` because it cannot be
  reassigned, and an explicit annotation (`var place: NonNegative =
own.length`) locks the assignable type when desired. A `var`
  initialized from a `distinct` refinement (`var p = myPort`) does not
  widen across the `distinct` barrier; its assignable type stays
  `Port`.
- **What is known of `place` at each point is tracked by flow rules.**
  At its initialization the known range is `0..MAX` (so `place` still
  satisfies `NonNegative` before any bad assignment). Inside the loop,
  past `place > 0`, it is `1..MAX`, so `place - 1` is `0..MAX - 1`.

This is the Index Checker's design: declared qualifiers on fields,
parameters and returns, and flow-sensitive inference for locals. It
goes back to [Foster, Terauchi and Aiken][flow-qualifiers], where the
underlying type stays fixed and only the qualifier changes from point
to point, and it is how Flux treats a mutable local.

Three questions about a local `i` are worth answering: whether `i` can
be passed where a refinement type is expected, whether arithmetic on
`i` can wrap, and whether `xs[i]` is in bounds. A range answers the
first two. The third is the most valuable, because it lets the build
drop the index operator's guard inside a loop, and a range is not
enough for it: the pass also has to know `i < xs.length`, which is an
order between two values (rule 4 of [Value analysis](#value-analysis)).

One consequence comes with this model. For `takesNonNegative(place)`
to compile with `place: i32` and no cast, the build has to run the
specified flow rules. Where those rules cannot prove the condition,
the compiler reports an error, and the programmer adds a guard, a
`static assert`, or an explicit `as NonNegative` cast
([Refinement types and explicit checks](#refinement-types-and-explicit-checks)).

## Failure of a precondition

`pop()` on an empty array is the one write to `#length` that cannot be
proved, because it is wrong. The fix is a precondition:
`requires (this.length > 0)`. That raises a question the standard
library will meet everywhere: what if the function should throw a
particular error?

The standard library has no `requires` or `ensures` clause today, and
317 `throw new` statements. Its contracts are guards written in the
bodies:

```zena
operator [](index: i32): T {
  if (index < 0 || index >= this.#length) {
    throw new IndexOutOfBoundsError(index, this.#length);
  }
  return this.#buffer[index];
}
```

Other languages have four answers, and they divide on whether an
empty `pop` is the caller's mistake or permitted behaviour.

- **The clause names the error.** Ada 2012 has a `raise` expression
  for this, and SPARK's guide gives the example
  `Pre => (Incr >= 0 or else raise Negative_Increment)`
  ([preconditions][spark-pre]). .NET Code Contracts has
  `Contract.Requires<InvalidOperationException>(count > 0)`. The
  condition is still a precondition, so a caller can prove it and the
  check can be removed. Only the error is chosen.
- **A guard at the top of the body is read as a precondition.** .NET
  called this a legacy requires: `if (…) throw …;` statements at the
  start of a method, followed by a call of
  `Contract.EndContractBlock()`, counted as preconditions
  ([Code Contracts][code-contracts]). Existing code gets contracts
  almost without being rewritten.
- **Two methods.** Swift has [`removeLast()`][swift-remove-last],
  which requires a non-empty array and traps otherwise, and
  [`popLast()`][swift-pop-last], which returns an optional. Rust's
  `Vec::pop` returns an `Option`.
- **The error is promised behaviour.** JML's `signals` clause states
  what is true when a method throws a given exception
  ([JML reference][jml-signals]). Throwing is then part of what the
  method does, and callers have nothing to prove.

One combination does not make sense: a `static requires` together with
a guard. A `static` clause is proved at every call, so the guard after
it can never fire. This is Meyer's non-redundancy principle.

Zena steers expected, recoverable failures away from exceptions and
toward return values (`inline (true, T) | (false, _)`, `Option<T>` and
`Result<T, E>`). That gives a clear split between two kinds of failure:

| Failure kind                  | Zena idiom                                                    | Examples                                                   |
| :---------------------------- | :------------------------------------------------------------ | :--------------------------------------------------------- |
| Expected, recoverable failure | `inline (true, T) \| (false, _)`, `Option<T>`, `Result<T, E>` | `map.get(k)`, `arr.get(i)`, `arr.tryPop()`, `parsePort(s)` |
| Precondition violation (bug)  | Unmarked `requires`, throwing `ContractError` if violated     | `map[k]`, `arr[i]`, `arr.pop()`                            |

`Map` already follows this two-method pattern: `map.get(k)` returns an
inline tuple when a key may be missing, and `map[k]` has a
precondition that the key is present. Giving `GrowableArray` the same
pair — `arr.get(i)` and `arr.tryPop()` for expected absence alongside
`arr[i]` and `arr.pop()` with unmarked `requires` — keeps normal error
handling free of exceptions while keeping hot loops and known-valid
accesses ergonomic.

Because a failed `requires` is a programmer mistake rather than an
expected error that callers catch by exception subclass, `ContractError`
with a clear diagnostic message is the right error for most
preconditions. Many of the standard library's 317 existing `throw new`
statements are preconditions that can become ordinary `requires`
clauses throwing `ContractError` (or fallible methods returning a
`Result` or inline tuple).

Treating an arbitrary leading `if (…) throw …` guard as a precondition
has a real trap. In [verifier.md](verifier.md), a call that can reach
a failed precondition is reported as a compile error under `--verify`.
A function such as `parsePort(text)` throws `ParseError` on empty
input as part of its normal behaviour, and callers expect to catch it.
If the compiler guesses which `if (…) throw` guards are contracts, it
will misclassify expected errors as bugs.

So body guards and preconditions stay separate:

- **Preconditions are written as `requires` clauses**, throwing
  `ContractError` by default. Where a library genuinely needs a
  specific error class (such as `IndexOutOfBoundsError`), an optional
  `else throw` form on `requires` (`requires (cond) else throw …`,
  exact syntax open) puts the precondition in the signature so it
  crosses package boundaries cleanly ([Packages](#packages)).
- **Plain `if (…) throw` guards stay body code.** Value analysis and
  dead-branch elimination after inlining still delete an unreachable
  guard when a caller's facts prove it cannot fire, without guessing
  that the guard is a contract.

## Rules and the solver in one program

Most code will have claims of both kinds. In the function below the
comments say who can settle each one.

```zena
function sumTo(xs: FixedArray<i32>, n: i32): i32
  requires (n >= 0 && n <= xs.length)           // each caller: rules, or a run-time check
  static ensures (result == sumOfFirst(xs, n))  // what the loop computes: the solver
{
  var total = 0;
  for (var i = 0; i < n; i += 1) {   // i <= n at every turn: rules, nothing written
    total += xs[i];                  // in bounds: rules
  }
  return total;
}
```

### What separates the two kinds of claim

Nothing in the syntax of a condition does. `i < n` and
`result == sumOfFirst(xs, n)` are both boolean expressions. Wuffs is
the same: its compiler reports that it cannot show a claim, and the
programmer adds a fact. Liquid Haskell and Flux do draw a line in the
syntax: their core refinements allow only quantifier-free linear
arithmetic and uninterpreted functions, avoiding quantifier search so
solver queries stay tractable in practice.

What happens when fixed rules cannot prove a claim depends on where
the claim is written:

| Kind of claim                                   | The rules prove it       | The rules do not                                                                                   |
| :---------------------------------------------- | :----------------------- | :------------------------------------------------------------------------------------------------- |
| A plain value where a refinement type is wanted | Accepted, with no check  | Compile error; resolve with a guard, a `static assert` or an explicit `as` cast                    |
| An explicit `as` cast to a refinement type      | Its check can be removed | The run-time check stays. Never a compile error                                                    |
| An unmarked or `debug` clause                   | Its check can be removed | The run-time check stays. Never a compile error                                                    |
| A `static` clause (including `static assert`)   | Accepted                 | The solver has to prove it, now or from a cached or recorded proof. With no proof, the build fails |

A run-time check that stays — whether an explicit `as` cast or an
unmarked clause — is still an obligation the solver can settle under
`--verify`, and a proved check can be removed
([verifier.md](verifier.md), "What a build proves"). Conversely, a
`static assert` proved by the solver supplies its condition as a fact
to the flow rules below it, so code that needs non-trivial arithmetic
(such as a binary-search midpoint) can satisfy a refinement type
without falling back to a run-time `as` cast.

### The verification ramp

Together, these mechanisms give a package five levels of assurance
over one syntax and one IR, with no dialect split between packages:

1. **Plain Zena.** Ordinary types and null narrowing. Fast builds, no
   solver.
2. **Unmarked contracts and refinement types.** Add `requires`,
   `ensures`, `invariant` and `where` types. Builds stay fast and
   never invoke the solver; checks run explicitly at run time, and
   value analysis deletes the checks it proves for free.
3. **Best-effort solver verification (`--verify`).** Run
   `zena check --verify` in CI or `zena build --verify` for release
   builds. The solver checks unmarked and `debug` clauses, reports
   provably failing calls at compile time, and removes additional
   run-time checks. Unproved checks remain as run-time checks.
4. **Zero-runtime-error verification (`--verify=strict`, SPARK
   Silver).** A package that wants the toolchain to prove away every
   run-time contract and bounds failure turns on strict verification
   (via `--verify=strict` or a manifest verification policy). Language
   semantics stay identical — `arr[i]` and `arr.pop()` work the same
   way for every consumer — while the verification gate fails if any
   unmarked `requires` call, any explicit `as` cast, or any trap (raw
   array bounds, division by zero) in that package remains unproved.
   At untrusted input boundaries, code validates with non-throwing
   `is` tests and returns `Option` or `Result`, leaving zero throwing
   checks:

   ```zena
   function parsePort(n: i32): inline Result<Port, ParseError> {
     if (n is Port) {
       return ok(n); // proved Port, zero throws, zero `as` casts
     }
     return err(new ParseError('port out of range'));
   }
   ```

5. **Solver-enforced functional correctness (`static`, SPARK Gold).**
   Add `static` clauses, `static assert` and lemmas where key
   properties must never regress. Proofs are cached locally and
   shipped in package proof records so downstream consumers do not pay
   to re-prove them.

### A build without the solver, and one with it

[verifier.md](verifier.md) decides that every build proves the
`static` clauses of what it compiles, and has a flag for the author's
own loop that supposes the unproved ones and prints them. With value
analysis in the build, that becomes:

- **Every build runs the specified flow rules and value analysis.**
  Both are fast and give the same answer every time.
- **A build runs the solver only for a `static` clause that the rules
  did not prove and that has no cached or recorded proof.** A program
  with no `static` clause never runs the solver.
- **A fast development flag** (`--no-verify` or `--trust-static`,
  exact spelling open) lets an author working inside a package with
  `static` clauses skip the solver during rapid edit-compile-test
  loops, printing the skipped obligations.
- **A build without the solver is as safe as a build today.** Every
  claim the rules did not prove is an explicit run-time check, except
  `static` clauses, which require a proof (unless skipped with the
  development flag).
- **A build that is asked to verify** (`--verify`,
  [Commands](#commands)) **runs the solver on every clause and cast**
  and removes the checks the solver proves. The program does the same
  thing as before, runs faster, and reports provable failures at
  compile time.

So a program can be built quickly without the solver and verified more
closely with it. A program whose `static` clauses needed the solver
builds without running the solver again once those proofs are cached
or recorded (or under the fast development flag). A program that
builds without `--verify` also builds with `--verify`, with one
exception: the solver may show that a clause fails for some input, and
that is reported as an error.

### Reuse of a solver's result

The solver answers "no input breaks this claim". The answer is a
verdict, and there are four ways to keep a later build from asking
again.

1. **The local compile cache.** On one machine, the verdict is stored
   under a key made from everything the proof read: the function's
   ZIR, the interfaces and summaries of what it calls, the bodies it
   read, the compiler's version and the solver's limit
   ([verifier.md](verifier.md), "Cost, the cache and parallel
   proofs"). A build computes the key from the current source, and a
   verdict stored under another key is not found. This is decided and
   not built.
2. **A proof record in the package.** A verifying run writes verdicts
   to a file beside the lockfile, committed and published with a
   release. A published proof record cannot use the same lookup key as
   the local compile cache. If the key included compiler-internal ZIR or the compiler version, every Zena compiler
   upgrade would invalidate every dependency's proof record and force
   consuming packages to re-run the solver across their dependencies.
   Instead, a proof record keys each verdict by a **source and
   semantic hash** of the function and the contracts or bodies the
   proof depended on, and stores the compiler version and solver limit
   as **metadata** beside the verdict. A consumer's build matches the
   source hash and trusts the recorded verdict across compiler
   versions without running the solver. SPARK has a similar mechanism
   in its session files, with `--replay` to re-run recorded proofs
   ([GNATprove][spark-run]). The source hash shows that a verdict
   applies to this exact source; whether the verdict is honest rests
   on whoever ran the verifier, as the package's code rests on whoever
   wrote it. Two things are open: a command that replays recorded
   proofs (like `--replay`), and whether the registry runs it or
   records who vouches.
3. **Facts written into the source.** A tool writes the loop
   invariants and intermediate facts that the solver found as clauses,
   and value analysis checks them on every build. ESC/Java's Houdini
   worked this way: guess annotations, keep the ones the checker
   accepts ([Flanagan and Leino][houdini]). This is decided and not
   built. It helps only where each step of the proof is within the
   rules. For `sumTo` above it could write `invariant (i <= n)`, and
   could not make the `ensures` checkable by rules.
4. **A proof the build can check.** A SAT or SMT solver can write out
   a machine-checkable proof (such as LRAT or Alethe, extending
   [DRAT-trim][drat-trim]), and Necula's proof-carrying code ships
   such a proof with the program ([Necula][pcc]). Nothing then has to
   be trusted, and checking involves no search. Producing proofs
   across the SMT bit-blaster and array theory and shipping the larger
   proof artifacts is substantial engineering work, so this is a later
   option.

Writing a verdict or a key into the source itself is not proposed. A
key changes with every edit to the function, so the source would
change on every proof, and two branches would conflict on every merge.
A separate file with keys is how lockfiles already work.

### Commands

Three commands exist today.

- `zena check` type-checks a package from its public libraries, with
  everything they import, and emits no WebAssembly.
- `zena verify` runs the solver over the same unit: a package, from
  its public API.
- `zena build` compiles one program from its entry.

`zena check` and `zena verify` already look at the same code. They
differ in how much they ask about it. So the proposal is two commands
with two flags — `--verify` to ask the solver for more, and a fast
development flag (`--trust-static` below, exact name open) to skip the
solver while iterating — over one pipeline and one cache, where a
proof found by any run is reused by the others.

|                          | `zena check`                                   | `zena check --verify`          | `zena build`                                   | `zena build --verify`        | `... --trust-static`                |
| :----------------------- | :--------------------------------------------- | :----------------------------- | :--------------------------------------------- | :--------------------------- | :---------------------------------- |
| What is compiled         | One package, from its public API               | The same                       | One program, from its entry                    | The same                     | Same as the base command            |
| Code no program reaches  | Included, generics at stand-in types           | Included                       | Left out                                       | Left out                     | Same as the base command            |
| Types and value analysis | Yes                                            | Yes                            | Yes                                            | Yes                          | Yes                                 |
| What the solver is asked | `static` clauses with no cached/recorded proof | Every clause and cast          | `static` clauses with no cached/recorded proof | Every clause the program has | Nothing (prints unproved `static`s) |
| What comes out           | Errors                                         | Errors, a report, proof record | A module                                       | A module with fewer checks   | Fast errors or module               |
| Fails when               | A build of this code would fail                | Also when a clause is broken   | A `static` clause is not proved                | Also when a clause is broken | Type or flow-rule errors only       |

Four rules are behind the table.

- **`zena check` reports what a build would report.** A build fails on
  a `static` clause that is not proved, so `zena check` asks about
  those clauses with no flag required. A package with no `static`
  clause never starts the solver. A package with some pays for the
  solver on the first run and reuses cached or recorded proofs
  afterwards. Cargo's `cargo check` has the same aim and admits the
  gap it leaves: it compiles "without performing the final step of
  code generation", and some errors that only code generation finds
  are not reported ([cargo check][cargo-check]).
- **`--verify` asks for more than a build needs.** It asks the solver
  about every clause and cast, the unmarked and `debug` ones included.
  A clause shown to fail is reported at compile time instead of when
  the program runs, and a proved clause or cast loses its check. On
  `zena check` it also writes the proof record. It means the same
  thing on both commands. Adding **`--verify=strict`** (or a matching
  manifest verification policy, exact flag spelling open) tightens
  this into a zero-runtime-error gate (SPARK Silver): verification
  fails if any unmarked `requires` call, explicit `as` cast, or trap
  in the package remains unproved, without changing language semantics
  for unverified consumers.
- **`--trust-static` (name open) keeps the edit loop fast.** When an
  author is iterating inside a package with `static` clauses, this
  flag skips the solver on uncached `static` clauses, assumes them for
  that run, and prints the list of skipped obligations. It gives the
  same fast escape hatch as Dafny's `--no-verify`
  ([verifier.md](verifier.md), "Builds").
- **`zena verify` becomes `zena check --verify`**, rather than
  remaining a separate command.

The flag is on both commands because the two compile different code.
`zena check --verify` covers a library that no program uses yet, with
its generics at stand-in types. `zena build --verify` covers one
program, with generics at the types that program uses.

GNATprove is one command with levels in the same way. Its `--mode`
takes `check`, `check_all`, `flow`, `prove` and `all`. The first is
the fast one, `flow` and `prove` each include `check_all`, and `all`
is flow analysis and proof together ([GNATprove][spark-run]). Dafny
keeps two commands: `dafny build` verifies and then compiles unless
given `--no-verify`, and `dafny verify` stops after verifying
([Dafny reference][dafny-build]).

Two costs come with this.

- **`zena check` lowers.** Value analysis reads open ZIR, and
  `zena check` today stops after the type checker. In the one
  measurement there is, on an 892-line file, checking took about 0.2
  seconds, and checking, reachability and lowering together about
  0.5. What `zena check` would take on a package is not measured.
- **The editor.** The language service runs the type checker on each
  edit. It can read cached and recorded verdicts for `static` clauses
  and should not start the solver. Whether it runs value analysis on
  each edit depends on the same measurement.

Verification is not tied to optimization levels. An optimization level
must not change which programs are accepted. GCC shows the cost of
mixing the two: its warning for a variable that may be uninitialized
is "only possible in optimizing compilation", so the same source warns
at one level and not at another
([GCC manual][gcc-maybe-uninit]).

## Packages

The standard library should be proved once, by its authors, and a
program that uses it should not prove it again. The same has to hold
for any package.

This follows from modular verification and from a rule already
decided for Zena: only contracts cross a package boundary
([verifier.md](verifier.md), "Facts across a package boundary"). A
proof in one package reads the signatures and clauses of another
package and never its bodies.

Two kinds of statement behave differently at the boundary.

- **What a package promises is proved in the package.** Its `ensures`
  clauses, the types of its fields, its internal casts. The proof runs
  where the package is developed, with the solver and as much time as
  it needs, and a program that depends on the package pays nothing.
- **What a package demands of callers is the caller's.** An unmarked
  `requires` clause is checked when the program runs unless the
  caller's build proves it. A parameter of a refinement type asks the
  caller for a validated value (by literal, flow rules, `static
assert` or explicit `as`).

Two precedents show the range of what "proved" means for a library.
SPARK's containers have proved contracts on the caller's side only:
their implementation is trusted
([Languages with a second tool that proves](#languages-with-a-second-tool-that-proves)).
The effort to verify Rust's standard library goes further. It keeps a
copy of the library with contracts added, in which several tools
prove chosen functions, in that copy's own continuous integration
([verify-rust-std][verify-rust-std]). A Rust program that
uses the library pays nothing and learns nothing from those proofs
when it compiles: they are assurance about the library.

A proof made in the package helps a user's build only if the result
reaches that build. Three mechanisms compose, cheapest first:

1. **Make the obligation small enough for value analysis.** The user's
   build then proves it again in negligible time, and nothing has to
   be trusted. A typed field is this case.
2. **Record the proof with the release.** The package records which
   clauses were proved, keyed by the source and semantic content of
   what the proof read, with the toolchain version stored as metadata
   so compiler upgrades do not force consumers to re-run the solver
   ([library-proofs.md](library-proofs.md)).
3. **Keep the run-time check** for whatever neither covers.

The [measurement](#measurement) shows how much value analysis settles
for the standard library today, with no clause added. In a caller, a
counted loop over a `GrowableArray` is shown never to trip the index
operator's guard. After inlining, the optimizer can delete that dead
guard even without treating it as a contract; exposing the condition
as a cross-package contract uses a `requires` clause
([Failure of a precondition](#failure-of-a-precondition)).
Inside the class, none of its own array accesses is shown in bounds,
because the invariant `#length <= #buffer.length` is stated nowhere.
Proving the standard library starts with stating such invariants.

By default, a build does not remove a run-time check based on a
dependency's recorded proof alone; checks are removed only when proved
by this build (or an explicit replay). A build or verification report
can note when unverified dependency contracts leave checks that
verifying dependencies could remove.

### What a client pays

A heavily verified library should not push its users into
verification, or into slow solver builds. Whether it does depends on
how the library writes its public preconditions.

- **An unmarked `requires` costs a client nothing.** Callers pass
  plain values with no casts and no solver runs. The callee checks the
  condition when the program runs, and value analysis removes the
  check for calls where it proves the condition. **Public
  preconditions should be unmarked `requires` by default.**
- **A refinement type on a public parameter** is a deliberate API
  choice: callers supply a validated value (a literal, a value proved
  by the specified flow rules, a `static assert`, or an explicit `as`
  cast). Use a refinement type when callers benefit from validating
  once and passing the validated value around (such as `Port` or
  `AbsolutePath`), and use an unmarked `requires` when callers should
  pass plain values with zero ceremony (such as `xs.slice(lo, hi)`).
  A refinement type parameter never pulls the SMT solver into a
  client's build.
- **A `static requires` on a public function is the heaviest demand**,
  and the only one that can force a client's build to invoke the SMT
  solver. Public `static requires` should be rare, reserved for
  conditions that are too expensive to run on every call (such as
  `isSorted(xs)` on a binary search) or that cannot be run at all
  (specification-only predicates).

Three measures limit when a public `static requires` pulls the solver
into a client. None is built.

1. **A stated set of conditions the rules handle.** Comparisons among
   parameters, constants and lengths, joined by `&&` and `||`; `!= null`;
   `x is R`; and a call of a predicate that changes nothing, such as
   `isSorted(xs)`. A lint would warn on a public `static requires`
   written outside this set.
2. **A guarantee for runnable conditions in that set: a guard always
   works.** For any runnable condition `C` in the set, a caller that
   writes `if (C) { f(…); }` satisfies `static requires (C)` by the
   rules alone and never invokes the solver. Note that this escape
   hatch exists only for runnable conditions: an unrunnable
   specification-only `static requires` cannot be tested in an `if`,
   so callers must prove it (for example from a postcondition or
   invariant provided by the library).
   [Guards and the conditions they meet](#guards-and-the-conditions-they-meet)
   says what the guarantee rests on.
3. **A report from the library's own calls.** The library's tests and
   examples call its API. `zena check --verify` can say, for each
   public precondition, how many of those calls the rules proved and
   how many needed the solver. A clause that often needs the solver in
   the library's own code will need it in a client's.

### Guards and the conditions they meet

The guarantee above is for a guard that tests the same condition the
callee requires. That case is close to automatic, and three things
still have to hold between the test and the call:

- **Nothing the condition reads has changed.** In
  `if (i < this.#length) { this.grow(); this.set(i, v); }` the call of
  `grow` may assign `#length`, and the test says nothing afterwards.
- **A call in the condition gives the same result twice.** For
  `requires (isSorted(xs))` and a guard `if (isSorted(xs))`, the rules
  have to know that `isSorted` changes nothing and that nothing it
  reads was written in between
  ([Value analysis](#value-analysis), rule 2).
- **The condition is matched after the arguments are put in.** The
  callee says `index < this.length` and the caller wrote
  `i < xs.length`.

The stated set is the conditions for which the compiler can check
those three by rule. Stating the set is what lets a library's author
know, from a lint, that no client will need the solver.

A guard is more often narrower than the condition and written another
way. The callee requires `i >= 0 && i < 100` and the caller tested
`i < 10` inside a loop that starts at 0. Value analysis does not
compare the two expressions. It keeps a summary of each value, and at
the call it asks whether the summary is inside what the condition
allows. For a range that question is two comparisons of numbers, so a
narrower guard costs no more than an identical one. For an order
between two values (`i < n`), the pass looks up the pair, and follows
a chain through a third value. Go's `prove` pass keeps its ordering
facts in a partial order and follows chains the same way
([prove.go][go-prove]), and [Bodík, Gupta and Sarkar][abcd] do it for
differences with a constant, such as `i < n - 1`.

The prototype was run on ten such guards
(`packages/verifier/test-files/guards.zena` on the branch
`verifier-ranges`). Nine are calls, and the solver proves all nine.
The other is an array access, which the solver is not asked about.

| The guard                                       | What is required          | The rules show it |
| :---------------------------------------------- | :------------------------ | :---------------- |
| `i >= 0 && i < 10`                              | `i >= 0 && i < 100`       | Yes               |
| `i == 3`                                        | `i >= 0 && i < 100`       | Yes               |
| `i == 1 \|\| i == 5`                            | `i >= 0 && i < 100`       | No                |
| `i < n`                                         | `i <= n`                  | Yes               |
| `i < n && n <= m`                               | `i < m`                   | Yes               |
| `n > 0 && i < n - 1`                            | `i < n`                   | Yes               |
| `n is Port`, where a `Port` is 1 to 65535       | `n > 0`                   | Yes               |
| `i >= 0 && i < count && count <= values.length` | `values[i]` is in bounds  | Yes               |
| `(i & 15) == i`                                 | `i >= 0 && i < 100`       | Yes               |
| `isTiny(n)`, which is `n < 5`                   | `isSmall(n)`, as `n < 10` | No                |

The two misses are of different kinds.

- **`i == 1 || i == 5`** is a gap in the prototype. Two paths lead
  into the branch, one with `i` 1 and one with `i` 5, and the
  prototype keeps no range for `i` where they meet. Joining the two
  ranges gives 1 to 5, which is inside 0 to 99. This is a rule to add.
- **`isTiny(n)` for `isSmall(n)`** is outside the rules. The pass
  carries "`isTiny(n)` was true" and has no summary that relates the
  two predicates. Only their bodies do, and the solver proves the
  call by reading them. A library that wants such a call shown by
  rules has to state the relation where a caller's build can read it,
  for example as two refinement types where one is declared in terms
  of the other. How that is written is not designed.

The sixth row shows the property of machine integers again. `i < n -
1` gives `i < n` only because `n > 0` keeps `n - 1` from wrapping.
Without that test the guard does not imply the condition, and the
rules rightly do not show it.

Outside the rules altogether: an implication that needs arithmetic
over several values, such as that the midpoint `lo + div(hi - lo, 2)`
of two indexes lies between them; a product; and a case analysis the
summaries cannot hold.

What a miss costs depends on the kind of claim. For an unmarked
`requires` or an explicit `as` cast, the run-time check stays and
nothing fails to compile. For a `static requires`, the solver is asked
once and the verdict is cached. For a base value used at a refinement
type without `as`, a miss outside the small specified flow-rule set is
a compile error, resolved with a guard, a `static assert` or an
explicit `as` cast. For `static requires`, the language promises that
a guard matching the callee's own runnable condition always satisfies
it, and makes no promise about narrower guards; what the optimizing
value analysis proves for narrower guards can grow freely over time.

## The compiler's passes

A required proof in the build needs the compiler to produce, early and
cheaply, a form of each function that an analysis can read. This
section describes how the passes are arranged today, what [ir.md](ir.md)
already plans, and what a required proof would add. The plan for ZIR
belongs to [ir.md](ir.md); the additions here are proposals to it.

### The passes today

```
parse
  → check          types, narrowing; a flow graph for var narrowing,
                   moves and awaits; on the syntax tree
  → reachability   which functions, classes and instantiations exist
                   (RTA); needs the whole program
  → lower          syntax tree → ZIR, one body per reached function
                   and per type argument; builds the control-flow graph
  → optimize       inline, devirtualize, simplify; whole program
  → emit           ZIR → WebAssembly
```

Two properties of this arrangement get in the way of a fast proof in
the build:

- **Lowering comes after reachability and reads its answers.** A
  function cannot be lowered, cached or analysed by itself, because
  its instructions already contain decisions about the whole program.
- **`zena verify` lowers the program a second time, its own way.** Its
  compile lowers every clause as a check, `static` ones included. For
  each value of a refinement type it also adds instructions that
  compute the type's condition, so that a proof can use the condition.
  A build lowers only the clauses it will run, and adds nothing for a
  value of a refinement type. So the ZIR a build has today lacks what
  a proof needs.

A third concern is where flow-sensitive checks live. Today the checker
uses a small backward flow graph (`packages/compiler/src/lib/analysis/flow.zena`)
for `var` narrowing, move checking and `await` checking, while lowering
builds ZIR's control-flow graph. Moving move and `await` checks onto
open ZIR leaves the checker's graph doing narrowing alone
([Control flow and narrowing](#control-flow-and-narrowing)).

### Lowering in two stages

[ir.md](ir.md) already plans the change that removes the first
problem. Section 8 (template ZIR, expanded in
[template-zir.md](template-zir.md)) lowers a generic function once,
with its type parameters left open, and makes the code for each type
argument by copying that ZIR and filling the types in. Section 13
saves ZIR in files and splits a compile in two: each file is parsed,
checked and lowered by itself, and a whole-program phase follows,
which [ir.md](ir.md) calls the link.

So a function is lowered twice. The first lowering reads one checked
function and writes **open ZIR** (the term [library-proofs.md](library-proofs.md)
and [verifier.md](verifier.md) already use). Open ZIR says what is
meant under an open-world assumption and leaves for later every answer
that needs the whole program: "call method `m` on `x`", "read field
`f`", "test against type `C`". The second lowering runs after
reachability and writes concrete ZIR, substituting type arguments for
each generic instantiation and resolving symbolic calls where only one
target is reachable. Numeric field layouts and vtable slots are
assigned after optimization, as [ir.md](ir.md) specifies, because
inlining and devirtualization drop dead slots.

The principle for what each stage writes is: **lower to what is
already known, and refine as more becomes known.** Two lowering stages
know different things:

| Stage                 | Knows               | Decides                                                                                                |
| :-------------------- | :------------------ | :----------------------------------------------------------------------------------------------------- |
| Lower to open ZIR     | The checker's types | `i32 + i32` is an add; an index on a `FixedArray` is an element read; a loop over a range is a counter |
| Lower to concrete ZIR | The whole program   | The copy of each generic; a virtual call with one target becomes a direct call                         |

The first lowering writes the instruction wherever the checker's types
settle it, so the fact passes see arithmetic, element reads and loop
counters. A method call stays a call until the second lowering.

MLIR, a compiler framework from the LLVM project, is built on the same
principle. Its paper says a compiler should "progressively lower" a
program, and that "premature lowering is the root of all evil"
([Lattner et al.][mlir]). MLIR calls every such stage a lowering, and
this document does the same. "Linking" is left for a step that
combines artifacts built earlier, which is how [ir.md](ir.md) uses the
word for its whole-program phase.

### The proposed pipeline

The steps below are listed with the smallest unit each one needs to
read. Four units appear:

- A **library** is one source file.
- A **cycle group** is a set of libraries that import each other, or
  one library that is in no cycle.
- A **package** is what a `zena-package.json` describes.
- The **program** is everything a build compiles from its entry.

Two more words are needed. A library's **interface** is what other
libraries can see of it: the types of its exports, and the clauses and
`readonly` marks on their signatures. A function's **summary** is what
analysis found about its body that callers in the same package may
use: which fields and module variables it may write and read. A
**fact pass** is any pass that computes facts and changes no code. The
flow checks, the summaries and value analysis are fact passes.

```
per library      parse → bind (scopes, names)
per cycle group  check signatures → the library's interface
per function     check the body (types, inference, narrowing)
                 lower to open ZIR
                 flow checks (moves, await)
per package      summaries
per function     value analysis → the solver (optional)
───────────────  cacheable above this line; every build below
program          reachability → lower to concrete ZIR → optimize → layout → emit
```

| Step                  | Unit        | Reads                                             | Produces                                                                                | Redone when                                     |
| :-------------------- | :---------- | :------------------------------------------------ | :-------------------------------------------------------------------------------------- | :---------------------------------------------- |
| Parse                 | Library     | Source text                                       | Syntax tree                                                                             | The file changes                                |
| Bind                  | Library     | The tree; the exported names of its imports       | Scopes; what each name refers to                                                        | The file or an import's list of exports changes |
| Check signatures      | Cycle group | The trees; the interfaces of imported libraries   | The interface of each library                                                           | A file of the group or an imported interface    |
| Check a body          | Function    | The body, interfaces                              | A type for each node; narrowing; errors                                                 | The body or an interface it uses changes        |
| Lower to open ZIR     | Function    | The checked body                                  | Open ZIR, with every clause check and refinement condition                              | As for checking the body                        |
| Flow checks           | Function    | Open ZIR, interfaces                              | Errors: use after a move, a value held across an `await`                                | As for checking the body                        |
| Summaries             | Package     | Open ZIR of the package, callees first            | A summary per function                                                                  | The function's ZIR or a callee's summary        |
| Value analysis        | Function    | Open ZIR, interfaces, summaries                   | Facts for check removal and the solver; refinement errors from the specified flow rules | Any of the three changes                        |
| The solver            | Function    | The same, and the same-package bodies it reads    | For each clause: proved, fails with an example, or not known                            | Anything it read, or the compiler's version     |
| Reachability          | Program     | Each library's exports, classes, calls and `new`s | Live functions, classes, type arguments and dispatch candidates                         | Every build                                     |
| Lower to concrete ZIR | Program     | Open ZIR, reachability's answers                  | A body per live function and type argument                                              | Every build                                     |
| Optimize              | Program     | Concrete ZIR, facts                               | Inlined and devirtualized code; proved checks removed                                   | Every build                                     |
| Layout                | Program     | Optimized ZIR                                     | Pruned functions and types; final struct layouts and vtable slots                       | Every build                                     |
| Emit                  | Program     | Laid-out ZIR                                      | The WebAssembly module                                                                  | Every build                                     |

How the concerns of this document map onto the steps:

- **Narrowing** stays in the checker, using its small backward flow
  graph (`flow.zena`), because narrowing changes types and runs fast
  in the editor without lowering
  ([Control flow and narrowing](#control-flow-and-narrowing)).
- **The compiler's single real control-flow graph** is built once,
  when lowering to open ZIR.
- **Ownership and `await` rules** change no types. They move from the
  checker to flow checks on open ZIR, as in Rust and Swift.
- **Value analysis and the solver** read open ZIR, before the whole
  program is known. That is what makes their results cacheable per
  function, and what lets a library be proved once for every program
  that uses it.
- **Optimization** stays whole-program and uses the facts found
  earlier.
- **Lowering to concrete ZIR** drops the clause checks that this build
  does not run: a `static` clause's, and one that a fact or a proof
  covers.

"Redone when" depends on early cutoff: a step is redone when what it
read has changed, not when something upstream was merely redone. An
edit inside a function body changes no interface, so no other function
is checked again. A summary that comes out the same stops the redoing
at that function. The first version of the cache in [ir.md](ir.md) is
per file; per function is finer and can follow.

Two things in today's compiler do not yet fit the units above. Purity
analysis reads the bodies of functions in other packages, and a
dependency's function bodies are checked only when reachability asks
for them. Under the rule that only contracts cross a package boundary
([Packages](#packages)), purity inference stays within a package while
functions called from another package's `static` clauses declare
`readonly` in their signature ([pure-functions.md](pure-functions.md)).

What a required proof adds to the plan in [ir.md](ir.md):

- Every clause's check, and the condition of each value of a
  refinement type, are kept in open ZIR, so that one lowering serves
  both `zena build` and `zena check --verify`.
- The fact passes run between the two lowerings.
- A proof's result is cached with the function's ZIR
  ([Incremental and parallel builds](#incremental-and-parallel-builds)
  has the key).

### Control flow and narrowing

The checker uses its flow graph (`packages/compiler/src/lib/analysis/flow.zena`)
for three things, and only one of them changes types: narrowing a
`var` local. After `if (node != null)`, `node` stays narrowed until
some path assigns it, and with loops that is a graph question. The
other two are errors: using a value after ownership of it was moved
elsewhere, and holding certain values across an `await`. Those change
no types, so they move to fact passes on open ZIR, as the same
checks are in Rust (MIR) and Swift (SIL).

The checker keeps its small backward-pointing narrowing graph
(`flow.zena`), and open ZIR owns the compiler's single real
control-flow graph. `flow.zena` is 242 lines today and shrinks to
roughly 150 lines once move and `await` nodes move to ZIR. It is a
lazy backward chain of flow nodes (the same design TypeScript uses),
already handles narrowing across nested closures via `enclosing`, and
keeps editor type checking fast without running lowering.

Three alternative arrangements were considered and set aside.

The first is a **shared syntax-only control-flow skeleton** built in
`bind` and filled in by lowering. Several Zena constructs need types
before their real blocks and edges exist: overloaded operators,
indexers and getters (which may be primitive ops or throwing calls),
`for … in` desugaring (range counter, array index, string iterator or
`Iterator.next()`), `match` exhaustiveness and pattern decision trees,
`Own<T>` drops, `never`-returning calls, and closure-enclosing
narrowing. Lowering would still have to split, expand and prune the
skeleton's blocks, while coupling `bind`, the checker and the 15,000-line
lowerer just to remove ~150 lines of `flow.zena`.

The second is having no flow graph in the checker at all, by narrowing
only names that cannot change (`let`, parameters, paths of immutable
fields), as Rust and Swift do. Zena narrows `var` locals today, and
keeping `flow.zena` preserves that at low cost.

The third is lowering before type checking. Zig lowers each file to an
untyped IR and does type analysis on the IR. Zena's inference follows
the shape of the syntax tree: a lambda's parameter types, a literal's
type and overload choice all come from an expected type flowing down
the tree. The checker is also not where a compile spends its time, so
the checker stays on the syntax tree.

### Facts shared between passes

A fact is useful to more than the pass that found it. The passes can
share one store of facts on ZIR, each with where it came from: a type,
a clause, a branch, a proof.

- Value analysis gives the solver the bounds of loop counters, which is
  the commonest invariant a programmer otherwise writes.
- The optimizer can use any fact in the store: to delete a check the
  pass proved, or to remove a branch that cannot be taken. LLVM takes
  range facts from front ends for the same purpose.
- One limit: the bounds check inside a WebAssembly array access is the
  engine's and cannot be removed by Zena. A fact can still remove
  Zena's own checks, such as the guard in `GrowableArray`'s index
  operator.

### Incremental and parallel builds

With lowering before reachability, a function's open ZIR depends
on the function's source and the interfaces it uses. Three things
follow.

- **Parallel.** A fact pass that reads one function and interfaces can
  run on every function at once.
- **Cached.** The result of a pass on one function can be stored
  under a cache key made from everything the pass read. For value
  analysis, that is the function's ZIR, the interfaces of what it calls,
  and the summaries it used. A solver proof may also have read the
  bodies of other
  functions in the same package. `zena verify` records which bodies
  each proof read, and those bodies are then part of the key. Only
  functions whose key changed are proved again. Dafny's
  editor support caches proofs this way, and uses the call graph and
  the control-flow graph to prove again only what an edit affected
  ([Leino and Wüstholz][dafny-caching]). Rust's compiler does the
  same for type checking and code generation
  ([incremental compilation][rustc-incremental]).
- **Found once, checked on every build.** The slow verifier finds the
  intermediate facts, such as a loop's invariant, and a tool writes
  them into the source as clauses. Value analysis then only has to
  check each clause on every build, which is the third idea of
  [The space between](#the-space-between). Zena is to have such a tool
  ([verifier.md](verifier.md)). The tool is not built yet.

## Costs

What is measured so far, all on this repository:

| What                                                              | Time or count           |
| :---------------------------------------------------------------- | :---------------------- |
| Checking one 892-line file                                        | about 0.2 s             |
| Checking, reachability and lowering of the same file              | about 0.5 s             |
| Compile of `packages/smt` for the pass, and the pass              | 2.0 s, of which 0.25 s  |
| The same with the solver                                          | 5.9 s                   |
| Compile of the verifier package for the pass, and the pass        | 19 s, of which 0.9 s    |
| The same with the solver                                          | 50 s                    |
| Solver-proved call obligations the pass settles, three packages   | 56 of 79                |
| Call obligations nobody proves, in the three packages             | 385 of 464              |
| Index-operator guards shown never to throw, at calls              | 104 of 623              |
| Raw array accesses shown in bounds, three packages                | 60 of 905               |
| Places that stop compiling when one getter gets a refinement type | 38 in about 4,000 files |

What these suggest for the three costs:

- **Build time.** The pass takes between a twentieth and an eighth of
  the compile that feeds it, before any work on its speed, and
  lowering is what a build needs anyway. The solver more than doubles the time. The cost that
  matters is in the editor, which does not lower today.
- **What the programmer writes.** For lengths, one type on a field and
  nothing at the reads. For the commonest pattern in code that already
  has clauses, "test, then call", nothing. For a counted loop over a
  collection, nothing. The large cost is in two rows of the table.
  "Call obligations nobody proves" is large because most values
  arrive with nothing stated about them, and only statements in the
  source fix that. "Raw array accesses shown in bounds" is small
  because a collection's own code needs its class invariant stated
  before its accesses can be shown safe. The standard
  library is the place to spend both efforts, since every program
  reads its values.
- **What the programmer has to understand.** Not measured. It depends
  on the error messages, and on whether the rules are few enough to
  hold in one's head. Wuffs and the Index Checker suggest that they
  can be.

## Decisions

States below distinguish what is already **Decided** in existing
design documents from what this document puts forward as **Proposed**
or leaves **Open**.

| Question                                                                          | State                                                                |
| :-------------------------------------------------------------------------------- | :------------------------------------------------------------------- |
| Only contracts cross a package boundary                                           | Decided ([verifier.md](verifier.md))                                 |
| A tool writes found facts into the source as clauses                              | Decided, not built ([verifier.md](verifier.md))                      |
| Lower to what is known, and refine when the program is known                      | Decided in principle; [ir.md](ir.md) plans most of it                |
| Every stage that makes or refines ZIR is called lowering                          | Proposed; [ir.md](ir.md) still says "link"                           |
| Narrowing stays in `flow.zena`; open ZIR owns the real CFG (no skeleton)          | Proposed                                                             |
| Pre-reachability IR is called open ZIR (keeping template ZIR for generic copying) | Proposed                                                             |
| Final struct layouts and vtable slots are assigned in Layout after Optimize       | Decided ([ir.md](ir.md) §10.2)                                       |
| Cross-package `static` callers require `readonly` in signatures (no body peeking) | Proposed                                                             |
| `pop()` on an empty array is a failed precondition                                | Proposed                                                             |
| Generic inference takes the base type when arguments mix the two                  | Proposed                                                             |
| The pass of fixed rules is called value analysis                                  | Proposed                                                             |
| Explicit refinement checks everywhere (no silent checks, no `strict` dialect)     | Proposed                                                             |
| Small specified flow-rule set for refinements; full value analysis optimizes      | Proposed                                                             |
| Plain refinements are structural; `distinct type` adds a nominal barrier          | Proposed                                                             |
| String prefix/suffix flow rules and template literal types                        | Open                                                                 |
| Solver-proved `static assert` supplies facts to flow rules and value analysis     | Proposed                                                             |
| Published proof records key on source/semantic hashes, toolchain as metadata      | Proposed                                                             |
| A build trusts a proof record that ships with a package                           | Proposed                                                             |
| A command that runs a package's recorded proofs again                             | Open                                                                 |
| Public preconditions default to unmarked `requires`; `static` only when needed    | Proposed                                                             |
| A guard matching a runnable `static requires` always satisfies it                 | Proposed; the set of conditions is not written                       |
| Narrower guards are not promised for `static requires`                            | Proposed; check removal for narrower guards may only grow            |
| `zena check` asks the solver about `static` clauses, as a build does              | Proposed                                                             |
| `--verify` on `zena check` and `zena build`; no separate `zena verify`            | Proposed                                                             |
| Strict verification gate (`--verify=strict`, SPARK Silver) bans unproved checks   | Proposed; escape hatches deferred until needed                       |
| Fast development flag (`--trust-static` / `--no-verify`) skips solver             | Proposed; flag name is open                                          |
| Expected failures use `Result`/`Option`/tuples; `requires` throws `ContractError` | Proposed                                                             |
| Optional `requires … else throw …` when a custom error class is needed            | Open                                                                 |
| Plain entry guards are optimized after inlining, never treated as contracts       | Proposed                                                             |
| Unannotated `var` widens structural refinements to base; flow tracks the fact     | Proposed (`let` and `distinct` stay narrowed)                        |
| A build removes a check that a dependency's recorded proof covers                 | Proposed: no by default; report optimization opportunity             |
| A getter that only returns a field is read as the field elsewhere                 | Open; the prototype does it                                          |
| Mutable class invariants over `#` private fields (needed for stdlib Silver)       | Needed; design belongs in [class-invariants.md](class-invariants.md) |
| The name of the type: `NonNegative`, `Natural` or `Index`                         | Open                                                                 |
| Where the specified flow rules are documented                                     | Open                                                                 |

## Documents affected

- [refinement-types.md](refinement-types.md): flow-proved conversion
  under the small specified flow-rule set, keeping `as` explicit for
  run-time checks, making plain refinements structural and allowing
  `distinct type` on refinements for nominal domains; unannotated `var`
  widening for structural refinements; and generic inference.
- [verifier.md](verifier.md): "Provers" describes interval analysis as
  not built; the prototype and its rules belong there, with how
  `static assert` feeds facts back into flow rules and value analysis.
  "Builds" gains value analysis in every build, source-hashed proof
  records, the fast solver-bypass flag, the strict verification gate
  (`--verify=strict`), and how `zena check`, `zena build` and
  `--verify` divide the work.
- [contracts.md](contracts.md): expected failures (`Result`/`Option`/
  inline tuples) versus preconditions (`ContractError`), optional
  error-naming syntax for `requires`, and guidance that public
  preconditions default to unmarked `requires`.
- [pure-functions.md](pure-functions.md): requiring `readonly` in
  public signatures across package boundaries instead of peeking into
  dependency bodies.
- [ir.md](ir.md): clause and fact records in open ZIR, fact passes
  between lowering to open ZIR and lowering to concrete ZIR, proof
  results in the cache, and the name of the whole-program phase.
- [library-proofs.md](library-proofs.md): source and semantic hashing
  for shipped proof records, with toolchain metadata.
- [class-invariants.md](class-invariants.md): a typed field as the
  cheapest form of a class invariant, and mutable class invariants
  over `#` private fields.

## Reading list

In an order that works for learning, with what each is for.

**Start here**

- [Jhala and Vazou, _Refinement Types: A Tutorial_][refinement-tutorial].
  The idea of a type with a condition, built up from nothing.
- [TypeScript handbook, "Narrowing"][ts-narrowing]. Flow-sensitive
  facts in a language most readers know.
- [Meyer, "Applying design by contract"][meyer92]. Preconditions,
  postconditions and who is at fault.
- [SPARK adoption guidance][spark-levels]. The levels, and how real
  projects decide how far to go.

**Analysis by fixed rules**

- [Møller and Schwartzbach, _Static Program Analysis_][spa-book]. A
  free textbook. Chapters on dataflow, intervals and widening.
- [Rival and Yi, _Introduction to Static Analysis_][rival-yi].
- [Cousot and Cousot, "Abstract interpretation"][cousot77]. The
  original paper.
- [Bodík, Gupta and Sarkar, "ABCD"][abcd]. Removing array bounds
  checks with ordering facts on SSA.
- [Logozzo and Fähndrich, "Pentagons"][pentagons]. The cheapest
  relational domain, built for array bounds.
- [Kellogg et al., "Lightweight verification of array
  indexing"][index-checker]. The Index Checker.
- Wuffs, the notes on [bounds checking][wuffs-bounds] and
  [assertions][wuffs-assertions]. A required proof by fixed rules,
  explained in a few pages.
- [Go's `prove` pass][go-prove]. The source is commented and readable.
- [Xi and Pfenning, "Eliminating array bound checking through
  dependent types"][xi-pfenning]. The same goal reached through types:
  annotations turn each bounds check into linear inequalities.
- [The Astrée analyzer][astree]. What abstract interpretation does at
  full strength: it showed the absence of run-time errors in the
  primary flight control software of the Airbus A340, 132,000 lines
  of C.

**Refinement types**

- [Rondon, Kawaguchi and Jhala, "Liquid types"][liquid-types].
- [Lehmann et al., "Flux: Liquid types for Rust"][flux]. Refinements
  with mutation.
- [Flanagan, "Hybrid type checking"][hybrid]. Prove what can be
  proved, check the rest at run time.
- [Foster, Terauchi and Aiken, "Flow-sensitive type
  qualifiers"][flow-qualifiers].
- [Castagna et al., "Revisiting occurrence typing"][castagna]. The
  theory of narrowing, with TypeScript and Flow as the examples.

**Contracts**

- [Findler and Felleisen, "Contracts for higher-order
  functions"][ho-contracts]. What a contract on a function value
  means, and who is blamed when one fails.
- [Barnett et al., "Verification of object-oriented programs with
  invariants"][oo-invariants]. When a class invariant has to hold and
  when a method may break it for a moment.

**Solver-based verification**

- [Leino, _Program Proofs_][program-proofs]. The textbook for Dafny,
  and the best way to learn what a loop invariant is by writing them.
- [De Moura and Bjørner, "Satisfiability modulo theories"][smt-cacm].
  What a solver is and is not good at.
- [Barnett et al., "The Spec# experience"][specsharp]. What made
  verification hard for working programmers.
- [Zhou et al., "Mariposa"][mariposa]. How unstable solver proofs are,
  measured.
- [Furia, Meyer and Velder, "Loop invariants"][loop-invariants].
- [Lattuada et al., "Verus"][verus]. Solver-based verification for
  Rust. Some of its authors also wrote the Mariposa study.
- [Klein et al., "seL4"][sel4]. The far end of the scale: 8,700 lines
  of C proved correct with 200,000 lines of proof and about 20
  person-years.

**Compiler structure**

- [Cytron et al., SSA][ssa-cytron] and [Appel, "SSA is functional
  programming"][appel-ssa].
- [Braun et al., "Simple and efficient construction of static single
  assignment form"][braun-ssa]. Building SSA straight from the syntax
  tree, which is what lowering does.
- [Rust, "Introducing MIR"][rust-mir] and [RFC 2094][rust-nll]. Why a
  required proof moved from the syntax tree to a control-flow graph.
- [Lattner et al., "MLIR"][mlir]. Progressive lowering.
- [Mokhov, Mitchell and Peyton Jones, "Build systems à la
  carte"][build-systems]. The theory behind incremental builds.
- [Rust compiler guide, "Incremental compilation"][rustc-incremental].
  A compiler as a set of cached queries.

**What makes analysis usable**

- [Sadowski et al., "Lessons from building static analysis tools at
  Google"][google-analysis].
- [Distefano et al., "Scaling static analyses at
  Facebook"][fb-analysis].
- [Johnson et al., "Why don't software developers use static analysis
  tools to find bugs?"][why-not]

[abcd]: https://doi.org/10.1145/349299.349342
[appel-ssa]: https://www.cs.princeton.edu/~appel/papers/ssafun.pdf
[astree]: https://www.astree.ens.fr/
[braun-ssa]: https://compilers.cs.uni-saarland.de/papers/bbhlmz13cc.pdf
[build-systems]: https://www.microsoft.com/en-us/research/wp-content/uploads/2018/03/build-systems-final.pdf
[cargo-check]: https://doc.rust-lang.org/cargo/commands/cargo-check.html
[castagna]: https://arxiv.org/abs/1907.05590
[cf-constant]: https://checkerframework.org/manual/#constant-value-checker
[cf-purity]: https://checkerframework.org/manual/#type-refinement-purity
[cf-regex]: https://checkerframework.org/manual/#regex-checker
[cf-tainting]: https://checkerframework.org/manual/#tainting-checker
[clousot]: https://www.microsoft.com/en-us/research/publication/static-contract-checking-with-abstract-interpretation/
[code-contracts]: https://learn.microsoft.com/en-us/dotnet/framework/debug-trace-profile/code-contracts
[cousot77]: https://www.di.ens.fr/~cousot/COUSOTpapers/POPL77.shtml
[dafny]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/12/krml203.pdf
[dafny-build]: https://dafny.org/latest/DafnyRef/DafnyRef#sec-dafny-build
[dafny-caching]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/12/krml245.pdf
[drat-trim]: https://www.cs.utexas.edu/~marijn/drat-trim/
[fb-analysis]: https://discovery.ucl.ac.uk/10084236/1/O%27Hearn%20AAM%20scaling-static-analysis-at-facebook.pdf
[flow-qualifiers]: https://www.cs.tufts.edu/~jfoster/papers/pldi02.pdf
[flux]: https://arxiv.org/abs/2207.04034
[freeman-pfenning]: https://www.cs.cmu.edu/~fp/papers/pldi91.pdf
[gcc-maybe-uninit]: https://gcc.gnu.org/onlinedocs/gcc/Warning-Options.html#index-Wmaybe-uninitialized
[go-prove]: https://github.com/golang/go/blob/release-branch.go1.26/src/cmd/compile/internal/ssa/prove.go
[houdini]: https://doi.org/10.1007/3-540-45251-6_29
[google-analysis]: https://storage.googleapis.com/gweb-research2023-media/pubtools/4365.pdf
[gradual-verification]: https://pleiad.cl/papers/2018/baderAl-vmcai2018.pdf
[ho-contracts]: https://users.cs.northwestern.edu/~robby/pubs/papers/ho-contracts-icfp2002.pdf
[hoare69]: https://doi.org/10.1145/363235.363259
[hybrid]: https://cormacflanagan.com/papers/popl06-hybrid.pdf
[index-checker]: https://homes.cs.washington.edu/~mernst/pubs/array-indexing-issta2018.pdf
[index-checker-manual]: https://checkerframework.org/manual/#index-checker
[jml-signals]: https://www.cs.ucf.edu/~leavens/JML/jmlrefman/jmlrefman_9.html#SEC109
[kildall]: https://doi.org/10.1145/512927.512945
[liquid-haskell]: https://ranjitjhala.github.io/static/refinement_types_for_haskell.pdf
[liquid-types]: https://ranjitjhala.github.io/static/liquid_types.pdf
[llvm-range]: https://llvm.org/docs/LangRef.html#range-metadata
[loop-invariants]: https://arxiv.org/abs/1211.4470
[mariposa]: https://www.andrew.cmu.edu/user/bparno/papers/mariposa.pdf
[meyer92]: https://se.inf.ethz.ch/~meyer/publications/computer/contract.pdf
[mlir]: https://storage.googleapis.com/gweb-research2023-media/pubtools/5945.pdf
[occurrence]: https://www2.ccs.neu.edu/racket/pubs/icfp10-thf.pdf
[octagon]: https://hal.science/hal-00136639
[oo-invariants]: https://www.jot.fm/issues/issue_2004_06/article2.pdf
[pcc]: https://doi.org/10.1145/263699.263712
[pentagons]: https://www.microsoft.com/en-us/research/wp-content/uploads/2008/03/sac08-.pdf
[program-proofs]: https://program-proofs.com/
[refinement-tutorial]: https://arxiv.org/abs/2010.07763
[rival-yi]: https://mitpress.mit.edu/9780262043410/introduction-to-static-analysis/
[rta]: https://doi.org/10.1145/236337.236371
[rust-mir]: https://blog.rust-lang.org/2016/04/19/MIR/
[rust-nll]: https://rust-lang.github.io/rfcs/2094-nll.html
[rustc-incremental]: https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation.html
[sel4]: https://trustworthy.systems/publications/papers/Klein_EHACDEEKNSTW_09.pdf
[smt-cacm]: https://doi.org/10.1145/1995376.1995394
[spa-book]: https://cs.au.dk/~amoeller/spa/
[spark-levels]: https://www.adacore.com/books/implementation-guidance-spark
[spark-libraries]: https://docs.adacore.com/spark2014-docs/html/ug/en/source/spark_libraries.html
[spark-pre]: https://docs.adacore.com/spark2014-docs/html/ug/en/source/subprogram_contracts.html#preconditions
[spark-run]: https://docs.adacore.com/spark2014-docs/html/ug/en/source/how_to_run_gnatprove.html
[string-domains]: https://doi.org/10.1002/spe.2218
[specsharp]: https://www.microsoft.com/en-us/research/wp-content/uploads/2011/06/krml196.pdf
[ssa-cytron]: https://doi.org/10.1145/115372.115320
[swift-pop-last]: https://developer.apple.com/documentation/swift/array/poplast()
[swift-remove-last]: https://developer.apple.com/documentation/swift/array/removelast()
[swift-sil]: https://github.com/swiftlang/swift/blob/main/docs/SIL/SIL.md
[ts-literal]: https://www.typescriptlang.org/docs/handbook/2/everyday-types.html#literal-types
[ts-narrowing]: https://www.typescriptlang.org/docs/handbook/2/narrowing.html
[ts-template]: https://www.typescriptlang.org/docs/handbook/2/template-literal-types.html
[verify-rust-std]: https://github.com/model-checking/verify-rust-std
[verus]: https://arxiv.org/abs/2303.05491
[whiley]: https://whiley.org/
[whiley-flow]: https://whileydave.com/publications/pea13_vmcai/
[why-not]: https://doi.org/10.1109/ICSE.2013.6606613
[wuffs]: https://github.com/google/wuffs
[wuffs-assertions]: https://github.com/google/wuffs/blob/main/doc/note/assertions.md
[wuffs-bounds]: https://github.com/google/wuffs/blob/main/doc/note/bounds-checking.md
[xi-pfenning]: https://www.cs.cmu.edu/~fp/papers/pldi98dml.pdf
