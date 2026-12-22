# Generics Design

## Overview

Generics allow defining functions, classes, and interfaces that work over a
variety of types while maintaining type safety.

## Goals

1.  **Performance**: Zero-ovezenad abstractions. `List<i32>` should store raw
    `i32` values, not boxed objects.
2.  **Type Safety**: Compile-time checks for type correctness.
3.  **Simplicity**: Easy to understand syntax and semantics.

## Implementation Strategy: Monomorphization

There are several approaches to implementing generics. Understanding the
distinction between **Erasure**, **Reification**, and **Monomorphization** is
key to Zena's design.

### Terminology

1.  **Type Erasure (Java)**:
    - **Concept**: The compiler validates types, then removes ("erases") generic
      type information. At runtime, `List<String>` and `List<Integer>` are the
      same class (`List`), storing `Object`.
    - **Implication**: Primitives (like `int`) must be "boxed" into objects
      (`Integer`) to be stored. Casts are inserted automatically when retrieving
      values.
    - **Pros**: Shared code (smaller binary), backward compatibility.
    - **Cons**: Performance ovezenad (boxing/casting), no runtime type
      information for `T`.

2.  **Reification (C#)**:
    - **Concept**: Generic type information is preserved at runtime. `List<int>`
      and `List<String>` are distinct types.
    - **Implication**: You can check `instanceof T` or create `new T[]`.
    - **C# Implementation**:
      - **Value Types (`int`)**: Uses **Monomorphization**. The runtime
        generates specialized code for `List<int>`.
      - **Reference Types (`string`)**: Uses **Code Sharing**. `List<String>`
        and `List<object>` share the same machine code (since all references are
        pointers), but maintain distinct type metadata tables.

3.  **Monomorphization (C++, Rust, Zena)**:
    - **Concept**: The compiler generates a completely new copy of the function
      or class for _each_ concrete set of type arguments.
    - **Implication**: `Box<i32>` and `Box<f32>` are compiled as if the user
      manually wrote two different classes: `Box_i32` and `Box_f32`.
    - **Pros**: Maximum performance. Fields are typed precisely (e.g., `i32`
      field vs `(ref Object)`). No boxing, no casting.
    - **Cons**: "Code Bloat". Larger binary size because code is duplicated.

### Zena's Decision: Full Monomorphization

Given Zena's goal of targeting WASM-GC efficiently:

- **WASM Primitives**: `i32`, `f64`, etc., are not objects. They cannot be
  stored in a `(ref any)` field without allocation (boxing). To avoid this
  ovezenad, we **must** monomorphize value types.
- **Reference Types**: We have chosen to monomorphize reference types as well
  (e.g., `Box<Foo>` vs `Box<Bar>`).
  - _Why?_ In WASM-GC, fields are typed. A field of type `(ref Foo)` allows the
    engine to optimize access better than `(ref any)`. It also avoids the need
    for `ref.cast` instructions when reading fields, which improves runtime
    performance.
- **Result**: Zena generics are effectively **Reified** via Monomorphization.
  `Box<Foo>` is a distinct WASM struct type from `Box<Bar>`.

### Reference Types (Classes) Detail

For generic type arguments that are classes (reference types), we had two
choices:

1.  **Full Monomorphization (Selected)**: Generate a distinct struct for
    `Box<Foo>` and `Box<Bar>`.
    - _Pros_: Fields are strongly typed (`(ref Foo)` vs `(ref Bar)`). No runtime
      casts needed on access.
    - _Cons_: Increased binary size.
2.  **Code Sharing (Erasure)**: Generate a single `Box_Ref` where `T` is
    `anyref`.
    - _Pros_: Reduced binary size (like Java/C# for references).
    - _Cons_: Requires `ref.cast` (runtime check) when retrieving values.

**Decision**: Zena currently uses **Full Monomorphization** for all types,
including classes. This aligns with our performance goal by avoiding runtime
casts. Future optimizations could implement code sharing for references if
binary size becomes a concern.

## Syntax (TypeScript-like)

### Generic Classes

```zena
class Box<T> {
  value: T;
  new(v: T) {
    this.value = v;
  }
}

let b = new Box<i32>(10);
```

### Generic Functions

```zena
let identity = <T>(arg: T): T => arg;

let x = identity<i32>(10);
```

## Variance

Variance describes how subtyping between complex types relates to subtyping
between their components.

- **Covariance (`out T`)**: If `Cat` extends `Animal`, then `Producer<Cat>` is a
  `Producer<Animal>`. Safe for _reading_.
- **Contravariance (`in T`)**: If `Cat` extends `Animal`, then
  `Consumer<Animal>` is a `Consumer<Cat>`. Safe for _writing_.
- **Invariance**: No subtyping relationship. `List<Cat>` is not `List<Animal>`.
  Required for mutable data structures (read & write).

### Design Decision: Declaration-Site Variance (Interfaces Only)

Zena adopts **Declaration-Site Variance** using `in` and `out` modifiers, restricted to **Interfaces**.

1.  **Interfaces**: Can be covariant (`out T`) or contravariant (`in T`).
    - `interface Reader<out T> { get(): T; }`
    - `interface Writer<in T> { set(v: T); }`
2.  **Classes**: Always **Invariant**.
    - `class Box<T>` is never a subtype of `Box<U>` unless `T` equals `U`.
    - This simplifies the memory model (monomorphization) and avoids complex structural subtyping issues for fields.

### The "Split Interface" Pattern

To achieve flexibility (e.g., passing a `List<String>` to a function expecting a `List<Object>`), Zena encourages the **Split Interface** pattern. Instead of relying on complex use-site wildcards (like Java's `? extends T`), libraries should define separate read-only and mutable interfaces.

**Example:**

```zena
// 1. Covariant (Read-Only) Interface
interface List<out T> {
  get(index: i32): T;
  length(): i32;
}

// 2. Invariant (Mutable) Interface
// Extends the covariant interface.
interface MutableList<T> extends List<T> {
  set(index: i32, value: T): void;
  add(value: T): void;
}

// 3. Invariant Implementation
class ArrayList<T> implements MutableList<T> {
  // ... implementation ...
}
```

**Usage:**

```zena
func printItems(list: List<Object>) { ... }

let strings = new ArrayList<String>();
printItems(strings); // ✅ Allowed! ArrayList<String> -> List<String> -> List<Object>
```

### Implementation Details

- **Fat Pointers**: Casting `List<String>` to `List<Object>` is a runtime operation. It requires allocating a new Fat Pointer where the VTable reference is compatible, but the underlying instance pointer remains the same.
- **Validation**: The compiler must verify that `out T` is only used in return positions and `in T` is only used in argument positions within the interface.

## Compilation Process (Monomorphization)

1.  **Parsing**: Parse generic parameters `<T>` in AST.
2.  **Type Checking**:
    - When `new Box<i32>` is encountered, register a "request" for
      specialization `Box_i32`.
    - Check the body of `Box` substituting `T` with `i32`.
3.  **Codegen**:
    - Instead of generating code for `Box` directly, generate code for each
      requested specialization (`Box_i32`, `Box_string`, etc.).
    - Mangle names: `Box<i32>` -> `Box_i32`.

## Constraints

A type parameter can have a bound: `T extends SomeClass`,
`K extends Hashable`. The checker rejects a type argument that does not
satisfy it.

- **Row bounds** (implemented): [row-types.md](row-types.md) adds
  `R extends record` and `R extends tuple`, letting a type parameter range
  over record/tuple shapes and appear in type-level spreads
  (`{ id: string, ...R }`). Row-generic functions monomorphize per
  instantiated row, exactly like ordinary type arguments — the same
  compilation strategy this document specifies, applied to shapes.
- **Conditional members** (implemented): a `when (T extends X) { … }`
  block in a generic class holds members, and optionally an `implements`
  clause, that exist only when the type argument satisfies the bound.
  Design: [conditional-conformance.md](conditional-conformance.md).
- **Member-level `where` bounds** (proposed earlier, not built; #1843
  decides whether `when` blocks replace them): a method may constrain the
  _class's_ type parameter — `sortedBy(): Array<T> where T extends
Comparable` — making the member exist only for conforming
  instantiations, with the error at the call site. Zena's replacement
  for Rust-style conditional `impl`s, since extensions are non-ambient.
  Design and rationale: [Member-level `where` bounds](equality.md#member-level-where-bounds)
  in equality.md.

## Impact on Standard Library

With generics, we can implement `Map` properly:

```zena
class Map<K, V> {
  buckets: Array<Entry<K, V>>;
  // ...
}
```

The compiler will generate `Map_i32_String` when the user writes `new Map<i32,
String>()`.

## Future Considerations: Tunability & Hybrid Approaches

The tension between **Runtime Performance** (Monomorphization) and **Binary
Size** (Erasure/Code Sharing) is significant, especially for WASM where download
size matters.

### Precedence in Other Languages

1.  **Swift**: Uses a sophisticated hybrid model. It can specialize generics
    (monomorphize) when the type is known at compile time for maximum speed.
    However, it can also compile a single version of a function that uses
    "Witness Tables" (runtime dictionaries of function pointers) to handle any
    type. This allows Swift to avoid code bloat while still offering high
    performance where it counts.
2.  **Rust**: Defaults heavily to monomorphization (static dispatch). However,
    developers can opt-in to erasure/dynamic dispatch using `dyn Trait`. This
    gives the developer explicit control: `Box<T>` (monomorphized) vs `Box<dyn
Trait>` (erased/shared).
3.  **C#**: As mentioned, automatically switches strategies based on the type
    argument (Monomorphization for `int`, Code Sharing for `string`).

### Potential Options for Zena

To balance these priorities, Zena could adopt one of the following strategies in
the future:

1.  **Compiler Optimization Levels**:
    - `-Ospeed` (Default): Full monomorphization.
    - `-Osize`: Force code sharing for all reference types (erasure to
      `anyref`). Value types (`i32`) would likely still need monomorphization or
      boxing.
2.  **Heuristic Auto-Tuning**: The compiler could detect if a generic class is
    instantiated with many different reference types and choose to generate a
    shared version to save space, while specializing for heavily used hot-paths.
3.  **Explicit Syntax**: Allow the user to request erasure.
    - `class Box<shared T> { ... }`
    - Or at instantiation: `new Box<dyn Foo>()`.

For now, we prioritize **Performance** via full monomorphization, but we
acknowledge that **Binary Size** is a critical constraint that may force us to
adopt a hybrid model later.

The same hybrid applies to **row-bounded generics**: the existential record
form is the shared/erased lowering of a row-generic function (the getter
vtable plays the role of the runtime tag, with primitives staying unboxed),
and speed/size modes can mix per instantiation — see
[row-types.md](row-types.md) §7.4.

### Final Decision: Pure Monomorphization & Explicit Boxing

To ensure all memory allocations and boxing overheads are explicit, Zena has decided to pursue a **purely monomorphized generic architecture**:

1. **No Erasure Fallbacks**: Avoid any compiler-level type parameter erasure fallbacks (like resolving to `anyref` inside class method vtables).
2. **Explicit VTable Method Monomorphization**: Expand vtable structures dynamically based on reached specialized generic method instantiations rather than relying on erased base methods and trampoline boxing.
3. **No Implicit/Auto-Boxing** (done, 2026-07-30): the dynamically-typed `any` was removed in favour of a strictly reference-only `anyref`, which rejects primitives. Explicit `new Box<T>(x)` remains. See [primitive-boxing-semantic-types.md](primitive-boxing-semantic-types.md).
