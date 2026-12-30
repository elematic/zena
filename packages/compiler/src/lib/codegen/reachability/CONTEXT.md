# Reachability Analysis & Codegen Specialization (RTA)

This directory implements the whole-program reachability analysis and monomorphization/specialization pass for the Zena self-hosted compiler.

## Design Overview

In WebAssembly GC, having concrete struct and vtable definitions is required before code generation. To minimize the compiled code size and Wasm type section complexity, Zena utilizes a whole-program reachability analysis that performs **Rapid Type Analysis (RTA)**.

Instead of generating structures and function signatures for every class/interface or generic overload, the reachability pass starts at entry point roots (e.g. `main` or exports) and iteratively traverses reached functions and types. As new instantiations (`new Point()`) and dynamic dispatches are encountered, the pass resolves implementing virtual method overloads and queues them for traversal.

## Component Subsystems

To keep the codebase maintainable and maintain low AST traversal overhead, the reachability analysis is broken down into four cooperating modules:

```mermaid
graph TD
    Analysis["ReachabilityAnalysis (analysis.zena)"]
    Visitor["ReachabilityVisitor & TypeLowerer (visitor.zena)"]
    Specializer["Specializer (specialization.zena)"]
    CHA["ClassHierarchyAnalysis (hierarchy.zena)"]

    Analysis -->|Delegates AST walks| Visitor
    Analysis -->|Triggers specialization| Specializer
    Analysis -->|Queries class hierarchies| CHA
    Specializer -->|Queries subclass implementations| CHA
    Visitor -->|Discovers types / registers methods| Specializer
```

### 1. Central Coordinator: `ReachabilityAnalysis` (`analysis.zena`)

- Main entry point that manages RTA traversal queues (`reachableQueue`, `checkableQueue`).
- Configures and instantiates the helper subsystems in its constructor.
- Coordinates the overall compilation passes:
  - Pre-registers declared types to handle circular definitions.
  - Walks traversed functions iteratively until no new reachable symbols/methods are found.
  - Performs structural linker steps like linking base class vtables and resolving property getters/setters.

### 2. AST Visitor & Type Lowerer: `ReachabilityVisitor` & `TypeLowerer` (`visitor.zena`)

- **`ReachabilityVisitor`**: Traverses reached function and method bodies, discovering global dependencies, closures, and interface usage, and queues any newly referenced virtual members.
- **`TypeLowerer`**: Resolves structural types (`RecordType`, `TupleType`, etc.), array classes, and class/interface types to concrete WebAssembly types.
- **Open ZIR summary-driven discovery.** All reached declarations with checker dependency records — top-level functions, module variable initializers (including destructured globals), methods (including abstract/contract-only methods), constructors (lowered under their declaring class), field initializers, class declarations, accessors, module accessors, and closures (including `@ui` and node-literal blocks) — are lowered once per declaration to pre-reachability `OpenBody` (`open-lower.zena`), cached in `SemanticModel.openZirCache` (`open-cache.zena`) for model-local declarations (and in `WasmModule.openBodyCache`/`openSummaryCache` for cross-module mixin/decorator specializations), summarized once per active-clause mode via `summarizeOpenBody`, and driven by `ReachabilityVisitor.tryDriveFromOpenSummary`. The legacy AST `registerLiterals` and `registerInstantiations` walkers have been removed. Check-time `OpenBody`s lowered for ownership/borrow flow checks and persisted `.zir` disk cache bundles (`open-disk-cache.zena`) populate the same per-model cache; subsequent monomorphizations and compiles sharing the same `SemanticModel` reuse the cached `OpenBodySummary` and `OpenBody` directly, and `ModuleGenerator.#tryOpenLower` / `tryOpenLowerPresplit` reuse the cached `OpenBody` without re-lowering from AST. Inactive `spec`, `debug`, and verifier-fact clause blocks are bypassed during summarization in non-verification builds so spec-only helpers and failure strings are not reached. A method's body also runs the contract clauses it takes on from the methods it overrides or implements, which belong to declarations no walk visits as a body; `#walkInheritedContracts` walks them with it.
- **Look a member access up by `accessKeyOf(model, expr)`**
  (`semantic-model.zena`). A member declared with a symbol is keyed by
  that symbol's identity (`:act~t368`), which only the checker can
  resolve and which it records on the access node. A key built as
  `":" + property.name` matches only the symbols the compiler invokes
  itself (`:dispose`, `:iterator`), whose keys are fixed
  (`SymbolType.protocolKey`).

### 3. Monomorphizer: `Specializer` (`specialization.zena`)

- Performs generic class and interface specialization.
- Maintains lists of instantiated classes. When a generic class is instantiated, it generates specialized vtables, structs, and physical methods corresponding to that concrete type argument combination.
- Instantiates specialized generic function signatures.

### 4. Class Hierarchy Analysis: `ClassHierarchyAnalysis` (`hierarchy.zena`)

- Manages caches for subclass relationships (`isSubclassOf`).
- Resolves dynamic overrides, locating the concrete `MethodDefinition`, `AccessorDeclaration`, or `FieldDefinition` that implements a virtual slot on a subclass.
- Collects implementing interfaces transitively.

## An Erasure Is Not a Specialization

A type parameter lowers to `anyref`, so `Store<K, V>` named from inside
generic code is discovered as `Store<anyref, anyref>` — which
`isConcrete` accepts, because anyref is a type (and a real one:
`let x: anyref = "hi"`). It must not become a specialization. Every
value the mention stands for is some real specialization, discovered on
its own, while believing in the erasure makes it a fan-out target for
every reached member of the generic class and, once instantiated, gives
it a class vtable global whose slots force-reach an erased body of every
method — none of which lower when the class uses `hash`/`eq`, which
dispatch on their operand's type.

The mentions that fabricate one are plumbing, not code that runs:
`#linkSuperAndVT` naming a subclass template's supertype, and the walk
of a generic class's own template naming its field types.
`containsErasedType` (in `codegen-utils.zena`) is what asks whether a
type IS an erasure — `ErasedType` in `types.zena` is a distinct
codegen-internal type, so this is a fact about the type rather than a
guess about which walk produced the mention. The erased class's struct
is still registered, because erased signatures and fields refer to it.

Nothing is emitted at an erasure, including the erasure of a generic
FUNCTION. `fill<T>(v)` named from inside `outer<T>`'s body is not a call
site, it is the template of one: every value it stands for belongs to
some `fill<i32>` a real call site names. `noOpenTypeParameters`
(`visitor.zena`) refuses to specialize on arguments that are still bare
type parameters, so `fill_spec_erased` is never minted, and with it goes
the only thing that ever ran `new Full<T>` as `new Full<erased>`.

`walkingTemplateOf` does not cover this and structurally cannot: it is
`ClassType | null`, set only for a non-concrete class referrer, so it is
always null while walking a generic top-level function.

So `registerSpecializedClass` stops after the struct for an erasure — no
vtable slots, no methods, no constructor — `#buildClassInterfaceVTables`
skips it (an erasure passes `isConcrete` but has nothing to put in a
trampoline slot), and a member referrer whose class is an erasure
registers nothing. The struct itself is still registered, because erased
signatures and fields name it.

The two halves check each other. Mint an erased function specialization
without the class half and lowering fails loudly — `constructor missing
for Full~s867_erased @fill_spec_erased` — instead of emitting a dead
body that happens not to be called. In the compiler's own module this
removed 87 functions (15,155 → 15,068), every one of them unreferenced
from any non-erased body.

A trap when measuring this: `getTypeKeyForSpecialization` maps a bare
`TypeParameterType` and an `ErasedType` to the SAME key, `"erased"`. So
`fill_spec_erased` may have been minted with a raw `T` and never an
`ErasedType` at all, and a `containsErasedType` probe will not see it.
`Array<T>` and `Array<erased>` are likewise one class,
`Array~s777_erased` — which is why `containsErasedType` answers true for
a bare type parameter too.

## A Specialization Is Keyed by Representation and Ownership

`getTypeKeyForSpecialization` keys a type alias by its target and an
enum by its backing type, except for the aliases that decide what a
body may do with a value (`specializesApart`): `Borrow<R>` and
`Unmanaged<R>` on a restricted type, which key apart from `Own<R>` (that
is, `R`), `Scoped<T>`, which keys apart from `T`, and refinement types
(`ta.predicate != null`), which key apart from their base so `as T` and
`is T` evaluate their `where` conditions (#1734). So `C<Own<R>>`,
`C<Borrow<R>>` and `C<Unmanaged<R>>` are three specializations of `C`
with one layout, and a body's `T` names its instantiation's own handle.
See owner-futures.md §"Specialization".

A string literal type, a template literal type and a union of them key
as `String`, so `Box<'read' | 'write'>` is the specialization
`Box<String>`. The key of the standard library's String class is the
fixed text `String`, without the symbol id that every other class's
key has, so that a literal type's key needs no String class at hand. A
key therefore depends on the type alone. It is computed once and kept
on the type, by the check's analyses as well as by code generation.

Three things have to agree for that to hold, and a new key or erasure
has to keep them agreeing:

- **The erasure of a type argument.** `eraseTypeParameters` erases a
  handle to its resource, which is right for a value's type and wrong
  for a type argument, since discovery registers specializations from
  erased types and lowering often looks them up unerased. Class,
  interface and mixin arguments go through `eraseTypeArgument`
  (`type-mapping.zena`), which keeps the aliases a key keeps, inside
  tuples, unions, records, arrays and function types too. So inside a
  specialization `Own<R>` reads as a bare `R`, and `holdsOwner`
  (`types.zena`) counts a bare resource class as an owner.
- **The discovery key.** `getTypeUniqueKey` dedupes discovered types.
  An alias instance's target is its declaration's `T`, the same for
  every handle, so it keys a kept-apart alias by its kind and what it
  wraps.
- **The specialization key** above.

An alias instance keeps its declaration's unsubstituted target, so
"its target" means `instantiatedAliasTarget` (`codegen-utils.zena`):
for `opaque type Own<T> = T` and the other handles, the argument. Read
as the bare target, every handle was the erasure of `T`, and a generic
function called at one was minted as an erasure (#789). `isConcrete`
and `containsErasedType` read it the same way.

The hybrid mode planned in docs/design/generic-specialization-strategy.md,
which shares one body across reference type arguments, keeps this axis:
arguments share a body only within one ownership kind.

Two types that are not one type must not have one key, since the key is
all that tells `Box<A>` from `Box<B>`. So a type with a list of parts
writes the list in brackets, with `,` between the parts:
`rec{a:i32,b:String~s3}` for a record, `tup(i32,bool)` and
`itup(i32,bool)` for a tuple and an inline tuple, `union(A~s5,null)`,
and `fn(i32)=>bool` for a function type. A field's name is followed by
`:`. None of those characters can be in a name. Joined with `_` alone,
`{a: i32, b: i32}` and `{a_i32_b: i32}` were both `rec_a_i32_b_i32`,
and a class had one specialization for the two. A class's own type
arguments are still joined with `_` (`Box~s5_i32`): the id after the
class's name ends the name, and the class says how many arguments
follow. A new kind of type with a list of parts needs brackets too.
`src/test/codegen-utils_test.zena` has a pair of types for each kind.

## A Synthesized Member Is Replayed by Name

A member reached on a generic class is recorded against the generic
and replayed for each specialization that arrives later
(`recordReachedClassMember`, `noteSpecialization`), keyed by its AST
node. A member the checker synthesized has no node: a case class's
`==` and `hashCode`, and a release member (`:dispose` of a resource
with only owner fields, `[release]` of a `scoped T` class). A reached
release is recorded by class (`#reachedSyntheticReleases`) and
`noteSpecialization` replays it before its duplicate check, since
discovery can list a specialization that is only instantiated later.

Read the synthesized flag off the declaration, `synthesizedRelease(ct)`,
never off an instantiation: an instantiation copies
`hasSyntheticRelease` when it is made, and one made before its class
finished registering (`Some<T>` while `zena:core` registers) holds a
stale false.

## A Generic Method Exists Only Per Specialization

A method's OWN type parameters are a separate axis from its class's.
`registerGenericMethodUse` mints `map_spec_i32` per call site; the
unspecialized registration — the body at the method's erasure — is not
a function, so:

- it gets no class-vtable slot (a slot is one `ref.func` of one
  signature, and a generic method has no single signature), and
- the member referrer in `processQueues` does not reach it
  (`isGenericAtErasure`).

Emitting it anyway put one dead body per specialization of the class in
every module (80 `Array<X>.map` in the compiler's own, referenced by
nothing), and those bodies' `new Array<R>` were the only thing that ever
made an erasure look constructible — which is why the rule above can be
flat. It is also what `zir unsupported: method not found` found where a
specialization should have been. See §15 of
`docs/design/binary-size.md`.

Virtual calls follow the same per-specialization rule on both interfaces
and classes:

- **Interface receivers**: a generic method called through an
  interface-typed receiver records a `GenericInterfaceMethodDemand`
  (visitor → `demandGenericInterfaceMethod`), and each demand becomes
  one interface vtable slot named by the same `getSpecializedName`
  mangle. Slots are appended and per-class trampolines built inside the
  `#buildClassInterfaceVTables` fixpoint — a class can join a demand's
  interface in any round, so the fan-out to implementing classes happens
  at trampoline build, not at demand time. Trampolines adapt covariant
  class-typed results (pack through the pair vtable) and `this`-narrowed
  callback parameters (a synthesized closure forwarder). See
  `docs/design/generic-interface-dispatch.md`.
- **Class receivers**: a non-static generic method called through a
  class-typed receiver records a `GenericClassMethodDemand` rooted at
  `getMemberRootClass(targetClass, methName)` (visitor →
  `demandGenericClassMethod`). `#syncGenericClassSlots` appends the
  specialized slot name to `classVtable` across the root class's
  hierarchy, specializes overrides (or registers a vtable slot stub when
  abstract) on subclasses, and re-orders laid-out `vtableStructType`
  fields root-first so `#fillReachedSlots` and `#pruneUndispatchedSlots`
  treat the specialized slot identically to a non-generic method slot.

## A Generic Overload Is Named by Its Signature and Its Type Arguments

Two overloads can be called with the same type arguments:
`slots<T>(holder: Box<T>)` and `slots<T>(holder: Shelf<T>)`, both with
`i32`. Each is its own function, so everything that names a
specialization of an overloaded function or method has the overload's
signature key in it (`getSignatureKey`, which writes a type parameter
as `erased`): `slots$Box<erased>_spec_i32`.

- **Top-level functions.** `WasmModule.overloadedGenericFunctions` has
  the symbols with several declarations of which one is generic.
  `genericOverloadOf(symbolId, use)` gives the declared overload that a
  use of such a symbol selected, from the use's function type
  (`genericSource` of an instantiation), and null for any other symbol.
  Every `instantiateGenericFunction`, `getSpecializedFunctionKey` and
  `getSpecializedFunctionKeyName` takes that overload, in the visitor
  and in `ir/open-specialize.zena` alike: a site that passes null where
  the other passes the overload looks a function up under a key nobody
  registered. `Specializer.instantiateGenericFunction` finds the
  declaration to compile by the signature key
  (`#genericDeclarationWith`); `genericFunctions` holds only the first
  generic declaration of a symbol.
- **Class receivers.** The slot is `overloadSlotName` of the declared
  overload, with the type arguments after it. A subclass that overrides
  one overload is compiled with the signature its own method node
  declares (`overloadDeclaredBy` in `registerClassMethod`): the
  inherited signature with the same key has the base class's type
  parameter in it, which is not the one the subclass's body names.
- **Interface receivers.** `GenericInterfaceMethodDemand.overload` is
  the interface's declared overload (`interfaceCallOverload`), and the
  slot is `interfaceOverloadSlotName` with the type arguments after it.
  A class's method fills the slot when its signature key, with the
  class's type arguments in it, is the demand's (`#implementsDemand`).

A function value and a function id of an overloaded function are the
first declaration (#2036), so those sites pass the type the checker
gave the name.

## An Interface Slot Exists Only When Something Calls It

An interface vtable struct starts empty. A member gets a slot when
reachable code calls it through the interface, recorded by
`demandInterfaceMember`, or through an interface it extends: an upcast
(`repackInterface`) copies the target's slots out of the source's
vtable by name, so `#interfaceLineage` makes a demand on an interface
count for every interface below it. `#syncInterfaceSlots` appends the
slots inside the class-interface vtable fixpoint, and pair vtables
built earlier get trampolines for the new tail. Each slot is a
trampoline per packed class, and each trampoline reaches a method, so
a slot nothing dispatches through used to keep that method and
whatever it constructed (#425). Trampolines are also the only thing
that reaches an implementation through an interface: a class never
packed as an interface cannot be dispatched to through it.

So **a new interface dispatch in lowering needs a demand**, or it
fails with `interface member not in vtable: <member>`. Node-level
dispatches go in `noteInterfaceDispatch` (visitor), which both body
walks run — most bodies get `registerInstantiations` and the checker's
dependency records, not `discoverNodeTypes`, and the records hold no
interface members. Dispatches a construct implies
without naming them (a generator's `next`, an async frame's `run`,
`:toString` in a template) are demanded where that construct is
registered. See §19 of `docs/design/binary-size.md`.

A class-interface vtable exists only for a specialization something
packs. `demandPackPair` marks the pair a pack site resolves to,
`(Box<i32>, Shape<i32>)`, and the vtable phase builds `Box<String>`'s
vtable only if a pack of `Box<String>` marks it too. A pair that still
holds a type parameter or an erasure marks nothing: it comes from a
walk of a generic body under its own parameters, and the walk under
each substitution marks the real pair. Marking the generic pair
instead built 3,749 vtables and 9,487 trampolines in the self-compile,
of which 195 and 812 survived harvest (#815).

## A Class Nothing Reaches Specializes Nothing

`#layoutClassStructs` lays out every declared class in every loaded
module, emitted or not — the layout is what registers a class's
members, and a class can pick up evidence after its turn. But laying
one out walks its members' signatures, and a signature's mention of
`Completer<i32>` is not a `new Completer<i32>()`.

`layingOutUnemittedClass` is set for the classes with no emission
evidence — the same question the type section is rooted from:
instantiated, or named by reached code. Under it a mention still
registers the specialization's struct, because fields and signatures
name it, and stops there: `discoverType` neither instantiates it nor
puts it on the generic's `specializedClassTypes` list.

Being on that list is what makes a specialization travel.
`instantiateClassType` instantiates every listed sibling, and
`recordReachedClassMember` fans each newly reached member of the
generic out over all of them — so one unreachable class's field type
was enough to emit `Completer`, `Future` and `Box` whole at type
arguments no reachable code names. To keep passing over a mention from
losing a real specialization, the list is no longer built by discovery
alone: `noteSpecialization` is also called from `instantiateClassType`,
so a specialization rejoins the register at the `new` that makes it
real. See §18 of `docs/design/binary-size.md`.

## Interface Type Tests Read Per-Class Tables

`x is I`, `x as I` and `case I` mean "the class of `x` implements `I`",
answered from a `TypeInfo` table hung off the class vtable rather than
a `ref.test` of the interface's fat pointer struct, which only says how
the value is held. The visitor records each site with its operand's
static type (`noteTypeTestSites`), `#markTypeTestPairs` turns the sites
into the `(class, interface)` pairs that can answer true once the
instantiated classes are known (inside the late vtable fixpoint, since
each pair needs its class-interface vtable), and `#layoutTypeTests`,
after slot pruning, lays out `TypeInfo`, `VTableBase`, `Object` and
`FatPtrBase` for exactly those classes and orders the globals so the
initializers' `global.get`s point backwards. A program that tests no
interface emits none of it. See `docs/design/interface-type-tests.md`.

`FatPtrBase` has a second user. A `===` whose operand is an `anyref`,
or a union an interface value fits in, unwraps a fat pointer through it
when the program runs. `noteEqualityUse` records that such a compare is
reached (`WasmModule.identityOpenSite`), and `#layoutFatPointerBase`
then makes the base, tested interfaces or not.

A test for a class is a third user. `value is Note`, `value as Note` or
a pattern that names `Note`, on a value of a type such as
`Marker | String`, looks for the instance behind a fat pointer when one
can hold a `Note` (`classCanBeHeldIn` in `type-mapping.zena`).
`#noteTypeTest` records that such a test is reached
(`WasmModule.classTestOpenSite`). Lowering asks `classCanBeHeldIn` of
the same two types (`LoweringContext.looksForPair`), and fails the
compile when it needs the base and reachability did not make it, so a
new kind of test for a class has to be counted here too.

## A Refinement's Condition Is Reached From Its Casts

`n as Positive` and `n is Positive` run the `where` condition of
`Positive`, which lowering compiles where the cast or the test is
written. The condition is in no function's body, and it may be in
another library than the cast. So the visitor, at each cast and test
that the checker recorded conditions on (`noteRefinementChecks`),
follows the dependencies the checker recorded for the condition, which
is how a function the condition calls is reached, and walks the
condition for the types it uses. The checker records those
dependencies under the clause's node (`checkRefinement`), because the
walk of a body finds callees through dependency records and not
through the nodes it visits. A pattern's name that tests for a
refinement type (`case Positive:`) is such a test, and
`#noteTypeTestPattern` reaches its conditions the same way.

In the verifier's compile a parameter of a refinement type runs the
conditions too, at its function's entry, and so does each value of
one where a body reads it (`lowerRefinementFact`).
`noteRefinementChecks` does the same for each `Parameter` of a body
that is walked and for each node whose value the checker gave a
refinement type (`SemanticModel.valueTypeOf`). Both are sites of
`registerInstantiations` in that compile only. A condition is reached
once for the whole compile (`#factConditions`), since lowering emits
it at many reads.

A build with `--host-refinements check`
(`WasmModule.checksHostRefinements`) runs the conditions on each value
the host hands in, and the visitor is what decides where
(`#hostConditions`, which also reaches the conditions):

- An exported function of the entry library, or an exported setter,
  with a parameter of a refinement type is marked
  `checksHostArguments`, and lowering checks the parameter at the
  function's entry. The export is the function the program calls, so
  argument explosion leaves a marked function alone: a core would take
  the body, and the check with it, away from the function the host
  calls.
- The `set:` export of an exported variable gets the conditions as
  `hostConditions`.
- An `@external` function with a refinement type as its result gets a
  function made around the import (`<name>$checked`,
  `hostCheckedImport`), which takes the import's place in
  `functionMap`. Calls and function values of the external function
  resolve through `functionMap`, so every one of them runs the check.
  `markFunctionReached` reaches the import from the made function.

## A Host Function Has One Import

`discoverDeclareFunction` makes the import for an `@external`
declaration. Two libraries may declare the same host function, and a
component's core module may import a name only once, so a declaration
with the module, name, options and core signature of an earlier one
takes that one's `WasmFunction` (`#declaredImport`). Declarations that
differ in any of those stay two imports; `buildComponentShape` reports
them on the component targets.

## A Function That Gets a `sendable` Type Gets a Maker and a Writer

A closure or a function's name that gets a `sendable` function type is
a site the checker recorded (`SemanticModel.getSendableFunction`), and
lowering puts an `OpenRefSendableFunction` there, around the ordinary
function value (docs/design/sendable-functions.md, "Representation").
The value is a struct with two more fields, the writer and the value's
number in a worker message (`WasmModule.sendableClosureStruct`), which
`discoverType` marks reached for every `sendable` function type.

`noteSendableFunction` is called with the function a value of the site
runs: a closure's function where `analysis.zena` registers it ("3.
Record reached closures"), and the function-value wrapper of a
top-level function from `#noteSendableName`, which the walk of a
body's Open ZIR summary (`summary.sendableFunctions`) and
`discoverIdentifierReferenceAsValue` call. It makes three things that
nothing in the source names:

- **The standard library function the writer calls**:
  `$writeSendableClosure<E, F>` for a closure that captured values of
  type `E`, `$writeSendableFunction<F>` otherwise (`#sendableConverter`,
  which specializes it). A program that does not load the library has
  neither, and the function then gets no maker and no writer: the
  third field of its values is null.
- **The maker**: a `WasmFunction` with no AST node (`sendableMakerFor`
  is the function), which takes the captured values, or nothing, and
  gives the value of the `sendable` type. It is numbered as a function
  id is, with the type `(captured: E) => F` or `() => F`.
  `FunctionLowerer.lowerSendableMaker` in `ir/lowering.zena` writes its
  body.
- **The writer** (`sendableWriterFor` is the function), which the third
  field refers to. It reads the captured values from the context and
  calls the library function with the maker's number
  (`lowerSendableWriter`).

`ir/open-specialize.zena` finds the writer on the function
(`WasmFunction.sendableWriter`): for a closure through
`closureFunctionOf`, for a name through `functionValueWrapperOf`,
which computes the wrapper's key as the `OpenRefFuncValue` branch does.
`#noteSendableName` computes the same key, and throws when no wrapper
is registered under it.

A closure is compiled as an `F`, which can differ from the closure's
own type in the result (`sendableFunctionAccepts` in the checker).
`noteSendableFunction` throws when the function does not have the
signature that a value of type `F` is called with, since the other
instance calls what it rebuilds as an `F`.

## A Message's Encoders Are Reached From Calls

`encode<T>` and `decode<T>` of `zena:worker` are intrinsics, and
lowering emits the code for `T` where one is called
(`ir/message-codec.zena`). The code calls functions that nothing in the
source names: the standard library's `$message…` helpers, and one
function for each tuple, record, array and class type in `T`. So the
visitor, at each call (`noteMessageCodec`, from
`#noteIntrinsicEqTargets`, which both body walks run), queues the
helpers and registers the functions, going down through elements and
fields. A walk of a generic body under its own type parameters
registers nothing: the walk of each specialization names the type.
`codegen/message-codec.zena` holds what the visitor and lowering have to
agree on: which part of a message a type is, and a function's key. A
type that has no encoder is reported here, as a thrown error. A class
of the standard library has one only when it declares `Sendable`
(`declaresSendable`): the checker's rule for `final` classes would let
in a class that holds an address in linear memory.

An owned end of a channel (`EndPart`: `Sender<T>`, `Receiver<T>`,
`ByteSender` or `ByteReceiver`, found by `isChannelEndClass` in
`well-known.zena`) has no function of its own kind. Its encoder and
decoder are functions written in the standard library's
`worker/component.zena`, `$messageMoveSender<A>` and
`$messageTakeSender<A>` and the like, which call `moveInto` and
`takeFrom` (`messageEndFunction` gives the name). `#noteMessageEnd`
queues the two for a byte end by name, and for a typed end specializes
the generic one at the end's type argument and stores it in
`messageEncoders` or `messageDecoders` under the end's key, where
lowering finds it.

A function of a `sendable` type (`FunctionPart`) has no function of
its own kind either. Its encoder is the writer that the value holds
("A Function That Gets a `sendable` Type Gets a Maker and a Writer"
above), which is registered where the function gets the type. Its
decoder is the standard library's `$messageReadFunction<F>`, which
`#noteMessageFunctionValue` specializes at the type and stores in
`messageDecoders` under the type's key. A function value has a number
in a message as a class instance has, so the visitor also queues the
functions of the standard library that give and look up numbers
(`$messageEnter` and the others). A function can have captured a
class instance, so `messageHoldsObject` is true for the type: the
drain functions are registered, and a field or an element of the type
is late where one of a class type would be. The writers and
`rebuildClosure` call `encodePart<E>` and `decodePart<E>` for the
captured values (the intrinsics `message.encode_part` and
`message.decode_part`), which the visitor treats as `encode` and
`decode`.

A union of tuples (`TupleUnionPart`: `Option<T>`, `Result<T, E>`) gets
a function as a tuple does. Its parts are the slots of the union's
layout and not the elements of its tuples, so the visitor goes down
through the types that `messageUnionParts` gives: a slot that some
tuple leaves empty is written as `T | null`, and a slot that tuples
fill with numbers of different types as an `i32`. The union of a
`TupleUnionPart` has its tuples sorted (`tupleUnionOf`), and the
function's key is that union's. So `A | B` and `B | A` get one
function, and a message written as one can be read as the other.

A union of classes and interfaces, with or without text among its
members (`ClassUnionPart`: `Start | Stop`, `Shape | String`), gets a
function too. `classUnionPart` gives the union its members in an order
of their own, text first and then the classes and interfaces by name,
and a member's place in
that union is its number in a message. The visitor registers the
function of each member (`#noteMessageFunction`), and for a decoder
queues the standard library function that throws for a number no
member has. In lowering, `encodeClassUnion` tests the value against
each member with `ref_test`, a class after the classes that extend it,
and `decodeClassUnion` finds the member by a search by halves on the
number. A member that is an interface or a class others extend is
written by its open function, so the classes under it are found as
they are for any open type. The test for an interface member is a
`ref_test` for the interface's pair struct, so it passes for a value
held as that interface and not for a plain instance of a class that
implements it.

A class's function is registered before its fields are walked, which is
what ends the walk of a class that holds its own type. A decoder makes
the instance without a constructor, so the visitor instantiates the
class itself for a decoder: a class that a program only ever receives
is otherwise never allocated, and has no struct.

A class with a field that is written late, a `GrowableArray` whose
elements can hold instances (`messageCountedElement`), and an array
whose elements can hold instances, get a second function for each
direction
(`#noteMessageLate`; `messageFieldIsLate` and `messageHoldsObject` in
`codegen/message-codec.zena` say which). Its place in
`WasmModule.messageLateEncoders` or `messageLateDecoders` is the number
that the writer or the reader keeps with each holder that waits. One
more function for each direction, the drain function
(`#noteMessageDrain`), takes the holders in turn and calls the function
with the number. It is registered with the first class of a direction,
and lowering calls it after an `encode` or a `decode` whose type can
hold an instance, so both sides go by `messageHoldsObject` of the type
and by nothing about the rest of the module. All of these are
`WasmFunction`s with `messageEncodeType` or `messageDecodeType` set, as
the functions of whole values are; `messageRole` tells them apart.

A type whose value can be an instance of several classes (a sealed
class, a class that others extend, an abstract class, an interface:
`OpenPart`) gets a function that writes or reads the number of the
instance's class and calls that class's function
(docs/design/concurrency.md, "Types with several classes"). The
visitor cannot register the classes at the call, because a class under
the type can be instantiated later in the walk. It registers the open
function and records a `MessageOpenUse` (`#noteMessageOpen`), and
`#markMessageClasses` goes through the uses in both late loops, beside
`#markTypeTestPairs`: every instantiated class under a use's type is
added to `WasmModule.messageOpenClasses` under the type's key, and its
own function is registered (`noteMessageClass`). A class's place in
that list is its number in a message, for the encoder and the decoder
alike. `ClassHierarchyAnalysis.isSubclassOf` does not tell `Ok<i32>`
under `Outcome<i32>` from `Ok<i32>` under `Outcome<String>`, so the
pass compares class keys up the `superType` chain (`#extendsExactly`).
A decoder of an interface also demands the pair that packs each class
into the interface (`demandPackPair`). A class that can have instances
of its own and is extended has both functions under one key: the exact
one in `messageEncoders` and the open one in `messageOpenEncoders`.
The interface `Sendable` itself is an open type too, and the only
interface of the standard library that is one: the classes under it
are every instantiated class that declares `Sendable`, the standard
library's collections included, so one field of that type registers a
function for each of them.

`Error` and the classes under it are open types as well, though they
declare nothing (docs/design/concurrency.md, "Errors"). The classes
under one are every instantiated class of errors, and a program has
many that no author meant for a message. So for a use whose type is a
class of errors, `#markMessageClasses` asks `messageErrorWrittenAs` of
`codegen/message-codec.zena` about each class: when a message cannot
hold the class's fields, the list gets the nearest class above it that
a message can hold, and not the class. An instance of the class then
passes the encoder's `ref_test` for the class above, and is written as
one. The class above may be one the program never instantiates. Its
decoder is registered like any class's, which instantiates it. The
field of `Error` for the stack it was made on, a `StackRef | null`, is
a part of its own (`StackPart`): the visitor queues the standard
library's `$messageWriteStack` or `$messageReadStack`, which write and
read the stack trace's text.

An encoder knows an instance it has already written by a number the
instance holds (docs/design/concurrency.md, "How the encoder knows an
instance"). Which classes are in messages is not known when class
structs are laid out, so `specialization.zena` appends the field
(`messageNumberField`, an `i32` named `<message>`) to every root class
except `String` when the program has the `worker` standard library
(`WasmModule.classesHoldMessageNumbers`), and dead-field elimination
(`ir/deadfields.zena`) removes it where no encoder reads it. Code that
walks a class struct's fields by position has to skip it as it skips
`<vtable>`: a case class's `==` and `hashCode` do (`ir/equality.zena`).
Constructors need nothing: they give a field without a value its
default, which is 0, and any number is right for an instance that no
writer holds.

## Code Generation Pipeline Integration

The reachability pass is run in [module-generator.zena](../module-generator.zena):

```zena
let pass = new ReachabilityAnalysis(this.program, wasm, this.target);
pass.run();
```

After `pass.run()`, the `WasmModule` contains exactly the functions, struct layouts, and vtable allocations that are actually reached during execution, drastically reducing the Wasm module size.
