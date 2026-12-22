# Conditional Conformance

## Status

- **Status**: Implemented, for methods and accessors of generic classes
- **Date**: 2026-12-03

## Overview

Generic container types such as `Box<T>`, `Option<T>`, `Array<T>`, and `Range<T>` often satisfy an interface or expose extra methods only when their type arguments satisfy a constraint:

- `Box<T>` can implement `Stringable` when `T` is `Stringable`, `Equatable` when `T` is `Equatable`, and `Hashable` when `T` is `Hashable`.
- `Array<T>` can implement `Equatable` when `T` is `Equatable`.
- `BoundedRange<T>` can implement `Iterable<T>` when `T` is `Steppable`.

Implementing those interfaces unconditionally on the generic class fails when a method needs operations that `T` does not provide, or weakens the interface contract (making `Box<User>` satisfy `Stringable` by falling back to `<User>`).

Conditional conformance lets a generic class declare `when` blocks inside its body whose interfaces and members exist only on specializations whose type arguments satisfy the block's constraints.

## Syntax

A `when` block appears inside a generic class body:

```zena
export final class Box<T> {
  value: T;
  new(this.value);

  when (T extends Stringable) implements Stringable {
    [Stringable.toString](): String {
      return toString(this.value);
    }
  }

  when (T extends Equatable) implements Equatable {
    operator ==(other: Box<T>): boolean {
      return equals(this.value, other.value);
    }
  }

  when (T extends Hashable) implements Hashable {
    hashCode(): i32 {
      return hash(this.value);
    }
  }
}
```

A `when` block can list multiple constraints separated by commas, and can omit `implements` to declare conditional methods without an interface:

```zena
class Pair<A, B> {
  first: A;
  second: B;
  new(this.first, this.second);

  when (A extends Equatable, B extends Equatable) implements Equatable {
    operator ==(other: Pair<A, B>): boolean {
      return equals(this.first, other.first) && equals(this.second, other.second);
    }
  }

  when (A extends Stringable) {
    formatFirst(): String {
      return toString(this.first);
    }
  }
}
```

Grammar:

```ebnf
ConditionalBlock      ::= 'when' '(' ConditionalConstraint (',' ConditionalConstraint)* ','? ')'
                          ('implements' TypeAnnotation (',' TypeAnnotation)*)?
                          '{' ClassMember* '}'
ConditionalConstraint ::= Identifier 'extends' TypeAnnotation
```

`when` is a contextual keyword inside a class body. The parser enters a `ConditionalBlock` only when `when` is followed by `(`, an identifier, and `extends`. A method literally named `when(x: boolean)` has `:` or `)` after the identifier and parses as a normal method.

### Restrictions

- A `when` block is valid only on a generic class.
- Each constraint parameter must name one of the enclosing class's type parameters.
- A `when` block may contain instance methods (including symbol-keyed methods and operators) and instance accessors. Fields, constructors, `static` members, and nested `when` blocks are rejected: a generic class's Wasm GC struct layout and constructors stay uniform across all specializations.
- A member name declared in a `when` block cannot duplicate a member name declared in the class body or in another `when` block on the same class.

## Static semantics

### Primitives and `Stringable` as a constraint

Primitives (`i8`, `u8`, `i16`, `u16`, `i32`, `u32`, `i64`, `u64`, `f32`, `f64`, `boolean`) already satisfy `<T extends Equatable>` and `<T extends Hashable>` as type-parameter constraints (using `equals` and `hash`). They now satisfy `<T extends Stringable>` in the same way (using `toString`). Non-`Stringable` classes, records, tuples, and functions remain rejected.

### Type checking a `when` block

When checking a `when` block's body and its `implements` list:

1. Each constraint `P extends C` adds `C` to the active upper bounds of type parameter `P` for the duration of the block. The shared `TypeParameterType` object is not mutated; active bounds live in a scoped map on `CheckerContext`.
2. Method and accessor bodies inside the block see those refined bounds on `P`, so they may call methods of `C` on values of type `P`, pass `P` to generic functions requiring `C`, and call other conditional members on `this` whose constraints are implied by the active bounds.
3. Each interface in the block's `implements` list is checked for conformance against the class's unconditional members plus any conditional members whose constraints are satisfied under the active bounds. For example, inside `when (T extends Hashable) implements Hashable`, `Hashable` extends `Equatable`, so `operator ==` from `when (T extends Equatable)` satisfies `Hashable`'s inherited `Equatable` requirement.
4. Conditional members do not satisfy unconditional `implements` clauses on the class header.

### Instantiation and assignability

For a class instantiation `C<A1, ..., An>`, a `when` block's constraints hold when for every `P extends K` in the block, the argument `Ai` for `P` satisfies `K[P1 := A1, ..., Pn := An]` under the standard constraint check (assignability, `Hashable`/`Equatable` satisfaction, or `Stringable` satisfaction). Self-referential constraints such as `when (T extends Comparable<T>)` substitute all class type parameters before checking.

- **Interface assignability**: `C<A1, ..., An>` implements the union of its unconditional `implements` list and the `implements` lists of every `when` block whose constraints hold for `A1, ..., An` (and transitively for its superclass). Thus `Box<i32>` and `Box<Box<i32>>` are assignable to `Stringable`, while `Box<User>` and `Box<Box<User>>` are not.
- **Member lookup**: Accessing a conditional member on `C<A1, ..., An>` succeeds when the member's `when` constraints hold for `A1, ..., An` (or are implied by active bounds when `Ai` is a type parameter). Otherwise the checker reports that the member requires the unsatisfied constraint.
- **Operators and protocols**: `operator ==` on `C<A1, ..., An>` is used only when its `when` constraints hold; otherwise `==` falls back to reference equality. `for-in` iteration checks the effective interface list, so `BoundedRange<T>` is iterable only when its `when` constraint for `Iterable<T>` holds.
- **Recursion guard**: Evaluating nested conditional conformances (such as `Box<Box<i32>>` or recursive classes) tracks active `(class, block)` pairs to prevent infinite recursion on cyclic types.

### Tagged-template boxing to interfaces

In a tagged template expression, `boxForTemplateValue` checks whether `Box<P>` is assignable to the tag's value type. With `Box<T>` conditionally implementing `Stringable`, `Box<i32>` is assignable to `Stringable` (and to unions containing `Stringable` such as `zena:http`'s `TemplateValue`), while `Box<User>` is not. `BoxAdaptation` carries the optional target interface so reachability demands the `(Box<P>, targetInterface)` pack pair and lowering packs the constructed `Box<P>` into the interface fat pointer.

## Reachability and code generation

Zena monomorphizes generic classes per concrete type argument tuple, so each specialization knows statically which `when` blocks it satisfies:

1. **Concrete constraint evaluation**: Codegen evaluates a specialization's `ConditionalConformance` constraints directly on concrete types (assignability plus primitive `Equatable`/`Hashable`/`Stringable` satisfaction, with a cycle guard).
2. **Member specialization and vtables**: Reachability (`registerSpecializedClass`, `recordReachedClassMember`, `noteSpecialization`, class vtable layout) includes a conditional member on a specialization only when that specialization satisfies the member's `when` constraints. A conditional method that calls `T.step()` is never lowered for a specialization whose `T` has no `step()`.
3. **Class-interface vtables and runtime type tests**: `collectAllInterfaces` and `findImplementedWellKnownInterface` include a conditional interface on a specialization only when its `when` constraints hold. Consequently:
   - `let x: anyref = new Box(42); x is Stringable` evaluates to `true`.
   - `let y: anyref = new Box(user); y is Stringable` evaluates to `false`.
   - `toString(new Box(42))` calls `Box<i32>.[Stringable.toString]()` (`"42"`), while `toString(new Box(user))` uses the fallback (`"<Box>"`).
4. **Equality lowering**: `equality.zena` checks conditional member availability before calling a class's `operator ==`, so `new Box(1) == new Box(1)` compares by value while `new Box(u) == new Box(u)` compares by reference.

## Rollout

`packages/stdlib/zena/core/box.zena` is in the compiler's own closure and is compiled by `packages/cli/bootstrap/zena.wasm` during Stage A (`docs/design/bootstrapping.md`). Landing therefore takes two steps:

1. Land conditional conformance in the compiler, formatter, zenadoc, and language tests (together with interface-adapted `BoxAdaptation` and the `hostCoalesceArmAdaptation` fix), then re-baseline the bootstrap.
2. Make `Box<T>` immutable, add conditional `Stringable`, `Equatable`, and `Hashable` blocks to `Box<T>`, and update `dedent`, `dedentRaw`, and `zena:http`'s `html` to accept `Stringable`.
