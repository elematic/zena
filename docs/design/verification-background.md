# Verification Background and Reading List

Status: **Reference.** A survey of how other languages sit between a
type checker and a proof assistant, followed by a curated reading list
for Zena's verification design. For Zena's own architecture, see
[checks-and-proofs.md](./checks-and-proofs.md). For Zena's value
analysis pass, see [value-analysis.md](./value-analysis.md).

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
is written.

### Languages with a second tool that proves

**SPARK** is a subset of Ada with a prover, GNATprove. It generates
the same checks Ada would run, as proof obligations, and hands them to
SMT solvers. A project picks an adoption level (Stone, Bronze, Silver,
Gold, Platinum) per unit ([SPARK adoption guidance][spark-levels]).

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
[value-analysis.md](./value-analysis.md#what-value-analysis-can-track).
Code Contracts is not supported in .NET 5 and later, and its
repository is archived ([Code Contracts][code-contracts]). The Spec#
retrospective is worth reading for why a contract system added to an
existing language and library was hard to sustain ([Barnett et
al.][specsharp]).

**Frama-C**, for C, has both kinds of prover over one annotation
language: Eva is an abstract interpreter, and WP is a solver-based
verifier. A project runs Eva first and sends what is left to WP. This
is the arrangement [verifier.md](./verifier.md) calls "provers in
turn".

### Languages where proof is the build

**Dafny** verifies every method before compiling it. Assigning an
`int` to a `nat` needs no cast, because the assignment is a proof
obligation. `nat` is itself a refinement of `int`, which Dafny calls a
subset type: `type Pos = i: int | i > 0 witness 1`. The compiled
program has no checks except where the programmer writes `expect`,
which is Dafny's run-time check. The price is that every build waits
for the solver, and that an unrelated edit can break a proof
([Leino][dafny], [Leino, _Program Proofs_][program-proofs],
[Zhou et al.][mariposa]).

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
precedent to Zena's flow-sensitive tracking of locals ([Kellogg et
al.][index-checker], [manual][index-checker-manual]). Fields,
parameters and returns carry declared qualifiers: `@NonNegative`,
`@IndexFor("xs")`, `@LTLengthOf("xs")`. Local variables carry none: a
dataflow pass works out what is known of each local at each point
(the manual's "Type refinement" section). There is no solver. The
authors ran it on large Java programs and found real bugs with few
annotations per thousand lines. One limit: the manual says the checker
"does not check for arithmetic overflow", so an index computed by
arithmetic that wraps is accepted. Zena's pass cannot make that
choice, because the compiler acts on the result.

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
[castagna]: https://arxiv.org/abs/1907.05590
[clousot]: https://www.microsoft.com/en-us/research/publication/static-contract-checking-with-abstract-interpretation/
[code-contracts]: https://learn.microsoft.com/en-us/dotnet/framework/debug-trace-profile/code-contracts
[cousot77]: https://www.di.ens.fr/~cousot/COUSOTpapers/POPL77.shtml
[dafny]: https://www.microsoft.com/en-us/research/wp-content/uploads/2016/12/krml203.pdf
[fb-analysis]: https://discovery.ucl.ac.uk/10084236/1/O%27Hearn%20AAM%20scaling-static-analysis-at-facebook.pdf
[flow-qualifiers]: https://www.cs.tufts.edu/~jfoster/papers/pldi02.pdf
[flux]: https://arxiv.org/abs/2207.04034
[go-prove]: https://github.com/golang/go/blob/release-branch.go1.26/src/cmd/compile/internal/ssa/prove.go
[google-analysis]: https://storage.googleapis.com/gweb-research2023-media/pubtools/4365.pdf
[ho-contracts]: https://users.cs.northwestern.edu/~robby/pubs/papers/ho-contracts-icfp2002.pdf
[hybrid]: https://cormacflanagan.com/papers/popl06-hybrid.pdf
[index-checker]: https://homes.cs.washington.edu/~mernst/pubs/array-indexing-issta2018.pdf
[index-checker-manual]: https://checkerframework.org/manual/#index-checker
[liquid-haskell]: https://ranjitjhala.github.io/static/refinement_types_for_haskell.pdf
[liquid-types]: https://ranjitjhala.github.io/static/liquid_types.pdf
[llvm-range]: https://llvm.org/docs/LangRef.html#range-metadata
[loop-invariants]: https://arxiv.org/abs/1211.4470
[mariposa]: https://www.andrew.cmu.edu/user/bparno/papers/mariposa.pdf
[meyer92]: https://se.inf.ethz.ch/~meyer/publications/computer/contract.pdf
[mlir]: https://storage.googleapis.com/gweb-research2023-media/pubtools/5945.pdf
[oo-invariants]: https://www.jot.fm/issues/issue_2004_06/article2.pdf
[pentagons]: https://www.microsoft.com/en-us/research/wp-content/uploads/2008/03/sac08-.pdf
[program-proofs]: https://program-proofs.com/
[refinement-tutorial]: https://arxiv.org/abs/2010.07763
[rival-yi]: https://mitpress.mit.edu/9780262043410/introduction-to-static-analysis/
[rust-mir]: https://blog.rust-lang.org/2016/04/19/MIR/
[rust-nll]: https://rust-lang.github.io/rfcs/2094-nll.html
[rustc-incremental]: https://rustc-dev-guide.rust-lang.org/queries/incremental-compilation.html
[sel4]: https://trustworthy.systems/publications/papers/Klein_EHACDEEKNSTW_09.pdf
[smt-cacm]: https://doi.org/10.1145/1995376.1995394
[spa-book]: https://cs.au.dk/~amoeller/spa/
[spark-levels]: https://www.adacore.com/books/implementation-guidance-spark
[spark-libraries]: https://docs.adacore.com/spark2014-docs/html/ug/en/source/spark_libraries.html
[specsharp]: https://www.microsoft.com/en-us/research/wp-content/uploads/2011/06/krml196.pdf
[ssa-cytron]: https://doi.org/10.1145/115372.115320
[swift-sil]: https://github.com/swiftlang/swift/blob/main/docs/SIL/SIL.md
[ts-narrowing]: https://www.typescriptlang.org/docs/handbook/2/narrowing.html
[verus]: https://arxiv.org/abs/2303.05491
[whiley]: https://whiley.org/
[whiley-flow]: https://whileydave.com/publications/pea13_vmcai/
[why-not]: https://doi.org/10.1109/ICSE.2013.6606613
[wuffs]: https://github.com/google/wuffs
[wuffs-assertions]: https://github.com/google/wuffs/blob/main/doc/note/assertions.md
[wuffs-bounds]: https://github.com/google/wuffs/blob/main/doc/note/bounds-checking.md
[xi-pfenning]: https://www.cs.cmu.edu/~fp/papers/pldi98dml.pdf
