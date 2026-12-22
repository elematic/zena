# The type checker (`lib/checker/`)

The checker walks a module's AST, infers types, validates them, and
writes what it learned into the module's `SemanticModel`. The AST is
never mutated except for one case: a call or `new` whose arguments are
fewer than the callee's parameters gets the callee's default
initializers spliced into its argument list (`splicedArgCountOf`
records how many the caller wrote).

An expression's type is recorded on the expression's node. A type
annotation inside an expression gets a type of its own only where the
checker writes one: `x is T` records `T` on the annotation, while
`x as T` records it on the `AsExpression` alone, so
`getNodeType(asExpr.typeAnnotation)` is null.

`lib/checker.zena` is the public surface: `checkModule`, `beginModule`,
`finishModule`, `ModuleCheck`, `CheckResult`, `SharedCheckerState`,
`typesEqual`, `isNullableType`, `unwrapAliases`. Everything else lives
here. The libraries import each other freely and form one import cycle,
like `codegen/ir/`; the rules for what may cross a cycle are in
`docs/design/import-cycles.md`. In practice: every function one of
these libraries exports needs its parameter and return types written
out, and a module-level `let` is read only by the library that declares
it.

## Checking a module

Checking has two halves (`module.zena`). `beginModule` registers every
declaration's signature: imports, classes, interfaces, enums, mixins,
type aliases, `declare function`s and symbols. After it, every type
identity and member signature in the module exists, so a method body
can call a method of a class declared further down. `finishModule`
checks the bodies, then binds the module's exports. A module outside
any import cycle runs the two back to back; the members of a cycle all
begin before any finishes. A dependency module leaves its function and
member bodies for reachability to ask for (`DeferredModule`,
`docs/design/lazy-body-checking.md`).

Name resolution for values delegates to the scope pass's `ReferenceMap`:
an identifier resolves to a `Symbol`, and the symbol's binding type is
stored in and read back from the `SemanticModel`. Type declarations are
materialized on demand, by symbol identity, the first time anything
names them (`CheckerContext.#materializeFromSymbol`); a declaration has
exactly one type object however many modules or passes ask for it
(`SharedCheckerState.declaredNominalTypes`).

## Library map

| Library                     | Holds                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `context.zena`              | `SharedCheckerState` (what one compilation shares across modules) and `CheckerContext` (one module's check): type materialization, binding and reference resolution, the per-body context (return, yield and async types), the flow graph and its narrowing and move walks, the implicit-drop verdicts, diagnostics.                                                                                                                                                                                                                                                                                  |
| `module.zena`               | `checkModule`, `beginModule`, `finishModule`; `DeferredModule`; the compiler intrinsics the prelude does not declare; the import-cycle rules for one imported name.                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `annotations.zena`          | `resolveTypeAnnotation`: a type annotation node to a `Type`, with the inline-tuple, row-parameter and resource-mention rules.                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| `../types.zena`             | `typesEqual`, `unwrapAliases` and `normalizeUnionType`. The checker, type instantiation and codegen share the rules for flattening and deduplicating unions, dropping `never`, merging ownership handles and folding refinements into their bases.                                                                                                                                                                                                                                                                                                                                                    |
| `unions.zena`               | `createUnionType` checks representations and tuple discriminants and folds classes into supertypes where the checker can also adapt values to interfaces. `subtractNullFromType` and `stripNull` narrow a union.                                                                                                                                                                                                                                                                                                                                                                                      |
| `relations.zena`            | `isAssignableTo`, `isValidCast` and the other cast rules (opaque types and refinement types in `checkGuardedCast`, type-parameter minting), the `where` conditions that a cast to a refinement type checks and a test for one evaluates (`refinementChecksFor`; none for a value that is copied to become the type before `where`, a record with more fields or a tuple with an element that packs into an interface or is such a record, `isReadAs`), whether two record types have the same fields (`sameRecordShape`), the representation predicates (`isValuePrimitive`, `isReferenceType`, ...). |
| `generics.zena`             | `substituteTypeParams`, type-argument inference (`inferTypeArg`), constraint checking (`applyAndCheckTypeArguments`), `instantiateGenericClass` and `instantiateGenericInterface`.                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `adaptation.zena`           | `checkAndRegisterInterfaceAdaptation`: where a value crosses a representation boundary (class to interface, function re-wrapping, record repacking), recorded for codegen.                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `ownership.zena`            | The ownership rules (`docs/design/ownership.md`): second-class storage, affine values, moves (`recordArgumentMove`), owner-field moves, the implicit-drop candidates, `requireDisposable`.                                                                                                                                                                                                                                                                                                                                                                                                            |
| `contracts.zena`            | The rules for contract clauses (`docs/design/contracts.md`): `requires` and `ensures` conditions on a function, with `result` and `old(e)`, `invariant` conditions on a loop, and the `where` condition of a refinement type (`docs/design/refinement-types.md`), in which `self` is declared as `result` is in an `ensures`. A `spec` condition, an `old` argument and a `where` condition are recorded as a `PurityObligation`, which `compiler.zena` settles after every library is checked (`../../../CONTEXT.md`, "Purity Is Decided After the Check").                                          |
| `inline.zena`               | The rule for `inline` parameters, `let`s and `var`s (`docs/design/inline-parameters.md`): a walk of each body that declares one, classifying every reference by its parent node as a read, a forward or a use that would box it (`checkInlineBindingUses`), an inline `var`'s writes outside protected regions, and the function-value and signature rules (`rejectInlineFunctionValue`, `inlineParamsMatch`).                                                                                                                                                                                        |
| `function-id.zena`          | Function ids (`zena:worker`). `functionIdArgument`, which `calls.zena` calls on each argument of a call or `new`: a function passed for a `FunctionId<F>` parameter has to be the name of a top-level function, and stands for its id. `checkFunctionIdCall`, which `checkExpression` calls on every call, is the same rule for the argument of `functionId`. The function is recorded on the name for reachability to number (`SemanticModel.setFunctionIdReference`).                                                                                                                               |
| `protocols.zena`            | The iteration and future protocols: `getIterationProtocol` for `for`-in, `Iterator<T>`, `AsyncIterator<T>` and `Future<T>` construction and inspection.                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `narrowing.zena`            | What a condition narrows (`getNarrowedTypesFromCondition`), member-path keys, and the definitely-exits analysis.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| `literals.zena`             | Numeric literal typing against context (`checkIntegerLiteral`), and whether a literal argument adapts to a parameter.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `refinement-literals.zena`  | A literal where a refinement type is expected (`docs/design/refinement-types.md`, "The literal evaluator"): `refinementExpectedOfLiteral` and `typeLiteralAsRefinement`, which `checkExpression` calls, and `WhereEvaluator`, which computes a `where` condition for the literal or says what stopped it.                                                                                                                                                                                                                                                                                             |
| `refinement-subtyping.zena` | Structural subtyping between plain `where` refinements (`structuralRefinementImplies`): syntactic/semantic predicate matching, conjunction splitting, disjunction introduction, and constant integer/float interval implication. `distinct` and `opaque` refinements are excluded.                                                                                                                                                                                                                                                                                                                    |
| `refinement-flow.zena`      | Specified local flow rules for cast-free structural `where` refinements (`flowSatisfiesRefinement`, `flowSatisfiesCompoundRefinement`, `flowAdaptsToParameter`): collects predicate facts from `FlowPredicate`/`FlowMutation` nodes, propagates constant-bounded integer ranges and non-wrapping arithmetic, checks counted `for`/`while`/`for-in` loop bounds, matches pure calls by congruence, and summarizes string literal/concatenation prefixes, suffixes, and minimum lengths. `distinct` and `opaque` refinements are excluded.                                                              |
| `overloads.zena`            | Overload applicability and most-specific selection, for calls and operators.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `expressions.zena`          | `checkExpression`: literals, identifiers, assignment, `if`, casts, `is`, array, record, tuple and map literals, templates, `throw`, `try`, ranges, pipelines; `checkBinaryExpression`; `checkAwaitExpression`; `checkOperand`, which gives an operand of a built-in operation the type before a refinement's `where`, on the operand's node too, and keeps the refinement type for the verifier's compile (`SemanticModel.valueTypeOf`).                                                                                                                                                              |
| `members.zena`              | Member keys (name-keyed and symbol-keyed), `checkMemberExpression`, `resolveMemberType`, index expressions, static symbols.                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| `calls.zena`                | `checkCallExpression` and `checkNewExpression`: argument checking, default splicing, generic calls.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `functions.zena`            | `checkFunctionExpression`: arrows and `function` bodies, contextual parameter typing, generators and async bodies, captures.                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `statements.zena`           | `checkStatement`: declarations, `return`, `yield`, loops, `if`, imports and re-exports, `using`, tail returns.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `patterns.zena`             | `bindPattern` (irrefutable) and `checkPattern` (refutable): record, tuple, array and class patterns, and the type a bare class name in a pattern stands for. A name of a refinement type is a test of its `where` conditions, recorded on the name as on an `is` (`checkRefinementPattern`).                                                                                                                                                                                                                                                                                                          |
| `match.zena`                | `checkMatchExpr` and exhaustiveness: what each arm's pattern subtracts from the scrutinee's type. A test for a refinement type subtracts nothing, unless the value already has the type.                                                                                                                                                                                                                                                                                                                                                                                                              |
| `classes.zena`              | `registerClassDeclaration` (signatures, inheritance, case classes, mixin application, field decorators) and `checkClassBodies` (initializers, member bodies, interface conformance, the resource rules); `checkMethodSignature`, `checkMethodBody`, `checkSuperInitArgs`.                                                                                                                                                                                                                                                                                                                             |
| `declarations.zena`         | Interfaces and their constructors, type aliases and type operators, enums, mixins and decorators, `declare function`, `symbol`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |

## The flow graph

`CheckerContext` builds a control-flow graph (`analysis/flow.zena`) as
it walks a body: assignments, moves, narrowings, suspensions and joins
advance `currentFlow`. A reference's type is its declared type refined
by a backward walk from the reference to the body's entry
(`flowTypeOfBinding`, `flowTypeOfPath`), and use-after-move checking
walks the same nodes (`findLiveMove`). The walks memoize per join and
invalidate the entries a loop's back edge can change; see the comments
on `#walkBindingType`.

A narrowing to a class, or away from `null`, is checked again by the
cast that lowering puts at the read, and the walks rely on that: a
closure reads a `var` with the type it had where the closure was
written. A refinement type is erased, so nothing checks a narrowing to
one again. `#keepsRefinement` therefore gives a `var` its declared
type wherever the variable can have changed since the test: in a
closure, when a closure assigns it, and at the top level of a library,
an imported `export var` included (`#canChange`;
`docs/design/refinement-types.md`, "Narrowing a variable that can
change"). A new way to narrow has to go through the same rule.

## Well-known types

The checker never decides what a standard library type is from its
name. `ctx.tryResolveWellKnownType(WellKnown.X)` answers with the
declaration the library owns (`well-known.zena`), and `isWellKnown`
compares a type's name and declaring library. The remaining name-based
sites are listed in elematic/zena#288.

## Surveying a rule

To see where a proposed rule would fire before it becomes an error,
report each site with a temporary `ctx.warning(...)`, build stage A
(`npm run build:cli -w @zena-lang/compiler-zena`), and compile the code
to survey with it through `ZENA_COMPILER_WASM`
(`packages/compiler/CONTEXT.md`, "Debugging the compiler"), with
`ZENA_WARN_UNNECESSARY_CASTS=1 ZENA_CHECK_ALL_BODIES=1` set. Despite
its name, the first variable makes the compile print warnings of every
kind; without it none are printed (`compile-file.zena`). The second
checks every body of the standard library and the other dependencies
and reports what it finds there; otherwise a dependency's bodies are
checked only when reached, and its diagnostics are dropped.
