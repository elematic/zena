# Zena Language Reference

This document describes the syntax and semantics of the Zena programming
language.

> **Note**: The [website quick reference](../packages/website/src/docs/quick-reference.md)
> may be more comprehensive and up-to-date. When updating this document, please
> also update the quick reference.

## 1. Introduction

Zena is a statically typed language targeting WebAssembly (WASM-GC). It features
a TypeScript-like syntax with strict static typing and no implicit coercion.

## 1.1 Comments

Zena supports two styles of comments:

### Single-Line Comments

Single-line comments begin with `//` and continue to the end of the line.

```zena
let x = 1; // This is a single-line comment
```

### Multi-Line Comments

Multi-line comments begin with `/*` and end with `*/`. They can span multiple
lines.

```zena
/* This is a
   multi-line comment */
let x = 1;

let y /* inline comment */ = 2;
```

Even though Zena doesn't have JSDoc-like tooling yet, JSDoc-style commentds
(`/** */`, and tags like `@return` and `@param`) are reccomended for public
APIs.

## 1.2 Identifiers

Identifiers name variables, functions, classes, interfaces, mixins, and other
entities.

- Must start with a letter (`a-z`, `A-Z`), underscore (`_`), or dollar sign
  (`$`).
- Subsequent characters can be letters, digits (`0-9`), underscores, or dollar
  signs.
- Identifiers are case-sensitive.

```zena
let _private = 1;
let $variable = 2;
let camelCase = 3;
```

## 1.3 Trailing Commas

Trailing commas are allowed in all comma-separated lists enclosed by a delimiter:

- Function parameter lists: `(a: i32, b: i32,)`
- Function call arguments: `foo(1, 2,)`
- Array literals: `[1, 2, 3,]`
- Record literals: `{x: 1, y: 2,}`
- Tuple literals: `(1, 2,)`
- Map literals: `{"a" => 1, "b" => 2,}`
- Import specifiers: `import {Foo, Bar,} from 'mod';`
- Type parameters: `class Pair<K, V,>`
- Type arguments: `new Pair<i32, i32,>()`
- Record types: `{a: i32, b: i32,}`
- Tuple types: `(i32, String,)`
- Function types: `(a: i32, b: i32,) => void`
- Destructuring patterns: `let {x, y,} = point;`
- Class/case class parameters: `class Point(x: f64, y: f64,)`
- Match patterns: `case Foo {a, b,}: ...`
- Decorator arguments: `@external('mod', 'fn',)`

## 2. Types

Zena is strongly typed. All expressions have a type determined at compile time.

### Soundness

Zena features a **sound type system**. This means that the type checker
guarantees that a program that compiles successfully will not exhibit type
errors at runtime. For example, if a variable is typed as `String`, it is
guaranteed to always hold a string value at runtime.

This soundness is enforced by the underlying WASM-GC architecture. Zena does not
support "unsafe" blocks or unchecked type assertions that could violate memory
safety.

### Primitive Types

- **`i32`**: 32-bit signed integer. This is the default type for integer
  literals. Operations like division and comparison use signed semantics.
- **`i64`**: 64-bit signed integer. Used for large numbers. Obtained from a
  contextual type (e.g., `let n: i64 = 100;`) or a cast (`100 as i64`).
- **`u32`**: 32-bit unsigned integer. Operations like division, modulo, and
  comparison use unsigned semantics. `i32` and `u32` cannot be mixed in
  operations without explicit casting using `as`.
- **`u64`**: 64-bit unsigned integer, with the same unsigned semantics.
- **`u8`, `u16`, `i8`, `i16`**: narrow integers, for describing exact storage
  widths — byte buffers, packed records, and WIT interop. They are storage
  types rather than arithmetic types: an operand promotes to its 32-bit
  counterpart (`u8`/`u16` to `u32`, `i8`/`i16` to `i32`) before any operation,
  so a narrow type never survives arithmetic and storing a result back needs
  an explicit `as`. See
  [arithmetic-conversions.md](design/arithmetic-conversions.md).
- **`f32`**: 32-bit floating-point number. Obtained from a contextual type
  (e.g., `let x: f32 = 1.5;`) or a cast (`1.5 as f32`).
- **`f64`**: 64-bit floating-point number. This is the default type for
  floating-point literals. See [Default literal
  types](design/types.md#default-literal-types) for why the integer default is
  32-bit while the float default is 64-bit. Arbitrary-precision signed integers
  are in `zena:bigint` (`BigInt`), and 128-bit IEEE 754 base-10 floating-point
  numbers are in `zena:decimal` (`Decimal`, `RoundingMode`, `DecimalContext`).
- **`boolean`**: Boolean value (`true` or `false`).
- **`v128`**: A 128-bit WebAssembly SIMD vector. It has no literal syntax and
  no operators of its own: the bits carry no interpretation — the same vector
  is four floats to one instruction and sixteen bytes to the next — so there
  is nothing for a bare `+` to mean. Its only cast is to and from a shaped
  view of itself. Otherwise it behaves like any other value, in locals,
  fields, arrays and returns.

  Arithmetic comes from the shaped vector types in `zena:simd` (`I32x4`,
  `F32x4` and siblings), which attach a lane width and lane type and define
  elementwise operators. They are [extension
  classes](#operators-on-extension-classes) over `v128` and are erased, so
  they cost nothing beyond the instructions they issue. See
  [simd.md](design/simd.md).

- **`String`**: UTF-8 string.
- **`anyref`**: The top type for all reference types. It can hold any object,
  array, String, function, or `null`. It cannot hold unboxed primitives (`i32`,
  `f32`, `boolean`).
- **`never`**: The bottom type. It represents a value that never occurs (e.g.,
  the result of `throw` or a function that never returns). `never` is a subtype
  of every type.
- **`ByteArray`**: A mutable packed array of bytes — a name for `array<u8>`,
  not a distinct type. Elements read as `u8` and the storage is one byte per
  element. Low-level, used mainly for strings and binary data;
  `FixedArray<u8>` is the same storage with the full sequence API.

### The `anyref` Type

`anyref` is the top type for references: any value with a heap
representation — class instances, strings, arrays, records, tuples,
functions, and `null` — can be assigned to it. Primitives (`i32`,
`f64`, `boolean`, …) cannot: there is no implicit boxing in Zena. To
put a primitive behind an `anyref`, box it explicitly with the
ordinary `Box<T>` class from `zena:core`.

- **Safety**: You cannot perform operations on an `anyref` value
  directly. Test it with `is` and cast it back with `as`.
- **No auto-boxing**: allocation never happens implicitly. `Box<T>`
  construction is visible in the source.
- **Immutable value wrapper**: `Box<T>.value` is immutable, and `Box<T>`
  conditionally implements `Stringable`, `Equatable`, and `Hashable` when
  `T` satisfies the corresponding bound.

```zena
import { Box } from 'zena:core';

let y: anyref = "hello";           // Reference type (String)
let x: anyref = new Box<i32>(42);  // Explicit box for a primitive
// let z: anyref = 42;             // Error: no implicit boxing

let s = y as String;               // Cast to String
let n = (x as Box<i32>).value;     // Unwrap the box explicitly
```

## 2.1 Enums

Enums allow you to define a set of named constants. Zena enums are nominal types
that wrap a union of literal values.

### Syntax

```zena
enum Color {
  Red,
  Green,
  Blue
}

enum Direction {
  Up = "UP",
  Down = "DOWN"
}
```

### Semantics

An enum declaration is conceptually equivalent to defining:

1.  A **Distinct Type** named `Color` (e.g. `distinct type Color = 0 | 1 | 2`).
2.  A **Global Constant** named `Color` containing the members as properties
    (e.g. `const Color = { Red: 0 as Color, ... }`).

```zena
let c: Color = Color.Red;
```

### Backing Types

Enums can be backed by integers (`i32`) or strings.

- **Integer Enums**: If no initializer is provided, values start at 0 and
  increment by 1.
  ```zena
  enum Status {
    Ok = 200,
    NotFound = 404
  }
  ```
- **String Enums**: Members are initialized with string literals.
  ```zena
  enum Direction {
    Up = "UP",
    Down = "DOWN"
  }
  ```

### Type Safety

Enums are **distinct types**, meaning they are not assignable to or from their
underlying primitive types without an explicit cast.

```zena
let c: Color = Color.Red;

// Error: Type 'i32' is not assignable to type 'Color'.
// let x: Color = 0;

// Error: Type 'Color' is not assignable to type 'i32'.
// let y: i32 = c;

// Explicit casting is allowed
let z: i32 = c as i32;
```

### Matching

An enum has a finite set of members, so a `match` over one has to name them
all:

```zena
// Error: Non-exhaustive match. Not all cases are covered.
let name = (c: Color): String => match (c) {
  case Color.Red: 'red'
  case Color.Green: 'green'
};
```

A wildcard covers the members the arms did not name, and an or-pattern covers
a member on each of its sides. A guarded case may not run, so it covers
nothing.

```zena
let warmth = (c: Color): String => match (c) {
  case Color.Red | Color.Green: 'warm'
  case _: 'cool'
};
```

### Type Inference

Local variable types are inferred from their initializer expression.

```zena
let x = 10; // Inferred as i32
let s = 'hello'; // Inferred as String
```

#### Contextual Typing for Numeric Literals

Numeric literals infer their type from context in **comparison** and
**arithmetic** expressions. This is not implicit coercion—the literal is
statically allocated with the correct type from the start.

```zena
let x = 100 as i64;
if (x > 0) { ... }      // 0 is inferred as i64
if (0 < x) { ... }      // Also works: 0 is inferred from x
let y = x + 50;         // 50 is inferred as i64
let z = 50 + x;         // Also works: 50 is inferred from x
```

The inference is **bidirectional**: whichever operand is a literal gets its type
from the non-literal operand. When both operands are literals, they default to
`i32` (or `f64` for decimals).

**Variable Declarations**: Contextual typing applies here too — an annotation
on a declaration supplies the literal's type:

```zena
let a: i64 = 1;         // OK: the literal is typed i64
let b: u8 = 255;        // OK
let c: u8 = 256;        // Error: Integer literal 256 is out of range for type 'u8'
```

A literal that cannot be represented in the type it takes is rejected,
whatever that type is. With no context an integer literal is an `i32`, so
`let big = 3000000000;` is an error; write `let big: i64 = 3000000000;`. For
`i32` and `i64`, a decimal literal must fit the signed range, while a hex
(`0x`), binary (`0b`), or octal (`0o`) literal may use every bit as a bit
pattern: `0xFFFFFFFF` is the `i32` -1.

```zena
let a = 2_147_483_647;   // OK
let b = 2_147_483_648;   // Error: Integer literal 2_147_483_648 is out of range for type 'i32'
let c = 0xFFFF_FFFF;     // OK: the i32 -1
let mask = 0b1111_0000;  // OK: 240
let perm = 0o755;        // OK: 493
let d: i64 = 5_000_000_000; // OK
```

Appending `n` (or `_n`) to any decimal, `0x`, `0b`, or `0o` integer literal
produces a `BigInt` (`zena:bigint`) of arbitrary magnitude with no import
required. Unsuffixed integer literals of any magnitude also adapt when the
expected type is `BigInt` (including nullable `BigInt?` and unions such as
`BigInt | String`), and in `BigInt` arithmetic, bitwise, relational, equality,
and `match` expressions:

```zena
let big = 100_000_000_000_000_000_000_000n; // BigInt (no import needed)
let hexBig = 0x1_0000_0000_0000_0000_0001_n; // BigInt
let count: BigInt = 0;                       // Unsuffixed literal adapts to BigInt
let next = count + 1;                        // 1 adapts to BigInt
```

A negated literal is measured as a whole, so `let low: i8 = -128;` and
`let min = -2147483648;` are accepted even though `128` and `2147483648` alone
would not fit.

A literal written directly under a cast to a primitive type is read at the
cast's width, so it is measured against that width: 64 bits for `i64` and
`u64`, 32 bits signed or unsigned for the narrower integers, and any value for
a float. `18446744073709551615 as u64` is accepted, and `-1 as u32` still
reinterprets the bits of -1.

**Overloaded calls**: contextual typing reaches overload resolution as well. A
literal argument first types on its own, and only if no signature matches that
way does it take its type from the parameter it faces:

```zena
let value: u32 = 100 as u32;
let half = div(value, 10);   // 10 is typed u32, selecting div(u32, u32)
let third = div(10, 3);      // all literals: still the i32 signature
```

A literal that could adapt to two signatures neither of which is more specific
is an ambiguity error; cast one argument to choose. See
[member-lookup.md §5.1](./design/member-lookup.md) for the full rule.

> Earlier versions of this document stated that contextual typing did _not_
> apply to annotated declarations and that `let a: i64 = 1;` was an error.
> That has never matched the compiler's behaviour; the rule above is what
> ships.

### Type Casting

Zena enforces strict type safety and does not support implicit type coercion.

Explicit type casts (e.g., using an `as` operator) are **checked casts**. This
means the validity of the cast is verified at runtime. If the value is not of
the target type, a runtime error (trap) is raised. This ensures that the type
system remains sound even when downcasting.

**Numeric Conversions**: Conversions between numeric types (e.g., `i32` to
`i64`, `f32` to `i32`) generally must be explicit. These casts compile to
specific WASM conversion instructions (e.g., `i64.extend_i32_s`,
`i32.trunc_f32_s`).

- `i32` <-> `i64` (Sign-extend / Wrap)
- `i32` <-> `f32` (Convert / Truncate)
- `i64` <-> `f64` (Convert / Truncate)
- `i32` <-> `u32` (Reinterpret bits - zero cost)
- `i32`/`u32` -> `u8`, `u16` (Truncate to the low bits, zero-extended)
- `i32`/`u32` -> `i8`, `i16` (Truncate to the low bits, sign-extended, so
  `200 as i8` is `-56`)

**Implicit Conversions**: in binary arithmetic and comparison, the narrower
operand widens to the wider one, as long as both operands share a signedness.

- anything + `f64` -> `f64`
- `i32` + `f32` -> `f32` (the `i32` is promoted to `f32`)
- `i32` + `i64` -> `i64` (any signed integer widens to `i64`)
- `f32` + `i64` -> `f64` (an `i64` does not fit an `f32`'s 24-bit significand)
- `u8`/`u16` promote to `u32` and `i8`/`i16` to `i32` before any operation, so
  a narrow type never survives arithmetic

Mixing signed and unsigned integer types is an error at every width: `i32 + u32`
does not compile, and neither does `u64 + i64`. Widening never loses a value;
narrowing is always an explicit `as`. The complete tables are in
[arithmetic-conversions.md](design/arithmetic-conversions.md).

**Contextual typing through a cast**: a cast to a reference type gives its
operand the target as a contextual type, so an empty array literal can take its
element type from the cast:

```zena
let names = [] as Array<String>;   // ImmutableArray<String>
```

A cast to a primitive type does not. There the cast is a conversion, and typing
the operand as the target would change what is being converted: `-1 as u32`
reinterprets the bits of an `i32`, and `-1` has to stay an `i32` for that to
mean anything.

However, if the source type and the target type are identical (e.g. casting a
value to its own type, or casting between a distinct type and its underlying
type), the cast is **elided** at runtime. In these cases, the cast serves purely
as a compile-time assertion and incurs no runtime overhead.

The compiler can optionally warn you about unnecessary casts (casting an expression
to a type it already has) when the `ZENA_WARN_UNNECESSARY_CASTS` environment
variable is set; `zena lint` reports them too (its `unnecessary-cast` rule).

```zena
distinct type ID = i32;
let id = 1 as ID; // Checked at compile time, elided at runtime
```

### Type Aliases

Type aliases create a new name for a type. They are defined using the `type`
keyword.

```zena
type ID = String;
type Point = {x: i32; y: i32};
type Callback = (result: String) => void;
```

Type aliases can be generic:

```zena
type Box<T> = {value: T};
type Result<T> = {success: boolean; data: T};
```

Generic type parameters can be constrained using the `extends` keyword:

```zena
class Base {}
class Derived extends Base {}

type Container<T extends Base> = {value: T};
let c: Container<Derived> = {value: new Derived()};
```

Type parameter constraints can reference other type parameters:

```zena
type Wrapper<T extends Box<V>, V> = {item: T; inner: V};
```

### Distinct Types

Distinct types create a new type that is structurally identical to an existing
type but treated as a unique type by the type checker. This is useful for
creating type-safe identifiers or units of measure.

```zena
distinct type Meters = i32;
distinct type Seconds = i32;

let m: Meters = 10 as Meters;
let s: Seconds = 20 as Seconds;

// let x = m + s; // Error: Type mismatch
```

Distinct types are erased at runtime, so they have no performance overhead.
Casting between a distinct type and its underlying type is a zero-cost
operation.

A distinct type can take type parameters, and its underlying type does not
have to use them. A parameter that is not used still makes two types
different, so it can record what a plain value stands for:

```zena
distinct type Id<T> = i32;

class User {}
class Order {}

let user = 7 as Id<User>;
// let order: Id<Order> = user; // Error: Type mismatch
```

Two types made from one distinct type with different arguments for such a
parameter are never assignable to each other, whether or not one argument is
a subclass of the other. For a parameter the underlying type does use,
`distinct type Wrapped<T> = T`, `Wrapped<Dog>` is assignable to
`Wrapped<Animal>` as `Dog` is to `Animal`.

### Opaque Types

An **opaque type** is a distinct type that cannot be forged. Anyone can write
`10 as Meters`, so a `distinct type` documents intent but does not enforce it.
An opaque type additionally restricts casts _to_ it to the file that declares
it, which makes the declaring file the only source of values.

```zena
// tokens.zena
export opaque type Token = i32;

// The only way to get a Token — the checks live here and cannot be bypassed.
export let mint = (raw: i32): Token => {
  if (raw <= 0) { throw new Error('token must be positive'); }
  return raw as Token;
};

export let value = (t: Token): i32 => t as i32;
```

```zena
// main.zena
import { Token, mint, value } from './tokens.zena';

let forged = 0 as Token; // Error: Cannot cast to opaque type 'Token'.
let real = mint(7);      // OK
let raw = real as i32;   // OK — see "Casting out", below
```

`opaque` implies `distinct`: an opaque type is not assignable to or from its
underlying type, and it is erased at runtime exactly like a distinct type, so
the guarantee costs nothing at runtime.

#### What counts as forging

The restriction is on casts that _manufacture_ a value, not on every mention of
the type in a cast target. A cast is allowed when the source and target types
already overlap — that is, when either is assignable to the other — because
such a cast cannot produce a value that did not already exist:

```zena
let t: Token = mint(1);
let same = t as Token;                       // OK — redundant, forges nothing

let unwrap = (t: Token?): Token =>
  t as Token;                                // OK — narrowing, not forging
```

Narrowing a nullable opaque value is ordinary code at every call site, so it
stays legal outside the declaring file.

Because distinct types are erased, `Array<i32>` and `Array<Token>` share a
representation, and a cast through a type argument forges just as effectively
as a direct one. Opacity is therefore checked at every position of the cast
target — element types, union members, record fields, function parameters and
return types, and type arguments:

```zena
let ints = [1, 2, 3];
let forged = ints as Array<Token>; // Error: Cannot cast to opaque type 'Token'.
```

Naming the type through another alias does not help, since an alias's target is
checked too:

```zena
distinct type Tokens = Array<Token>;
let forged = ints as Tokens; // Error: Cannot cast to opaque type 'Token'.
```

#### Casting out

Casting _out_ of an opaque type is allowed anywhere:

```zena
let raw: i32 = real as i32; // OK
```

The guarantee an opaque type provides is that every value of it came from the
declaring file, so that file's invariants hold. Reading the underlying value
does not violate that. If you also want to hide the representation, use a
`class` with private fields instead — that is a different tool for a different
job.

#### Casts through type parameters

A generic function's type parameter is not a loophole. Because generics are
monomorphized and distinct types are erased, `x as T` with `T = Token` would
compile to `i32 as Token` and then to nothing at all — checked neither at
compile time (the checker only ever sees `T`) nor at run time. So a cast to a
type parameter is only accepted when something already says the value could be
one:

```zena
let launder = <T>(x: i32): T => x as T;      // Error: 'T' is unconstrained
let identity = <T>(x: T): T => x as T;       // OK — redundant
let unwrap = <T>(x: T?): T => x as T;  // OK — narrowing
let pick = <T extends Animal>(a: Animal): T => a as T; // OK — downcast in bound
```

The same applies when a type parameter appears _inside_ the target, since
minting a container of them is no better than minting one:

```zena
let launderAll = <T>(xs: Array<i32>): Array<T> => xs as Array<T>; // Error
let relabel = <T>(xs: Array<T>): Iterable<T> => xs as Iterable<T>; // OK
```

The difference is whether the source already supplies the type arguments. The
second cast re-labels a container whose elements are already `T`, so it mints
nothing; the first would produce a `T` for every element.

Casting a `T` value _to_ a reference type is accepted for any `T`, like any
checked cast. When `T` is a primitive or `void`, no value can satisfy it,
because Zena never boxes a primitive implicitly, so the cast traps when it
runs. Code that only reaches the cast for reference types runs normally:

```zena
let describe = <T>(v: T): String => {
  if (v is Token) {
    let r = v as anyref;   // never runs when T is i32
    return 'a token';
  }
  return 'something else';
};

describe(7);               // 'something else'
let toRef = <T>(v: T): anyref => v as anyref;
toRef(7);                  // traps
```

### Refinement Types

A **refinement type** is a type together with a condition its values satisfy.
The condition is written in a `where` clause, with `self` standing for the
value:

```zena
let MAX_WIDTH = 64;

type Positive = i32 where (self > 0);
type Width = i32 where (self >= 1 && self <= MAX_WIDTH);
type NonEmpty = String where (self != '');
type Range = {lo: i32, hi: i32} where (self.lo <= self.hi);
type Ordered = (i32, i32) where (self[0] <= self[1]);
```

Refinement types are in progress. What is described here works today. Not
built yet: a class or an array as the type before `where`.

The type before `where` is a number, a boolean, a `String`, an enum, a record
type that names all its fields or a tuple that is not `inline`, or a distinct
type or a refinement type over one of those. A refinement type is declared at
the top level of a library and is erased at run time as a distinct type is.

Plain `where` refinements are structural constraints over their base type: a
`Positive` (`self > 0`) is assignable to `NonNegative` (`self >= 0`), and a
`PositiveEven` (`self > 0 && self % 2 == 0`) is assignable to both `Positive`
and `Even`. Add `distinct` or `opaque` to create a nominal domain barrier:

```zena
distinct type Port = i32 where (self > 0 && self < 65536);
opaque type SecretPort = i32 where (self > 0 && self < 65536);
```

A `distinct` or `opaque` refinement is not assignable to or from its base type
or other refinements. Casts to it check the `where` condition (and evaluate
literals at compile time), and casts out (`port as i32`) unwrap the barrier.
An `opaque` refinement can only be cast to or tested from its base type in the
library that declares it.

The condition is a boolean expression that changes nothing and reads nothing
that can change: it can read `self`, literals and immutable `let`s, and call
functions that do the same.

#### Using a value

A value of a refinement type is a value of the type before `where`. It is
assignable to that type, and operators, conditions, `for` loops, ranges,
patterns, template literals and members read it as that type:

```zena
function half(p: Positive): i32 {
  return p >> 1;
}

function shout(name: NonEmpty): String {
  return name + '!';
}
```

A value of a refinement type over a record or a tuple is read as the record
or the tuple: `range.lo`, `pair[0]`, `let {lo, hi} = range;`,
`let (first, second) = pair;` and `==`.

```zena
function width(range: Range): i32 {
  return range.hi - range.lo;
}
```

The result of an operator is the type before `where`, never the refinement:
`p - 1` is an `i32`, since it can be zero.

```zena
function double(p: Positive): Positive {
  return p * 2; // Error: 'i32' is not assignable to 'Positive'
}
```

An expression that selects one of its operands keeps the refinement when
every operand it can select has it: `if (c) p else q`, a `match`, `a ?? b`
and `a || b`. `a && b` gives the type before `where`. When one operand is a
`Positive` and another an `i32`, the expression is an `i32`, and so is a
function that returns one on each path: `Positive | i32` is `i32`. Similarly,
when a generic call mixes a structural refinement and its base type
(`equal(p, n)`), the type parameter is inferred as the base type (`i32`).

An unannotated `var` initialized from a structural refinement widens its
assignable type to the base type (`var n = p;` has assignable type `i32`, so
`n += 1` compiles), while flow narrowing tracks the initial refinement until a
non-refined value is stored. A `let` keeps the refinement type, an explicit
annotation (`var n: Positive = p;`) locks the assignable type, and a `distinct`
refinement (`var port = myPort;`) keeps its nominal type.

#### Casts and tests

Except for literals evaluated at compile time and values proved by the
specified flow rules below for structural `where` refinements, a plain value
of the base type is not assignable to a refinement type. A cast checks
the condition when the program runs, and a cast that fails throws a
`ContractError` whose message names the type and its condition:

```zena
function parsePort(n: i32): Positive {
  return n as Positive; // throws when n <= 0:
                        // Positive requires (self > 0) does not hold
}
```

`x is Positive` evaluates the condition and gives a boolean. Where the test
is true, `x` has the type `Positive`, as after a test for a class:

```zena
function halfOrZero(n: i32): i32 {
  if (n is Positive) {
    return half(n);
  }
  return 0;
}
```

A `match` arm that names a refinement type is the same test. The arm is taken
where the condition holds, the matched variable has the type in the arm, and
`as` binds the value with the type. The pattern can also be inside a tuple or
record pattern:

```zena
function halfOrZero(n: i32): i32 {
  return match (n) {
    case Positive: half(n)
    case _: 0
  };
}

function halfPort(server: {name: String, port: i32}): i32 {
  return match (server) {
    case {port: Positive as port}: half(port)
    case _: 0
  };
}
```

Such an arm does not cover the type it tests: a `match` over an `i32` needs an
arm for the values that fail the condition. Only when the matched value
already has the refinement type does the arm always pass, and an arm after it
is then unreachable. A `let` condition has no such test, since a name in one
binds a variable: write `if (n is Positive)`.

The value cast or tested has the type before `where`. With a refinement of a
refinement, `type Even = Positive where (self % 2 == 0)`, a cast of an `i32`
to `Even` checks the condition of `Positive` and then the condition of
`Even`, and a cast of a `Positive` checks the condition of `Even` alone. A
value of any other type is cast to the type before `where` first:
`(wide as i32) as Positive`.

That holds for a record with more fields too. A record type is closed, so a
cast to a record type with fewer fields makes a new record, and the condition
is checked on that one:

```zena
function rangeOf(tagged: {lo: i32, hi: i32, tag: i32}): Range {
  return (tagged as {lo: i32, hi: i32}) as Range;
  // `tagged as Range` is an error: Cast the value to '{ hi: i32, lo: i32 }' first.
}
```

A record or tuple literal is not checked at compile time. `{lo: 0, hi: 1}` is
a `Range` after a cast, `{lo: 0, hi: 1} as Range`, and so is a copy with a
field replaced, `{...range, hi: 9} as Range`.

A `where` condition cannot itself cast to a refinement type or test for one.

Nothing checks the condition again where a narrowed value is read, so a test
narrows only what cannot have changed since:

- a `let` or a parameter, in the function with the test and in the closures
  written where the test holds;
- a `var`, until it is assigned, in the function that declares it;
- a field declared without `var`, read through one of those
  (`reading.size`), under the same rule as the variable it is read through.

A `var` is not narrowed to a refinement type inside a closure, when a closure
assigns it, or when it is declared at the top level of a library, in this
library or in the one it is imported from. Copy it to a `let` and test the
`let`.

#### Literals

A number, string or boolean literal written where a refinement type is
expected needs no cast: as a variable's value, an argument, a returned value,
a field of a record, an element of an array, or the index of a collection
whose key is a refinement type. Its condition is evaluated at compile time:

```zena
let p: Positive = 5;       // OK
let w: Width = 64;         // OK: reads MAX_WIDTH
half(10);                  // OK
names[80] = 'http';        // OK, with names: HashMap<Positive, String>
let z: Positive = 0;       // Error: 0 is not of type 'Positive':
                           //        Positive requires (self > 0).
```

The compiler evaluates `self`, integer, string and boolean literals, a
top-level `let` whose initializer is a literal and which has no type
annotation, `!`, unary `-`, `&&`, `||`, the comparisons, `==`, `!=`, `+`,
`-`, `*` and `%`. A condition with anything else (a call, a member access, a
floating-point number, `/`, arithmetic that would overflow) cannot be
evaluated, and a literal for such a type is an error:

```zena
type Even = i32 where (isEven(self));

let e: Even = 2; // Error: Cannot tell at compile time whether 2 is of type
                 // 'Even': a 'where' condition with a call is not
                 // evaluated for a literal.
```

A literal that is cast is evaluated the same way where it can be: `5 as
Positive` has no check when the program runs, and `0 as Positive` is an error.
Where the condition cannot be evaluated, as in `2 as Even` here, the cast
checks it when the program runs.

#### Specified flow rules

For a structural `where` refinement type (declared without `distinct` or
`opaque`), the type checker accepts a plain value of the base type with no
cast and no run-time check when a small, fixed set of local flow rules proves
the `where` condition at that point:

```zena
type NonNegative = i32 where (self >= 0);
type AbsPath = String where (self.startsWith('/'));

function firstPositive(x: i32): Positive {
  if (x <= 0) {
    return 1;
  }
  return x; // OK: early exit proved x > 0
}

function normalize(name: String): AbsPath {
  if (name.startsWith('/')) {
    return name; // OK: pure call proved name.startsWith('/')
  }
  return '/' + name; // OK: prefix summary proved startsWith('/')
}
```

The flow rules gather facts from these sources:

- **Guards and branches.** `if`, `while`, `for`, `match` guards, `if`
  expressions, `&&`, `||`, and early exits (`return`, `throw`, `break`,
  `continue`), including De Morgan negation on false paths. For
  floating-point values, negating `<`, `<=`, `>`, or `>=` does not produce
  the opposite inequality because `NaN` fails both sides.
- **Contracts and invariants.** Unmarked and `spec` `requires`, `assert`, and
  loop `invariant` clauses (`debug` clauses do not supply flow facts), plus
  declared class invariants on `this` at method and accessor entry until a
  watched `#` field changes.
- **Typed bindings and lengths.** A binding or member of a refinement type
  contributes its `where` conjuncts. Array `.length`, `String.utf8.length`,
  and `String.utf16.length` are known to be `>= 0`. Completing an array index
  `arr[i]` establishes `0 <= i <= i32.MAX - 1`.
- **Unannotated `var` bindings.** `var n = 0;` or `var n = xs.length;` keeps
  its initial fact (and updates it on `=` or `+=`/`-=`) until a write breaks
  it.
- **Constant-bounded integer arithmetic.** `+`, `-`, `*`, unary `-`, `&`,
  `+=`, and `-=` propagate constant intervals when wraparound is ruled out.
  For example, after `this.#buffer[this.#length] = v;` (or
  `if (this.#length < cap)`), `this.#length <= i32.MAX - 1`, so
  `this.#length += 1` is proved `>= 1` without wrapping. Without an upper
  bound, `x + 1` on a `NonNegative` `i32` is rejected because `i32.MAX + 1`
  wraps to `i32.MIN`.
- **Counted loops.** A `for (var i = 0; i < n; i += 1)`, matching `while`
  loop, or `for (let i in 0..n)` proves `i >= 0` inside the body when the
  upper bound rules out step wraparound.
- **Pure-call congruence.** A tested pure boolean call such as
  `p.startsWith('/')`, `!s.isEmpty`, or `isValid(x)` proves a matching
  conjunct in `where` while its receiver and arguments remain unchanged.
- **String concatenation and templates.** String literals, `+`, and template
  literals track known prefixes, suffixes, and minimum UTF-8 and UTF-16
  lengths (`'/usr/' + name` starts with `'/'` and has `utf8.length >= 5`).

Facts follow the same stability rules as `is` narrowing: facts about a `var`
are cleared on reassignment, inside a closure, when a closure assigns the
`var`, or for a module-level `var`. Facts about a mutable `this.#field` are
cleared when the field is written or when a non-`readonly` call runs. A
`distinct` or `opaque` refinement always requires an explicit cast or `is`
test.

#### Exports and external functions

The host of a program, such as the JavaScript that calls its exports, sees
the type before `where` and is held to no condition. So by default a build
fails when a refinement type is in a signature the host sees: a parameter or
the result of an exported function of the library the build starts from, the
type of an exported variable there, or a parameter or the result of an
`@external` function.

```zena
export function half(n: Positive): i32 { // Error in `zena build`
  return n >> 1;
}

export function half(n: i32): i32 {      // OK: the cast checks what the
  return (n as Positive) >> 1;           // host passed
}
```

A library that programs import can export a function that takes a
`Positive`: the rule is about the library a build starts from.
`--host-refinements` on `zena build` and `zena run` chooses what a build does
instead:

- `check` builds the first `half`, and the program checks each value the host
  hands it: an argument of an exported function, a value written to an
  exported variable or accessor, the result of an `@external` function.
  `half(-4)` from the host throws as the cast would. The check of an argument
  is at the entry of the function, so the program's own calls of `half` run
  it too. The type has to be the refinement type itself: a
  `FixedArray<Positive>` or a function type that names `Positive` in such a
  signature is still an error.
- `trust` builds the program as written, which then relies on the host for
  the condition.

### Function Types

Function types describe the signature of a function. They are written using
arrow syntax with **named parameters**. Parameter names are required to
disambiguate function types from tuple types (since both use parentheses).

```zena
type BinaryOp = (a: i32, b: i32) => i32;
type Callback = () => void;

let add: BinaryOp = (a, b) => a + b;
```

Note: `(i32, i32)` is always a **tuple type**, never a function type.
Use `(a: i32, b: i32) => i32` for function types.

### Union Types

Union types describe a value that can be one of several types. They are written
using the `|` operator.

```zena
let x: String | null = null;
x = 'hello';
```

The order the members are written in is not part of the type:
`Start | Stop` and `Stop | Start` are one type. That holds for a type
argument too, so a `Box<Start | Stop>` is a `Box<Stop | Start>`, and for
a union of tuples: `(0, i32) | (1, String)` is `(1, String) | (0, i32)`.

#### Nullable Shorthand

A trailing `?` is shorthand for a union with `null`: `String?` is exactly
`String | null`, and it is the preferred spelling for a nullable type.

```zena
let x: String? = null;
x = 'hello';
```

`?` binds tighter than `|` and tighter than a function type's arrow, so
`A | B?` is `A | (B | null)` and `() => i32?` is a function returning
`i32 | null`. Parenthesize for the other reading: `(A | B)?`, `(() => i32)?`.

#### Constraints

Union types in Zena are restricted to **Reference Types**. You cannot create a
union containing a value primitive (`i32`, `f32`, `boolean`).

- **Valid**: `String?`, `MyClass | MyInterface`, `array<i32> | null`. -
  **Invalid**: `i32?`, `boolean | String`.

An enum or a `distinct type` has the runtime representation of the type it
wraps, so the same rule applies: for `enum Level { Low, High }` or
`distinct type Meters = i32`, `Level?` and `Meters?` are invalid just as `i32?`
is, whereas a string-backed enum (`enum Mode { A = 'a', B = 'b' }`) is carried
as a `String` and `Mode?` is valid.

An extension class has the representation of its `on` type. For
`extension class Meters on i32`, `Meters?` is invalid. For
`extension class Path on String`, `Path?` is valid.

This restriction exists because value primitives in WASM have a different memory
representation (stack/value) than reference types (heap/pointer). Mixing them in
a single variable would require implicit boxing or a tagged union
representation, which Zena avoids for performance and simplicity.

To use a primitive in a union (e.g., for a nullable integer), you must wrap it
in a `Box<T>`.

```zena
import {Box} from 'zena';

let maybeNumber: Box<i32>? = new Box(42);
```

A type parameter may be bound to a primitive unless it is constrained to
references, so such a parameter may be in a union only alone: `T | null`,
`T?`, `T | String` and `T | U` are errors where they are written (or
inferred, as `if (c) x else null` with `x: T`). Constrain the parameter
(`T extends anyref`), or keep a slot that may be empty as `WithDefault<T>`
(see `Box` and `WithDefault` in `zena:core`). An optional chain defaulted
right away is not a union value, so `o?.value ?? d` is legal for any `T`.

**Note**: This is distinct from the "Indistinguishable Types" limitation (see
[Distinguishable Types & Erasure](#distinguishable-types--erasure)). Primitives
_are_ distinguishable from references, but they are incompatible in storage
layout.

#### Type Narrowing

Zena supports **control-flow-based type narrowing** for union types. When you
check whether a variable is or isn't `null`, or use the `is` operator, the type
system automatically narrows the variable's type within the respective branches.

##### Null Checks

```zena
class Node {
  value: i32;
  next: Node?;

  new(this.value);
}

let process = (node: Node?): void => {
  if (node !== null) {
    // Inside this block, `node` is narrowed to `Node`
    let v = node.value;  // OK: `node` is known to be non-null
    let next = node.next;
  } else {
    // Inside this block, `node` is narrowed to `null`
    // node.value would be an error here
  }
  // After the if, `node` is back to `Node?`
};
```

**Supported null-check patterns:**

- `x !== null` / `x != null`: Narrows `x` to non-null in the true branch, to
  `null` in the else branch.
- `null !== x` / `null != x`: Same as above.
- `x === null` / `x == null`: Narrows `x` to `null` in the true branch, to
  non-null in the else branch.
- `null === x` / `null == x`: Same as above.

##### Type Checks with `is`

The `is` operator narrows the type to the checked type in the true branch, and
removes that type in the else branch (for unions):

```zena
class Cat {
  meow(): String { return "meow"; }
}

class Dog {
  bark(): String { return "woof"; }
}

let speak = (pet: Cat | Dog): String => {
  if (pet is Cat) {
    // pet is narrowed to Cat
    return pet.meow();
  } else {
    // pet is narrowed to Dog (Cat removed from union)
    return pet.bark();
  }
};
```

Type narrowing is scoped to the block where the narrowing applies. Once you exit
the block, the original type is restored.

`x is I` for an interface `I` asks whether the class of `x` implements `I`,
whatever `x` is held as: an `anyref`, a class, another interface, or a
union. `x as I` converts on the same terms, and traps when the class does
not implement `I`. A `case I` arm in a `match` is the same test. Values
with no class — strings, arrays, records, closures, `null` — are never
`is I`.

```zena
interface Shape {
  area(): i32;
}

class Square implements Shape {
  side: i32;
  new(this.side);
  area(): i32 { return this.side * this.side; }
}

let x: anyref = new Square(3);
x is Shape;             // true
(x as Shape).area();    // 9
if (x is Shape) {
  x.area();             // x is narrowed to Shape
}
```

The test reads a table the compiler attaches to each class that implements
an interface some test names, so its cost does not depend on how many
classes implement the interface. The table exists only in programs that
test an interface; see `docs/design/interface-type-tests.md`.

##### Verified Type Guards

A `boolean`-returning function or method can act as a type guard through its
`ensures` or `spec ensures` postconditions. Because the compiler checks unmarked
`ensures` clauses at run time and the static verifier proves `spec ensures`
clauses, the type checker trusts the postcondition at call sites in `if`,
`while`, `for`, `&&`, `||`, `!`, and `match` guards.

```zena
import { AbsolutePath, AbsolutePathString, isAbsolute } from 'zena:path';

export readonly function isAbsolute(path: String): boolean
  spec ensures (result == (path is AbsolutePathString))
{
  return path.startsWith('/');
}

function open(path: String): AbsolutePath | null {
  if (isAbsolute(path)) {
    // path is narrowed to AbsolutePathString (`/${String}`)
    return AbsolutePath.fromAbsolute(path);
  }
  return null;
}
```

Postconditions support three guard forms:

- **One-way type guard** (`!result || (param is T)` or `(param is T) || !result`):
  narrows `param`'s argument to `T` on the true branch and leaves the false
  branch unchanged. The inverse form (`result || (param is T)`) narrows on the
  false branch only.
- **Bidirectional type guard** (`result == (param is T)`, `(param is T) == result`,
  or `result != (param is T)` with branches swapped): narrows `param`'s argument
  to `T` on the true branch and subtracts `T` from union types on the false
  branch, matching `is`.
- **Predicate-fact guard** (`!result || P(param)` or `result == P(param)` where
  `P` is a boolean expression over parameters or `this`, such as `n > 0` or
  `!this.text.isEmpty`): substitutes the caller's arguments for the parameters
  and records `P` as a flow fact on the true branch (and negated on the false
  branch for `==`), so structural `where` refinements accept the value without
  an `as` cast.

```zena
type Positive = i32 where (self > 0);

function isPositive(n: i32): boolean
  spec ensures (result == (n > 0))
{
  return n > 0;
}

function clamp(n: i32): Positive {
  if (isPositive(n)) {
    return n;
  }
  return 1;
}
```

A method postcondition can name `this` or an immutable field of `this`
(`ensures (result == (this is SubClass))`, `ensures (result == !this.text.isEmpty)`),
and a library exporting an `opaque` or `distinct` type can expose a guard
function (`ensures (result == (s is Token))`) so callers narrow into the type
without duplicating its predicate.

`debug ensures` clauses never narrow callers, because release builds omit
`debug` checks without proving them. Narrowing from guard calls follows the
same mutability rules as `is`: local `let` bindings, parameters, unmodified
local `var`s without assigning closures, and immutable member paths narrow,
while mutable fields, module-level `var`s, and closure-captured `var`s do not.

##### Field and Element Narrowing

Type narrowing also works for member expressions when the path is **immutable**:

- **Immutable class fields** (declared with `let`): Safe to narrow because the
  field cannot be modified between the check and use.
- **Record fields**: Always safe to narrow because records are immutable.
- **Tuple elements**: Always safe to narrow because tuples are immutable.

```zena
// Class with immutable field
class Wrapper {
  let inner: Container?;
  new() : inner = null { }
}

let process = (w: Wrapper): i32 => {
  if (w.inner !== null) {
    return w.inner.value;  // w.inner narrowed to Container
  }
  return 0;
};

// Record field
let processRecord = (r: {inner: Container?}): i32 => {
  if (r.inner !== null) {
    return r.inner.value;  // r.inner narrowed to Container
  }
  return 0;
};

// Tuple element
let processTuple = (t: (Container?, i32)): i32 => {
  if (t[0] !== null) {
    return t[0].value;  // t[0] narrowed to Container
  }
  return 0;
};
```

**Mutable fields** (declared with `var`) cannot be narrowed because another
reference could modify the field between the null check and use:

```zena
class MutableWrapper {
  var inner: Container?;  // Mutable field
  new() { this.inner = null; }
}

let process = (w: MutableWrapper): i32 => {
  if (w.inner !== null) {
    // ❌ Error: Cannot narrow mutable field
    // Another reference could set w.inner = null here
    return w.inner.value;
  }
  return 0;
};
```

### Literal Types

Zena supports **literal types** for strings, numbers, and booleans. A literal
type represents a single, specific value rather than a general type. Literal
types are especially useful in union types to create enumerations of specific
values.

```zena
// String literal types
type Mode = 'replace' | 'append' | 'insert';
let mode: Mode = 'replace';

// Number literal types
type Level = 1 | 2 | 3;
let level: Level = 2;

// Boolean literal types
let t: true = true;    // Type is exactly `true`
let f: false = false;  // Type is exactly `false`
type Flag = true | false;  // Equivalent to boolean
```

Literal types are checked at compile time and allow precise type constraints:

```zena
let setMode = (mode: 'read' | 'write') => {
  // mode is guaranteed to be exactly 'read' or 'write'
};

setMode('read');    // OK
setMode('append');  // Error: Type '"append"' is not assignable to type '"read" | "write"'
```

#### Type Inference and Widening

The type of a literal expression depends on whether the binding is mutable:

- **Immutable bindings (`let`)**: Literal types are preserved.
- **Mutable bindings (`var`)**: Literal types are widened to their base types.

```zena
let x = true;   // x has type `true` (literal type)
var y = true;   // y has type `boolean` (widened)

x = false;      // Error: Cannot assign `false` to `true`
y = false;      // OK: `boolean` allows both values
```

This behavior is intentional: mutable variables need a wider type to allow
reassignment. If you want a mutable variable with a literal type, use an
explicit type annotation:

```zena
var z: true = true;  // z has type `true`, but this limits assignments
z = false;           // Error: Cannot assign `false` to `true`
```

#### Boolean Literal Types in Generic Functions

When a generic function receives arguments with different boolean literal types,
the type parameter is widened to `boolean`:

```zena
@intrinsic('eq')
declare function equals<T>(a: T, b: T): boolean;

equals(true, true);   // T = true
equals(true, false);  // T = boolean (widened from conflicting true and false)
```

**Key points:**

- Literal types are **singleton types** - they represent exactly one value.
- Unlike regular primitive types, literal types **can be used in unions**
  because they are distinguishable at runtime.
- A literal value is assignable to its literal type and to the corresponding
  base type (e.g., `'hello'` is assignable to both `'hello'` and `String`).
- `let` preserves literal types; `var` widens them to base types (unless
  explicitly annotated).
- Literal types enable precise API contracts and exhaustive pattern matching.

### Template Literal Types

A **template literal type** describes a set of `String` values by alternating
fixed text with typed `${...}` holes. Values of a template literal type erase to
`String` at runtime with no wrapper allocation and share generic specializations
with `String`.

```zena
type AbsolutePath = `/${String}`;
type ZenaFile = `/${String}.zena`;
type HttpMethod = 'GET' | 'POST' | 'PUT' | 'DELETE';
type Route = `${HttpMethod} /${String}`;
type Version = `v${u32}.${u32}`;
```

- **Interpolable holes**: `String`, string literal types, template literal
  types, integer types (`i8`..`i64`, `u8`..`u64`) and integer literal types,
  `boolean` / `true` / `false`, `null`, string-backed and integer-backed enums,
  structural `where` refinements over interpolable types, unions of interpolable
  types (distributed up to 256 members), and type parameters constrained to an
  interpolable type. Floating-point types, `BigInt`, classes, interfaces,
  records, tuples, arrays, functions, `void`, `anyref`, `v128`, non-enum
  `distinct`/`opaque` types, and unconstrained type parameters are rejected in
  holes.
- **Canonical normalization**: A template with no holes (`` `hello` ``)
  normalizes to the string literal type `'hello'`. A `never` hole collapses the
  type to `never`. Bare `` `${String}` `` collapses to `String`, nested
  templates flatten, adjacent literals merge, and adjacent plain `String` holes
  merge.
- **Expression synthesis and widening**: Untagged template literal expressions
  and string `+` concatenation (when either operand is a string literal, string
  literal type, or template literal type) synthesize template literal types.
  `let` bindings keep the synthesized type; unannotated `var` bindings widen
  their assignable type to `String` while tracking the initial template type
  until reassignment. Array literals and unconstrained generic type parameters
  widen anonymous template literal types to `String` unless a contextual type,
  type-parameter constraint, or `distinct`/`opaque` barrier preserves them.
- **Runtime checks (`is`, `as`, `match`)**: Every template literal type and
  string-pattern union is checkable at runtime via exact existential matching.
  `x is T` tests `String`, `String?`, `anyref`, and reference unions. `x as T`
  requires a `String` subtype and throws `ContractError` on failure; string
  literals in `as` are checked at compile time. `match` supports
  ``case `/${String}`:`` and ``case `/${String}` as path:`` patterns.
- **Narrowing and composition**: `s.startsWith('p')`, `s.endsWith('q')`,
  `s.contains('m')`, `s == 'lit'`, `s != 'lit'`, `!s.isEmpty`, and
  `s.utf8.length >= N` narrow strings into template literal types, accounting
  for prefix/suffix overlap (for example, `s.startsWith('/') && s.endsWith('/')`
  narrows to ``'/' | `/${String}/` ``). Template literal types compose with
  `where`, `distinct`, and `opaque`, follow `--host-refinements` at host
  boundaries, and supply length (`utf8.length`, `utf16.length`,
  `codePoints.count()`, `graphemes.count() >= 1`), `!isEmpty`, and
  prefix/suffix/substring facts to value analysis and the static verifier.

## 3. Variables

Variables are declared using `let` or `var`.

- **`let`**: Declares a block-scoped immutable binding.
- **`var`**: Declares a block-scoped mutable binding.

> **Note for TypeScript/JavaScript developers**: Zena does not have the `const`
> keyword. Use `let` for immutable bindings. Keywords in Zena are case-sensitive
> and must be lowercase.

### Syntax

```zena
let name = expression;
var name = expression;
var maybeName: Type?; // Mutable nullable variable; defaults to null
```

A `let` binding and any non-nullable `var` binding must be initialized when
declared. A `var` binding with a nullable type annotation (`T?` or `T | null`)
may omit `= expression` and defaults to `null`.

### Scoping

Variables declared with `let` and `var` are block-scoped. Redeclaring a variable
in the same scope is a compile-time error.

### Compile-Time Known Values

Variables declared with `let` and initialized with a literal value are
considered **compile-time known**. This enables features that require
statically-known values, such as tuple indexing:

```zena
let t = (1, "hello", true);

let idx = 0;          // let with literal initializer
let first = t[idx];   // ✅ OK - idx is compile-time known

var i = 0;
let x = t[i];         // ❌ Error - var is not compile-time known
```

This distinction also applies to type narrowing: `let` indices allow narrowing
to be tracked through tuple element access.

### Library-Level Variables and Lazy Initialization

Library-level `let` and `var` initializers evaluate **lazily on first read**, not
when the module starts:

- A library variable whose value is never read is never initialized and is
  dropped from the compiled WebAssembly module.
- A non-constant `let` initializer runs once on the first read and caches its
  result.
- A non-constant `var` written before its first read skips its initializer. A
  compound assignment (`+=`, etc.) reads first, so it runs the initializer
  before updating the variable.
- Constant initializers (numeric, boolean, `null`, and fieldless zero-argument
  `new C()` singletons) compile directly to WebAssembly constant globals with no
  runtime check.
- Destructured library declarations (`let (a, b) = makePair();`) run their
  initializer once on the first read of any of their bindings.

Class `static` fields follow the same lazy-by-default rule.

### `local` Variables

A library-level variable can be declared `local`, and so can a `static`
field:

```zena
local var requests = 0;
export local let seen = new HashMap<String, i32>();

class Registry {
  static local var count: i32 = 0;
}
```

A program that starts workers runs as several instances, the first one
and one for each worker, and every instance has its own copy of every
library variable and `static` field. `local` says that the declaration
is meant to be used that way: code that runs in a worker reads and
assigns the worker's copy. A task queue that each instance fills for
itself is `local`, and so is a cache that each worker keeps.

The word changes nothing about how the variable is compiled. One rule
reads it: code that runs in a worker may not read or assign a library
variable or a `static` field whose value can change, unless the
declaration is `local`. A value can change when the declaration is a
`var`, and when it is a `let` whose value has something assignable in
it, such as a `HashMap` or an object with a `var` field. A `let` of a
number, a `String` or a record of them is a constant, and any code may
read it, with one exception. A `let` is initialized in each instance,
when the instance first reads it. So a `let` whose initializer calls a
host function, itself or in a function it calls, has a value of its
own in each instance, and code that runs in a worker may read it only
when it is `local`:

```zena
let started = now(); // the time at which each instance first read it

// error: 'elapsed' crosses to another instance, and it reads
// 'started', whose initializer calls 'now', which is a host function.
// Each instance has its own 'started'. Declare it 'local let' if that
// is meant.
await pool.run(elapsed);
```

An initializer that calls no host function is a constant whatever else
it does: `let shout = 'abc'.toUpperCase()` is the same string in every
instance. Creating an `Error` does not count as a host call, so an
initializer that can throw is a constant too, and neither does a host
function whose result depends on its arguments alone, such as the
string operations of a JavaScript host. A `let` initialized from a
`local` variable (`let first = requests`) is not reported, though each
instance reads its own `requests`.

```zena
var hashed = 0;

function hashFile(path: String): i32 {
  hashed += 1;
  return path.utf8.length;
}

// error: 'hashFile' crosses to another instance, and it assigns the
// module variable 'hashed'. Each instance has its own 'hashed'.
// Declare it 'local var' if that is meant.
let sizes = await pool.map(paths, hashFile);
```

Each worker would add to its own `hashed`, and the `hashed` of the
instance that called `map` would stay 0. With `local var hashed` the
program compiles, and the declaration says that each instance counts
for itself.

The rule covers a function that is sent to a worker and everything the
function leads to: the functions it calls, the closures it creates,
the methods of the classes that a worker can have an object of, and
the initializers of the variables it reads. The rule is checked in
two places: where a closure or a function's name gets a `sendable`
function type ([Sendable Function Types](#sendable-function-types)),
such as the argument of `pool.run`, and where a function's name is
written for a `FunctionId<F>` parameter, such as the one of `spawn`.
The error is reported there and names the calls that lead to the
variable (`docs/design/sendable-functions.md`).

`local` goes after `export` and `static`, before `let` or `var`. It is
an error on a variable inside a function and on a field that is not
`static`. It is a contextual keyword and stays available as an
identifier.

### Library-Level Accessors

A library can declare top-level getters and setters using the same block syntax
as class accessors:

```zena
var rawCount = 0;

export count: i32 {
  get {
    return rawCount;
  }
  set(v) {
    rawCount = if (v < 0) 0 else v;
  }
}

export nextId: i32 {
  mutating get {
    rawCount += 1;
    return rawCount;
  }
}
```

- An explicit type annotation is required, so library-level accessors can be
  referenced before their declaration and across import cycles.
- A getter is checked as read-only unless marked `mutating get`.
- Writing to a getter-only accessor or reading a setter-only accessor is a
  compile-time error.
- Because a getter can return a different value on repeated reads, flow
  narrowing does not narrow a library-level accessor across reads (unlike a
  library `let`).

## 4. Functions

Zena has two ways to write a function: **arrow functions**, which are
expressions and can close over their surrounding scope, and **`function`
declarations**, which are top-level statements and cannot.

### Syntax

```zena
// Arrow function (an expression)
(param1: Type, param2: Type) => expression;

// Function declaration (a top-level statement)
function name(param1: Type, param2: Type): Ret { ... }
```

### Parameters

Function parameters require type annotations when the type cannot be inferred.

```zena
let add = (a: i32, b: i32) => a + b;
```

#### Contextual Typing for Closure Parameters

When a closure is passed as an argument to a function, parameter types can be
omitted if they can be inferred from the expected function type:

```zena
let numbers = [1, 2, 3, 4];

// Parameter type inferred from FixedArray<i32>.map signature
let doubled = numbers.map((x) => x * 2);

// Multiple parameters can be inferred
let fold = (f: (acc: i32, x: i32) => i32, init: i32, arr: FixedArray<i32>) => {
  var result = init;
  for (let x in arr) { result = f(result, x); }
  return result;
};
let sum = fold((acc, x) => acc + x, 0, numbers);
```

This works because the compiler knows the expected function type before checking
the closure. The expected parameter types flow "down" into the closure,
eliminating the need for explicit annotations.

Contextual typing also applies when the callee is generic and the closure's
parameter type mentions a type parameter. Type arguments are inferred from the
other arguments first, and the closure is checked against its parameter type
with those bindings substituted in; the closure's own type — typically its
inferred return type — then binds any type parameters that remain:

```zena
let sortBy = <T>(items: Array<T>, compare: (a: T, b: T) => i32): void => { ... };

// T is Item from `items`, so a and b are typed Item.
sortBy(items, (a, b) => a.name.length - b.name.length);
```

A type parameter that appears only in the closure's own parameter types has
nothing to infer it, so the closure's parameters keep the bare type parameter
as their type and member access on them is an error.

**When contextual typing is not available**, parameter types must be explicit:

```zena
// Error: no contextual type available
let mystery = (x) => x * 2;

// OK: explicit type annotation
let double = (x: i32) => x * 2;
```

Explicit type annotations always take precedence over contextual types.

### Return Type

The return type is inferred from the body when omitted, and can also be
explicitly annotated.

```zena
let add = (a: i32, b: i32): i32 => a + b;
```

For an expression body, the inferred return type is the expression's type. For a
block body:

- If any `return` returns a value, the inferred return type is the union of the
  returned types (absorbing subclasses into superclasses and classes into
  interfaces, as `if` and `match` arms do), and every path through the body must
  return a value or diverge. Each returned expression adapts to the joined type.
- If no `return` returns a value and the body cannot complete normally (every
  path throws, calls a `never` function, or loops forever), the inferred return
  type is `never` (or `Future<never>` for an `async` function with no contextual
  `Future<T>` return type).
- Otherwise, the inferred return type is `void` (or `Future<void>` for `async`).

```zena
let find = (name: String) => {
  if (name == '') {
    return null;
  }
  return name;
}; // (name: String) => String | null

let fail = (msg: String) => {
  throw new Error(msg);
}; // (msg: String) => never
```

A method has its return type written out. Without one it returns `void`, or
what the method it overrides returns.

A `return` in a function or method that returns `void` takes no value, except
one of type `void`, such as a call of a function that returns `void`.

In an `async` function returning `Future<T>`, `return e` (and an expression
body `async (): Future<T> => e`) checks `e` strictly against `T` — it does not
implicitly `await` or forward a `Future<T>`. This keeps suspension and
cancellation points visible, prevents `using` resources from being disposed or
`try`/`catch` handlers from being bypassed before a forwarded future settles,
and preserves `Future<Future<T>>` as a distinct type. To wait for another
future in the current frame, write `return await f()`; to forward it in tail
position without an extra microtask hop, write `tail return f()`.

```zena
function log(line: String): void {
  return line.length; // Error: cannot return 'i32'
}

async function saveAll(): Future<void> {
  return save(); // Error: cannot return 'Future<void>', write 'await save()' or 'tail return save()'
}

async function loadUser(id: i32): Future<User> {
  return fetchUser(id); // Error: cannot return 'Future<User>', write 'return await fetchUser(id)' or 'tail return fetchUser(id)'
}
```

### Function Body

Function bodies can be a single expression or a block statement.

```zena
// Expression body
let add = (a: i32, b: i32) => a + b;

// Block body
let add = (a: i32, b: i32) => {
  return a + b;
};
```

### Tail Calls

`tail return f(x);` compiles the call to WebAssembly's `return_call`: the
frame is discarded before the callee runs, so a chain of tail calls
executes in constant stack space.

```zena
function fib(n: i32, a: i32 = 0, b: i32 = 1): i32 {
  if (n == 0) {
    return a;
  } else if (n == 1) {
    return b;
  } else {
    tail return fib(n - 1, b, a + b);
  }
}
```

The annotation is required — a call in tail position without it compiles
to an ordinary call, keeping its frame and its line in every backtrace.
`tail` is a contextual keyword and stays available as an identifier.

Rules:

- The operand is one call: `f(x)`, `o.m(x)`, `this.#m(x)`. Not an
  expression built around a call, not `new C(x)`, not `f?.(x)`.
- The enclosing function declares its return type, and the call returns
  that same type. A conversion would have to run after the callee
  returned, in the frame the tail call discarded.
- Not in a generator: `return` there ends the iteration rather than
  returning from a frame. In an `async` function returning `Future<T>`,
  `tail return f()` is allowed and adopts `f` (whose type must be
  `Future<T>`), settling the caller's future directly from `f` without
  an extra microtask hop.
- Not in a constructor, which returns the new instance.
- Not inside a `try` and not while a `using` binding is live; both owe
  work — a handler, a finalizer, a release — on the way out.

See `docs/design/tail-calls.md`.

### Function Declarations

A `function` declaration binds a name to a function at the top level of a
library. It is a statement, not an expression, so its body must be a block.

```zena
function add(a: i32, b: i32): i32 {
  return a + b;
}

export function main(): i32 {
  return add(1, 2);
}
```

#### The difference from arrow functions: no closures

This is the one semantic difference, and the reason the form exists: **a
`function` declaration can never be a closure.** Its body can reach only its
own parameters, its own locals, and library-level bindings (globals, imports,
classes). There is nothing else in scope, because a `function` may only appear
at the top level of a library — writing one inside another function or a block
is an error:

```zena
let makeCounter = (start: i32) => {
  function bad(): i32 {   // Error: 'function' declarations may only appear
    return start;         //        at the top level of a library.
  }
  return bad;
};
```

Use an arrow function where you need to capture:

```zena
let makeCounter = (start: i32) => {
  let next = (): i32 => start + 1;   // fine: arrows capture
  return next;
};
```

Because a `function` provably has no captured environment, the compiler never
allocates a context object for it: a call compiles to a direct call, and there
is nothing to heap-allocate at the point the function "comes into existence."
(Referring to one as a _value_ still produces a function value — see
[As a value](#as-a-value) — because that is what every function value in Zena
is.) An arrow bound to a top-level `let` that happens not to capture anything
compiles the same way today, but only `function` _guarantees_ it: a later edit
cannot silently turn it into a closure.

#### Hoisting, recursion, and mutual recursion

Declarations are hoisted, so order in the file does not matter. A declaration
can be referenced before it appears, can call itself, and can be mutually
recursive with its siblings:

```zena
export function main(): i32 {
  return isEven(10);        // forward reference
}

function isEven(n: i32): i32 {
  if (n == 0) { return 1; }
  return isOdd(n - 1);      // mutual recursion
}

function isOdd(n: i32): i32 {
  if (n == 0) { return 0; }
  return isEven(n - 1);
}
```

As with arrow functions bound to a `let`, a forward reference needs a
resolvable signature: annotate the return type when a function is used before
its declaration or participates in a recursive cycle.

#### As a value

A declared function is an ordinary function value and can be passed, stored,
and returned:

```zena
function double(x: i32): i32 { return x * 2; }

function apply(f: (x: i32) => i32, v: i32): i32 { return f(v); }

let alias = double;
let result = apply(double, 21);   // 42
```

A static method is a value in the same way. An instance method is not: call it,
or wrap the call in a closure (`() => user.greet()`).

#### Generics, generators, and async

`function` declarations take type parameters, and the `gen` and `async`
modifiers work exactly as they do on arrows:

```zena
function identity<T>(value: T): T {
  return value;
}

gen function counter(n: i32): Iterator<i32> {
  var i = 0;
  while (i < n) {
    yield i;
    i += 1;
  }
}

async function load(url: String): Future<String> {
  return await fetch(url);
}
```

`async gen function` is rejected, matching `async gen` arrows.

#### Exporting

Prefix with `export`, as with any other declaration:

```zena
export function helper(): i32 { return 1; }
export gen function items(): Iterator<i32> { yield 1; }
export async function load(): Future<i32> { return 1; }
```

### Closures

Arrow functions in Zena are closures. They can capture variables from their
surrounding scope. (`function` declarations cannot — see
[Function Declarations](#function-declarations) above.) Captured variables are stored in a heap-allocated context,
ensuring they remain available even after the outer scope has returned.

```zena
let makeAdder = (x: i32) => {
  return (y: i32) => x + y;
};

let add5 = makeAdder(5);
let result = add5(10); // 15
```

A closure captures the variable, not the value it held when the closure was
created. An assignment made after the closure exists, by the enclosing scope or
by any closure, is visible wherever the variable is read:

```zena
var n = 2;
let read = () => n;
n = 5;
read(); // 5
```

The variable a C-style `for` header declares is a fresh variable on each
iteration, starting from the value the previous iteration ended with. A closure
made in the loop body keeps the variable of the iteration that made it:

```zena
let reads = new GrowableArray<() => i32>();
for (var i = 0; i < 3; i += 1) {
  reads.push(() => i);
}
reads[0](); // 0
reads[2](); // 2
```

A variable declared inside a loop body is likewise a new variable each time the
declaration runs.

### Function Ids

A function value is an object in the heap of the instance that made it, so it
cannot be handed to another instance of the program, such as a worker. What
crosses is the function's id: a number that names a top-level function, and
that every instance of one build of the program finds the same function
with. Its type is `FunctionId<F>`, from `zena:worker`.

The name of a top-level function, written as the argument for a parameter of
type `FunctionId<F>`, becomes the function's id. `functionOf` gives the
function back from an id:

```zena
import {FunctionId, functionId, functionOf} from 'zena:worker';

type Speak = (text: String) => String;

function shout(text: String): String {
  return text + '!';
}

function say(speak: FunctionId<Speak>, text: String): String {
  return functionOf(speak)(text);
}

say(shout, 'hey'); // 'hey!'
```

The argument has to be the function's name, because the compiler picks the
number where the function is named. A variable that holds a function has no
id, since the compiler cannot tell which function it holds. Neither has an
arrow function or a function declared with `declare`. The function's type
has to be `F` itself, and not a type that is only assignable to `F`.

```zena
let held: Speak = shout;
say(held, 'hey'); // Error: 'held' is a variable, and the compiler cannot
                  // tell which function it holds.
```

A generic function has an id for each of its specializations, and `F` says
which one is meant:

```zena
function same<T>(value: T): T {
  return value;
}

say(same, 'hey'); // the id of same<String>
let ofNumber = functionId<(value: i32) => i32>(same); // the id of same<i32>
let unknown = functionId(same); // Error: 'same' is a generic function, and
                                // each of its specializations has an id of
                                // its own.
```

Inside a generic function, `F` can name that function's type parameters:
`functionId<(value: T) => T>(same)` is then the id of `same<i32>` in one
specialization and of `same<String>` in another.

Only an argument of a call or of `new` becomes an id. Anywhere else a
function's name is the function value, so assigning one to a variable of
type `FunctionId<Speak>`, or returning one, is a type error. `functionId`
gives the id there, under the same rule for its argument:

```zena
let id: FunctionId<Speak> = functionId(shout);
say(id, 'hey'); // 'hey!'
```

`FunctionId<F>` is an opaque type over `i32`. A `FunctionId<Speak>` is not
an `i32` and not a `FunctionId` of another function type, and a program
cannot make one from a number: every id it holds came from a function's
name, so `functionOf` always finds a function of type `F`. `id as i32` gives
the number, which means nothing to another build of the program.

### Sendable Function Types

```zena
function hashTask(path: String): sendable () => i32 {
  return () => path.utf8.length;
}

let work = sendable () => hashFile(path);
```

`sendable () => i32` is the type of a function that takes no arguments,
returns an `i32`, and can be sent to another instance of the program, such
as a worker. `sendable` is written before a function type. The compiler
checks such a function where it is written, because there it can see which
code the function runs and which values it captured.

A function gets a `sendable` type in three places:

- **An arrow function where the type is expected**: as an argument, after
  `return`, or as the value of an annotated variable or field. The arrow in
  `hashTask` above is one.
- **An arrow function with `sendable` before it**, as `async` is written
  before one. `work` above has the type `sendable () => i32` without an
  annotation. With both words, `sendable` comes first:
  `sendable async () => 1`.
- **The name of a top-level function where the type is expected.**
  `let size: sendable (path: String) => i32 = hashFile;`

A value that has the type keeps it when it is passed on, stored or
returned. A value of an ordinary function type never gets it, because its
type does not say what the function captured:

```zena
let counting = () => count;
let kept: sendable () => i32 = counting; // Error: 'counting' is a variable,
                                         // and the compiler cannot tell what
                                         // the function it holds captured.
```

Writing `sendable` before the arrow that `counting` is given makes the
assignment compile, when the arrow passes these checks:

- Each variable the arrow captures is a `let` of a
  [Sendable](#the-sendable-interface) type. The other instance gets a copy
  of its value. A captured `var` is an error, since an assignment in one
  instance would not reach the other. A captured function of an ordinary
  function type is an error too, and a captured `sendable` function is
  copied as the other values are.
- The arrow does not use `this` and is not written in a generic function or
  class. Both are limits of the compiler today.
- Neither the function nor anything it calls reads or assigns a library
  variable or `static` field whose value can change, unless the declaration
  is [`local`](#local-variables).
- Neither the arrow nor anything it calls writes to an object that the
  arrow reached from a variable it captured.

The last check is about writes that would be lost. The other instance has
a copy of each captured value, so a write there changes the copy:

```zena
let totals = new GrowableArray<i32>();
let counted = sendable () => {
  totals.push(1); // Error: a write to an object reached from 'totals'
  return totals.length;
};
```

The compiler follows an object from the captured variable through fields,
array elements and the calls the arrow makes, into the functions it calls.
A write it cannot follow that far is not reported: for example a write
through the parameter of a callback, as in
`items.map((item) => { item.count += 1; return item; })` for a captured
`items`. An arrow may write to the objects it makes, and to the objects
it is handed as arguments.

A `sendable` function is a function: it can be called, and it can be used
wherever the same type without `sendable` is expected.

```zena
function twice(work: () => i32): i32 {
  return work() + work();
}

twice(work);
work();
```

One `sendable` type is never a subtype of another. A
`sendable () => Dog` is not a `sendable () => Animal`, though without
`sendable` the first type is a subtype of the second. The other instance
finds the function by its exact type. For the same reason a function's
name has to have exactly the type that is expected, apart from `sendable`.
Two things are looser:

- An arrow written for a `sendable () => i32` may return a value of a
  refinement type or a literal type of `i32`, such as a string's length.
  `sendable () => 1` has the type `sendable () => i32`.
- The name of a generic function `same<T>(value: T): T`, written where a
  `sendable (value: i32) => i32` is expected, stands for `same<i32>`.

A program cannot test for a `sendable` type with `is`, or cast a function
to one with `as`: a function value records whether it can be sent, and
not which `sendable` type it has.

`pool.run` and `pool.map` of `zena:worker` take a `sendable` function
and send it to a worker, with copies of the values it captured.

A function of a `sendable` type is also a
[Sendable](#the-sendable-interface) value. A channel can carry one, and
a record, a tuple, an array or a field of a Sendable class can hold one:

```zena
type Step = sendable (value: i32) => i32;

class Job implements Sendable {
  name: String;
  step: Step;
  new(this.name, this.step);
}

async function runJobs(jobs: Own<Receiver<Job>>, results: Own<Sender<i32>>): Future<void> {
  while (let (true, job) = await jobs.receive()) {
    await results.send(job.step(10));
  }
}

using worker = spawn(runJobs);
await worker.send(new Job('add', (value) => value + amount));
```

The receiver gets a new function with its own copies of the captured
values. A function value that a message holds in two places arrives as one
function, as a class instance does, so `===` on the two is true for the
receiver as it was for the sender. When the function captured a class
instance that the same message also holds in another place, the receiver
gets one instance: after `(counter, () => counter.count)` arrives, the
function reads the `counter` beside it.

`sendable` is a contextual keyword: it is a word of the language only
before a function type and before an arrow function, and a name anywhere
else.

### Generic Functions

Functions can be generic by specifying type parameters before the parameter
list:

```zena
let identity = <T>(x: T): T => x;

let num = identity<i32>(42);
let str = identity<String>('hello');
```

Generic type parameters can be constrained:

```zena
class Printable {
  toString(): String {
    return 'object';
  }
}

let print = <T extends Printable>(x: T): void => {
  // Can call methods from Printable constraint
};
```

Type arguments are often inferred:

```zena
let identity = <T>(x: T): T => x;
let result = identity(42); // T inferred as i32
```

If a parameter has type `Base<T>` and the argument's class extends `Base<String>`,
the call infers `T` as `String`. This also applies through intermediate classes.

In a generic call or `new` expression without explicit type arguments, arguments
infer type parameters first, the expected return type fills any parameters still
unset, and declared defaults fill what remains. Explicit calls may also omit
trailing type arguments that have defaults. For example, with
`<T, Out extends T = T>`, if the call infers `T` as `String` and leaves `Out`
unset, `Out` defaults to `String`. Defaults can refer to earlier type
parameters, not to themselves or later parameters, and must satisfy their
declared constraints at the declaration site. Both inferred and defaulted
arguments must satisfy their constraints at the call site.

### Argument Adaptation

Zena supports passing functions with fewer arguments than expected by the
receiver. The compiler automatically generates an adapter to bridge the
difference. This applies to function arguments, variable assignments, and union
type matching.

```zena
// Function expecting a callback with 3 arguments
let map = (fn: (item: i32, index: i32, array: MyArray) => i32) => { ... };

// You can pass a callback that uses fewer arguments
map((item) => item * 2); // Ignores index and array
map((item, index) => item + index); // Ignores array

// Assignment to Union Type
type Handler = (a: i32, b: i32) => void;

// Target is Union: Handler | String
// Provided: (a: i32) => void
// Result: Adapts to Handler
let h: Handler | String = (a: i32) => {};

```

This adaptation incurs a small performance overhead (allocation of a wrapper
closure) and is only applied when the arity mismatch is detected at compile
time.

### Default Parameter Values

Parameters are made optional by giving them a default value with `=`, which is
used when the caller omits the argument. Parameters cannot be marked optional
with `?` (`x?: T` is a syntax error); for an optional parameter that defaults
to `null`, use a nullable type with `= null`:

```zena
let increment = (x: i32, amount: i32 = 1) => x + amount;

increment(10); // 11
increment(10, 5); // 15

let greet = (name: String, greeting: String? = null): String => {
  if (greeting == null) {
    return `Hello, ${name}`;
  }
  return `${greeting}, ${name}`;
};

greet('Alice'); // "Hello, Alice"
greet('Bob', 'Hi'); // "Hi, Bob"
```

**Key semantics:**

1. **Compile-time, argument-count based**: Default values are triggered purely
   based on whether the argument is provided at the call site. This is
   determined at compile time by comparing the number of arguments to the number
   of parameters. Unlike JavaScript, there is no runtime sentinel value (like
   `undefined`) that triggers the default.

2. **Fresh evaluation**: Default expressions are evaluated fresh at each call
   site. Unlike Python, default values are not shared or cached between calls.

   ```zena
   import {GrowableArray} from 'zena:core';

   class Processor {
     // A new array is created for each call that uses the default
     process(items: GrowableArray<i32> = new Array<i32>()): i32 {
       let len = items.length;
       items.push(1);
       return len;
     }
   }

   let p = new Processor();
   p.process(); // 0 (new empty array created)
   p.process(); // 0 (another new empty array, not the same one)
   ```

3. **No boxing for primitives**: When a primitive default (like `i32 = 10`) is
   used, the value is passed directly without boxing. No runtime overhead is
   incurred.

4. **`null` does not trigger defaults**: Explicitly passing `null` to a nullable
   parameter does not trigger the default value—only omitting the argument
   entirely does.

   ```zena
   let greet = (name: String? = 'World') => `Hello, ${name}`;

   greet();       // "Hello, World" - default used
   greet('Alice'); // "Hello, Alice"
   greet(null);   // "Hello, null" - null passed, default NOT used
   ```

5. **Access to `this` in methods**: Default expressions in methods can reference
   `this` and class members, including private fields.

   ```zena
   class Reader {
     #currentPos: i32;

     new(pos: i32) : #currentPos = pos;

     // Default uses this.#currentPos
     read(start: i32 = this.#currentPos): i32 {
       return start;
     }
   }

   let reader = new Reader(42);
   reader.read();    // 42 (uses this.#currentPos as default)
   reader.read(10);  // 10 (explicit argument)
   ```

When a default value is provided, the parameter type in the function body is the non-nullable type (unless the default value itself is null).

### Destructured Parameters

Function parameters can use destructuring patterns to extract fields from
records, tuples, or class instances directly in the parameter list.

#### Record Destructured Parameters

The **combined syntax** declares field names and types together, avoiding
duplication:

```zena
let getX = ({x: i32, y: i32}) => x;
getX({x: 10, y: 20}); // 10

// With renaming
let getFirst = ({x as a: i32, y as b: i32}) => a;

// With field default
let getX = ({x: i32 = 0, y: i32}) => x;
```

The **separate syntax** uses a pattern followed by an explicit type annotation:

```zena
let getX = ({x, y}: {x: i32, y: i32}) => x;

// With renaming (separate syntax)
let getFirst = ({x as a, y as b}: {x: i32, y: i32}) => a;
```

#### Contextual Typing

When the expected parameter type is known from context, the type annotation can
be omitted entirely:

```zena
let apply = (f: (p: {x: i32, y: i32}) => i32) => f({x: 1, y: 2});
apply(({x, y}) => x + y); // 3 — types inferred from f's parameter type
```

#### Tuple Destructured Parameters

```zena
let sum = ((a, b): (i32, i32)) => a + b;
sum((3, 4)); // 7
```

#### Multiple Destructured Parameters

Destructured and normal parameters can be mixed freely:

```zena
let combine = (scale: i32, {x: i32, y: i32}) => x * scale + y * scale;
combine(2, {x: 3, y: 4}); // 14
```

#### Destructured Parameters with Defaults

When a destructured parameter has a default value, the default is used if the
argument is omitted. The default value is then destructured:

```zena
let origin = ({x: i32, y: i32} = {x: 0, y: 0}) => x + y;
origin();             // 0 (default used)
origin({x: 3, y: 4}); // 7 (provided value used)
```

#### Class Method Destructured Parameters

Destructured parameters work in class methods as well:

```zena
class Calculator {
  offset: i32;
  new(this.offset);
  add({x: i32, y: i32}): i32 {
    return this.offset + x + y;
  }
}
```

### Calling Union Types

Zena supports calling a function that is typed as a Union of function types,
even if those functions have different arities. The compiler generates a runtime
dispatch that checks the actual type of the function and calls it with the
appropriate number of arguments. Extra arguments are ignored if the runtime
function expects fewer.

```zena
type Fn1 = (a: i32) => i32;
type Fn2 = (a: i32, b: i32) => i32;
type AnyFn = Fn1 | Fn2;

let f1: AnyFn = (a) => a;
let f2: AnyFn = (a, b) => a + b;

// Call with maximum arguments
// If f1 is the runtime value, it receives (10). '20' is ignored.
// If f2 is the runtime value, it receives (10, 20).
f1(10, 20); // Returns 10
f2(10, 20); // Returns 30
```

### Function Overloading

A top-level function, or a declared external function, can be declared more
than once with the same name, provided the declarations have different
parameter types or counts. Each declaration is an overload, and a call runs the
one its argument types select:

```zena
function describe(value: i32): String {
  return `number ${value}`;
}

function describe(value: String): String {
  return `text ${value}`;
}

describe(42); // Calls describe(i32)
describe('hello'); // Calls describe(String)

declare function print(val: i32): void;
declare function print(val: f32): void;

print(42); // Calls print(i32)
print(3.14); // Calls print(f32)
```

Overload resolution is performed based on the argument types at the call site.
When several overloads fit a call, the one whose parameter types are the most
specific is selected. If none of them is more specific than all the others, the
call is an error. The order of the declarations does not matter.

A second declaration with the same parameter types as an earlier one is an
error, also when it has another result type:

```zena
function size(value: String): i32 { return 1; }
function size(value: String): String { return value; } // Error
```

#### Generic Overloads

An overload can have type parameters. It fits a call when its type arguments
can be inferred from the call's arguments and satisfy their constraints:

```zena
class Box<T>(value: T)
class Pair<A, B>(first: A, second: B)

function slots<T>(holder: Box<T>): i32 {
  return 1;
}

function slots<A, B>(holder: Pair<A, B>): i32 {
  return 2;
}

slots(new Box(7)); // 1
slots(new Pair(7, 'x')); // 2
```

A constraint can decide between two overloads. The first `kindOf` below does
not fit a function that returns a `Future`, because a `Future` is not `Named`:

```zena
function kindOf<R extends Named>(make: () => R): i32 {
  return 1;
}

function kindOf<R>(make: () => Future<R>): i32 {
  return 2;
}
```

Where an overload with type parameters and one without both fit a call with the
same parameter types, the one without is selected. Where two overloads with
type parameters do, the call is an error. Writing the type arguments selects
one: a call with type arguments considers only the overloads that take that
many, with those type arguments.

Two overloads have to differ in the types of their parameters, and a type
parameter counts as one type whatever its name and its constraint are. So
`tag<T extends Named>(value: T)` and `tag<U extends Sized>(value: U)` are the
same declaration twice, which is an error, while `tag<T>(value: Box<T>)` is
another overload.

The same rules apply to overloaded methods (see
[Method Overloading](#method-overloading)).

### Generator Functions

A generator is a function expression with the `gen` modifier; `yield`
is a statement valid only in the immediately enclosing `gen` body.
Calling a generator produces an `Iterator<T>` lazily (none of the body
runs until the first `next()`), and the declared return type is that
`Iterator<T>` — annotations always name the call expression's type.
The yield type is its argument. `Iterator` resolves from the prelude
without an import:

```zena
let range = gen (start: i32, end: i32): Iterator<i32> => {
  var i = start;
  while (i < end) {
    yield i;
    i += 1;
  }
};

for (let i in range(0, 5)) {
  console.log(i.toString());
}
```

`gen` also applies to methods (modifier position, like `static`), where
the return type annotation is required:

```zena
class Tree {
  gen values(): Iterator<i32> {
    yield this.value;
  }
}
```

Rules:

- The declared return type must be `Iterator<T>`; each `yield e;`
  checks `e` against `T`.
- With no annotation, the yield type is inferred from the `yield`
  statements (the function still types as `Iterator<inferred>`); a
  generator that never yields needs an annotation.
- Generators require a block body (no expression bodies).
- Value returns are rejected; complete with bare `return;` or by
  falling off the end.
- `yield` inside `try` and `catch` works; `yield` lexically inside a
  `finally` block is rejected — a generator's finalizer must run to
  completion when the generator is disposed.
- `yield` inside a non-`gen` closure nested in a generator is an error.
- Leaving a `for`-in early — `break`, `return`, or a thrown exception —
  **disposes** a suspended generator it was iterating: the generator's
  `finally` and `using` regions run, and the generator is exhausted
  from then on. A generator consumed by calling `next()` by hand and
  then dropped runs no cleanup; only disposal is deterministic.

The keywords `gen`, `yield`, `async`, and `await` are reserved words.

### Contracts

A contract clause is a condition the program is expected to keep,
written on a function or a loop and checked when the program runs.

```zena
function withdraw(balance: i32, amount: i32): i32
  requires (amount > 0)
  requires (balance >= amount)
{
  return balance - amount;
}

withdraw(10, 0);   // throws ContractError: requires (amount > 0) does not hold
```

#### Preconditions: `requires`

A `requires` clause follows a function's parameters and return type, and
comes before its body, or before the `=>` of an arrow function. A
function can have several; they are checked in order on every call,
before the body runs. A call that fails one throws a `ContractError`
whose message is the clause as written, and does not reach the body.

```zena
let half = (n: i32) requires (n % 2 == 0) => n >> 1;

class Stack<T> {
  // On a constructor the clauses come before the initializer list,
  // and run before it.
  new(capacity: i32) requires (capacity > 0) : #items = new Array<T>(capacity) {}

  pop(): T requires (this.length > 0) { ... }
}
```

The condition is a boolean expression over the parameters, `this` in a
method, and the names around the function. It cannot assign or `await`.
A constructor's condition cannot use `this`, because the object does not
exist yet.

What a condition narrows holds in the clauses after it and in the body,
as the test of an `if` does in its consequent:

```zena
function length(text: String | null): i32 requires (text != null) {
  return text.length;   // text is a String here
}

function adopt(a: Animal): void requires (a is Cat || a is Dog) {
  let pet: Cat | Dog = a;
}
```

An `async` function's preconditions run when it is called, before its
first `await`. A generator's body starts at its first step, and its
preconditions run then: a call with arguments that break one returns
an iterator, and the first `next()`, or the `for`-in that drives it,
throws.

An interface method or an `abstract` method may have clauses, though it
has no body. Their conditions are checked as a body's are, with `this`
the interface or the class:

```zena
interface Shape {
  sides: i32 { get; }
  scaled(by: f64): f64
    requires (by > 0.0)
    ensures (result >= 0.0 && this.sides > 0);
}
```

A `declare` method may have only `spec` clauses: its body is the
host's, so nothing would run the others.

A method that overrides another, or implements an interface's method,
takes on that method's clauses, and runs them with its own: the
`requires` clauses on entry, and the `ensures` clauses where it
returns, after its own. Their parameters stand for its own in the same
position, and in an interface's clause `this` is the receiver as a
value of the interface. It may add `ensures` clauses of its own, and
may not add `requires` clauses, whether or not the method it overrides
has any:

```zena
class Square implements Shape {
  ...
  scaled(by: f64): f64 requires (by < 10.0) { ... }
  // error: 'scaled' implements a method of 'Shape', so it cannot add a
  // 'requires' clause: a caller that holds the wider type does not know
  // of it.
}
```

A caller that holds a `Shape` has met `Shape`'s preconditions and no
others. A class that implements an interface's method with one it
inherits from a superclass that does not implement the interface does
not check the interface's clauses yet (#1533).

A method takes on the clauses of the interfaces its own class and that
class's superclasses implement. So a class cannot implement an
interface's method that has clauses with a method it inherits from a
class that does not implement the interface. It overrides the method,
and the override takes the clauses on:

```zena
interface Sized {
  size(): i32 spec ensures (result >= 0);
}

class Plain {
  size(): i32 { return -1; }
}

class Borrowed extends Plain implements Sized {}
// error: Class 'Borrowed' implements 'size' of interface 'Sized' with a
// method it inherits, which does not take on the clauses 'Sized' gives
// 'size'.

class Checked extends Plain implements Sized {
  size(): i32 { return super.size() + 1; }
}
```

#### Loop invariants: `invariant`

An `invariant` clause follows a loop's header and comes before its
body, which must then be a block. It is checked each time the loop is
about to test whether to run again: before the first iteration, after
each one, and after a `continue`.

```zena
while (lo < hi) invariant (0 <= lo && lo <= hi) {
  ...
}

for (var i = 0; i < n; i += 1) invariant (total >= 0) { ... }

for (let item in items) invariant (total >= 0) { ... }
```

The condition sees what the loop's condition sees, including the
variable a `for` loop declares, and not the variable of a `for`-in loop.

#### Class invariants: `invariant`

A class or case class can declare `invariant (cond);`, `debug invariant (cond);`,
or `spec invariant (cond);` as members. Extension classes and mixins cannot
declare invariants.

```zena
final class Range {
  low: i32;
  high: i32;

  invariant (this.low <= this.high);

  new(this.low, this.high);
}

final class List<T> {
  var #buffer: FixedArray<T>;
  var #length: i32 = 0;

  invariant (0 <= this.#length && this.#length <= this.#buffer.length);

  new(capacity: i32) requires (capacity >= 0)
    : #buffer = new FixedArray<T>(capacity, null as T) {}
}
```

A class invariant condition must be a pure boolean expression. It may read
immutable, non-decorated, non-overridable fields (`final` fields, `#`-private
fields, or fields of a `final` class), array `.length`, immutable array
elements, and pure functions called on immutable arguments. It may not read
public writable `var` fields, mutable array elements, `var` fields of other
objects, getters, methods, or mutable module variables.

The compiler classifies each declared invariant by what it reads:

- **Immutable invariants** read only immutable state. They are checked once per
  instance, after initializer lists and before any constructor body runs,
  superclasses first in declaration order.
- **Mutable `#`-private invariants** additionally read `#`-private `var` fields
  of `this` (including `var(#x) x`). They are checked at the end of every
  constructor, on normal and throwing exits of non-private methods and
  accessors that modify a watched `#` field, and before re-entrant calls,
  virtual calls, or `await` when a watched `#` field has been modified.
  Read-only methods, getters, and `#`-private helpers incur no checks.

`debug invariant` is checked only in debug and test builds and is not assumed
in release builds. `spec invariant` is verified statically and never emitted
at run time.

#### Postconditions: `ensures`

An `ensures` clause is written beside `requires` and checked each time
the function returns. Its condition can also name `result`, the value
being returned, and `old(e)`, the value `e` had when the function was
entered.

```zena
function abs(x: i32): i32 ensures (result >= 0) {
  return if (x >= 0) x else -x;
}

class Counter {
  var count: i32 = 0;

  add(by: i32): void ensures (this.count == old(this.count) + by) {
    this.count += by;
  }
}
```

`result` has the function's return type. A function that returns
nothing has no `result`, and neither has a constructor, where the new
object is `this`. A function with an `ensures` clause cannot have a
parameter named `result`.

`old(e)` keeps a reference: `old(this.items)` is the same array the
body went on to change, and `old(this.items.length)` is the earlier
length. `e` is evaluated on entry, before the body and not where it is
written, so it may only read: an `e` that assigns a variable outside
itself, writes to an object or calls something that does is an error,
by the rule a [`spec`](#clauses-that-are-proved-not-run-spec)
condition follows.

A postcondition is checked on every way of returning, and after any
`finally` block the return passes through. It is not checked when the
function throws. It knows what the function knew on entry, plus what
its `requires` clauses narrowed on parameters; what the body narrowed on
one path does not hold on the others.

An `async` function's postconditions run when its body returns, just
before its future completes, and `result` is the value it completes
with. A generator's run when its body returns, which is when the
iteration ends; it has no `result`, and a loop that leaves early checks
nothing.

```zena
let load = async (id: i32): Future<Record>
  requires (id > 0)
  ensures (result.id == id)
=> {
  return await fetchRecord(id);
};

gen function range(from: i32, to: i32): Iterator<i32> requires (from <= to) {
  for (var i = from; i < to; i += 1) {
    yield i;
  }
}
```

A function with `ensures` clauses cannot `tail return`, since the call
would discard the frame the clauses run in. For the same reason an
`async` function with `ensures` clauses cannot return a future for its
caller to wait on; it can `await` it.

A function that returns an inline tuple has `result` too, read by index
or destructured:

```zena
function divide(a: i32, b: i32): inline (i32, i32)
  requires (b > 0)
  ensures (result[0] * b + result[1] == a)
{ ... }
```

`ensures` is not supported yet on a function whose return type is an
inline record.

#### Clauses for test and debug builds: `debug`

A condition can cost more than the code it guards. Marking a clause
`debug` keeps it out of ordinary builds:

```zena
function search(items: FixedArray<i32>, target: i32): i32
  requires (items.length > 0)
  debug requires (isSorted(items))   // O(n) on an O(log n) function
{ ... }
```

A `debug` clause is checked under `zena test` and in a build made with
`-g` (`zena -g run`, `zena -g build`). Any other build emits nothing for
it. The modifier goes on `requires`, `ensures` and `invariant` alike.

The compiler type-checks a `debug` clause in every build. A
`debug requires` narrows nothing in the body, since the body may run
without the check.

#### Clauses that are proved, not run: `spec`

A clause marked `spec` is one the compiler proves at compile
time instead of checking at run time. It is for a condition that is
meant to be proved rather than run, or that could not run at all. A `spec`
clause is type-checked in every build and never checked at run time, and a
`spec` clause that cannot be proved is a verification fault.

```zena
function search(items: FixedArray<i32>, target: i32): i32
  requires (items.length > 0)
  spec requires (isSorted(items))
  spec ensures (result < 0 || items[result] == target)
{ ... }
```

Its names must resolve and its condition must be a boolean, like any
clause's, so it cannot rot. It narrows nothing. A clause takes one
modifier: `debug` or `spec`.

A `spec` condition is never run, so it cannot be what changes the
program's state. It may read anything, fields and module variables
that can change included, and call any function that only reads. It is
an error for it to assign a variable outside itself, write to an object
that already exists, or call something that does, and the error names
the chain of calls:

```zena
var calls = 0;

function positive(n: i32): boolean {
  calls += 1;
  return n > 0;
}

function keep(n: i32): i32 spec requires (positive(n)) { ... }
// error: A 'spec requires' condition cannot have effects: it calls
// 'positive', which assigns the module variable 'calls'.
```

The compiler follows the bodies of functions within the same package to
decide this. Across a package boundary, it does not peek into dependency
bodies: a public function or method in another package called from a
`spec` clause, `old(...)`, or a `readonly` body must declare `readonly`
in its signature (or be covered by Zena's built-in read-only rules:
non-`mutating` getters, `operator ==`, `hashCode`, `@intrinsic` functions,
and `String` / primitive methods). It cannot follow a call of a function
value, a `for`/`in` loop over anything but an array or an integer range,
or a host function, and treats each as an effect. A function may build and
fill objects of its own: one that collects its result in a new array
only reads, as far as its callers can tell.

A call through an interface has no one body to follow. It counts as
changing nothing when the interface says so: a method or operator
declared `readonly`, a getter that is not `mutating`, and a field
(see [`readonly` and `mutating`](#readonly-and-mutating)). Any other
member used through an interface is an effect. Comparing two values of
a type parameter with `==`, and hashing one, change nothing, whatever
class the values have. A member used on a value of a type parameter
with a bound is the bound's.

In the standard library, the `Array` interface says that an index read,
a slice by a range and `contentEquals` change nothing. `Map` and `Set`
make no such promise: a map may count its lookups, or compute and keep
a value in one. Their classes do: the lookups of `HashMap`,
`OrderedMap`, `HashSet` and `OrderedHashSet` are declared `readonly`.
So `ages.has('a')` is allowed in a `spec` condition for
`ages: HashMap<String, i32>`, and for `ages: Map<String, i32>` it is an
error:

```
A 'spec requires' condition cannot have effects: it calls 'has'
through the interface 'Map', which does not declare 'has' 'readonly'.
```

A function that needs the lookups of whatever map it is handed to
change nothing asks for an interface that says so. One that extends
another can restate a member as `readonly`:

```zena
interface Lookups<K, V> extends Map<K, V> {
  readonly get(key: K): inline (true, V) | inline (false, _);
  readonly has(key: K): boolean;
}

function oldest(ages: Lookups<String, i32>): i32
  spec requires (ages.has('a'))
{ ... }
```

A class that implements `Lookups` is held to the promise, and one that
implements only `Map` is not. A method that takes a function, such as
`map` or `forEach`, cannot promise it: what the function does is not
known.

Reading linear memory changes nothing. Writing it, or growing it, is an
effect.

#### Termination: `decreases`

A function, method, or loop can declare a `decreases (e1, e2, ...)` clause
giving one or more pure integer expressions ordered lexicographically. A
`decreases` clause is always proof-only (never emitted at run time, and
cannot be marked `debug`). The verifier checks that each measure is
non-negative at entry and strictly decreases at each recursive call in the
same strongly connected component or at each loop back-edge.

```zena
function gcd(a: i32, b: i32): i32
  requires (a >= 0 && b >= 0)
  decreases (b)
{
  if (b == 0) { return a; }
  return gcd(b, a % b);
}
```

Recursive pure functions unfolded inside contract clauses, and recursive
`spec` functions or methods, must declare a `decreases` clause.

#### Proof-only functions, methods, and statements: `spec`

`spec` can also mark functions (`spec function`, `export spec function`),
class and interface methods (`spec helper(): boolean`), class and interface
model/ghost fields (`spec contents = ImmutableList.of(this.#buf, this.#len);`,
`spec var entries = ImmutableMap.empty<K, V>();`, `spec [Sym]: ImmutableList<T>;`),
and statements (`spec { ... }`, `spec let`, `spec var`, `spec call(...);`).
Everything marked `spec` is type-checked and verified at compile time and erased
from run-time WebAssembly output (zero struct bytes, zero vtable slots, and zero
runtime instructions).

```zena
spec function boundedLemma(a: FixedArray<i32>, n: i32): void
  requires (0 <= n && n <= a.length)
  ensures (n >= 0)
  decreases (n)
{
  if (n > 0) {
    boundedLemma(a, n - 1);
  }
}

function useLemma(a: FixedArray<i32>): void {
  spec boundedLemma(a, a.length);
  spec var steps = 0;
  spec {
    steps += 1;
    assert (steps == 1);
  }
}
```

Inside `spec` code:

- Bare `requires`, `ensures`, `invariant`, and `assert` clauses are
  implicitly `spec` clauses; `debug` clauses are rejected.
- Non-`spec` variables, fields, and arrays cannot be mutated, and `throw`
  is rejected.
- `return`, `break`, and `continue` cannot escape a `spec` statement.
- Runtime code cannot call `spec` functions/methods or read `spec`
  variables.

#### Quantifiers: `forall` and `exists`

Inside contract clauses and `spec` code, `forall` and `exists` express
universal and existential conditions over a bounded `i32` range (`lo..hi`),
an array (`FixedArray<T>`, `ImmutableArray<T>`, `GrowableArray<T>`,
`Array<T>`, `MutableArray<T>`), an immutable collection (`ImmutableList<T>`,
`ImmutableSet<T>`, `ImmutableMap<K, V>`), or any `Iterable<T>`:

```zena
function arrayMax(a: FixedArray<i32>): i32
  requires (a.length > 0)
  spec ensures (forall (let k in 0..a.length) (a[k] <= result))
  spec ensures (exists (let x in a) (x == result))
{
  var max = a[0];
  var i = 1;
  while (i < a.length)
    invariant (1 <= i && i <= a.length)
    spec invariant (forall (let k in 0..i) (a[k] <= max))
    spec invariant (exists (let k in 0..i) (a[k] == max))
  {
    if (a[i] > max) {
      max = a[i];
    }
    i += 1;
  }
  return max;
}
```

Inside `spec` clauses and `spec` code, `forall` and `exists` may also
quantify over all values of a type with `forall (let x: T) (body)` and
`exists (let x: T) (body)`:

```zena
function insertEntry(m: ImmutableMap<i32, i32>, key: i32, val: i32): ImmutableMap<i32, i32>
  spec ensures (forall (let k: i32) (result.has(k) == (m.has(k) || k == key)))
{
  return m.set(key, val);
}
```

Quantifiers may be nested arbitrarily, and `forall` / `exists` remain
contextual keywords (usable as ordinary identifiers elsewhere). Unbounded
ranges (`0..`, `..n`, `..`) are rejected, and type-domain quantifiers are
rejected outside `spec` contexts. In unmarked and `debug` clauses, bounded
quantifiers execute as short-circuiting loops at run time.

#### Intermediate assertions: `assert`

An `assert` statement is a contract clause in statement position. It has
the same three forms as other clauses:

- `assert (c);` is checked at run time in every build, throwing
  `ContractError` (`assert (c) does not hold`) when `c` is false, and
  narrows types for subsequent code just as an unmarked `requires` does.
- `debug assert (c);` is checked in test and debug (`-g`) builds and left
  out of release builds; it does not narrow types.
- `spec assert (c);` emits no run-time check in any build, requires a
  read-only condition, and is proved by the static verifier (`zena check
--verify`). Once proved, its condition is assumed by the verifier and
  by value analysis for subsequent code, allowing complex arithmetic
  obligations to be split into smaller steps:

```zena
function midpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  spec ensures (lo <= result && result <= hi)
{
  spec assert (hi - lo >= 0);
  return lo + div(hi - lo, 2);
}
```

Like other contract conditions, an `assert` condition must have type
`boolean` and cannot contain an assignment or `await`.

`requires`, `ensures`, `invariant`, `assert`, `debug` and `spec` are
contextual keywords and stay available as identifiers (a bare `assert`
starts an assertion statement only when followed by a single parenthesized
expression and `;`, so `let assert = ...`, `solver.assert(...)`,
`assert()`, and `assert(a, b);` remain ordinary names and calls; `spec`
acts as a clause modifier only directly before `requires`, `ensures`,
`invariant`, or `assert`). See
`docs/design/contracts.md` and `docs/design/verifier.md`.

### `readonly` and `mutating`

`readonly` says that a function changes nothing its caller can see. It
goes directly before `function`, and before the name of a method in a
class or an interface, after `static` and `final`:

```zena
readonly function width(lo: i32, hi: i32): i32 {
  return hi - lo;
}

interface Sequence<T> {
  readonly contains(value: T): boolean;
  push(value: T): void;
}

class Interval {
  var lo: i32;
  var hi: i32;
  new(this.lo, this.hi);

  readonly contains(x: i32): boolean {
    return this.lo <= x && x <= this.hi;
  }
}
```

A getter is meant to change nothing without saying so. One that has to,
to count its reads or fill a cache, is written `mutating get`, in a
class and in an interface's accessor signature:

```zena
class Visits {
  var #count: i32 = 0;

  next: i32 {
    mutating get {
      this.#count += 1;
      return this.#count;
    }
  }
}

interface Cursor {
  position: i32 { mutating get; }
}
```

A `readonly` function or method that changes something is an error,
at what it does:

```zena
var calls = 0;

readonly function counted(n: i32): i32 {
  calls += 1; // error: The 'readonly' function 'counted' cannot change
              // anything: it assigns the module variable 'calls'.
  return n;
}
```

The rule is the one for a `spec` condition under
[Contracts](#contracts): the body may read anything, may build and fill
objects of its own, and may call what changes nothing.

The promise is passed on. A method that implements a `readonly` method
of an interface, or overrides a `readonly` method of a superclass at
any distance, may not change anything either, whether or not it says
`readonly` itself. A method that is not declared `readonly`, and
overrides or implements nothing that is, may change what it likes, and
so may an override of it.

A class that implements a `readonly` method of an interface with a
method it inherits, from a class that does not implement the
interface, is an error unless that method is declared `readonly`: it
was never held to the interface's promise. The class overrides it, or
the inherited method says `readonly`.

A getter is not checked yet: one without `mutating` that assigns a
field compiles today. The compiler does take an interface at its word
for one: where a `spec` condition reads a getter through an
interface, the read changes nothing. See
`docs/design/pure-functions.md`.

`readonly` and `mutating` are contextual keywords. `readonly` is a
modifier only directly before `function` or before a member's name, and
`mutating` only directly before `get`, so a variable, a field or a
method with either name keeps working. A constructor cannot be
`readonly`, and neither can a field or an accessor.

### Transparent functions (`@transparent`)

By default, the static verifier keeps a dependency's function bodies opaque
across a package boundary and relies only on declared contracts. The
`@transparent` decorator opts a read-only declaration into exposing its body
as its specification across package boundaries, so callers can prove
properties that depend on the body without repeating it in `spec ensures`:

```zena
export final class BoundedRange<T = i32> extends Range<T> {
  start: T;
  end: T;

  @transparent
  readonly contains(value: T): boolean {
    return value >= this.start && value < this.end;
  }
}
```

`@transparent` takes no arguments and is allowed on:

- concrete `readonly` top-level functions (non-`async`, non-`gen`);
- concrete `readonly` class and extension-class methods, including `static readonly` methods (non-`async`, non-`gen`);
- concrete non-`mutating` getters (class, extension-class, or top-level) that declare no setter.

The compiler rejects `@transparent` on non-`readonly` functions or methods,
`mutating` getters, setters, `declare` or `abstract` declarations, interface
signatures, constructors, fields, classes, variables, and `async` or `gen`
functions and methods.

Three rules enforce body shape, encapsulation, and purity:

- A `@transparent` body must be a single `return <expr>;` statement (or a
  single expression body). Because `if` and `match` are expressions in Zena,
  conditional and pattern logic still fits in one `return` expression; multi-statement
  bodies with local variables or loops use an explicit `spec ensures` clause.
- A `@transparent` body cannot access `#`-private fields, methods, accessors,
  constructors, or class-pattern bindings, so unfolding the body never exposes
  private implementation details across packages.
- A `@transparent` non-`mutating` getter is checked by purity analysis and
  must change no observable state, matching `readonly` functions and methods.

In generated API documentation (`zenadoc`) and IDE hover, a `@transparent`
declaration renders with a synthesized `spec ensures (result == (<expr>))`
clause and omits `@transparent`. Callers see the contract guarantee directly,
and replacing `@transparent` with an explicit `spec ensures` clause leaves
the rendered documentation identical.

When a downstream proof unfolds a `@transparent` callee, `zena-proofs.json`
hashes the callee's full normalized body so edits to that body invalidate
dependent proof records.

## 5. Expressions & Operators

### Literals

- **Numbers**: Decimal (`123`, `1_000_000`, `3.14_15`), hexadecimal (`0x1A`,
  `0xFF_FF`), binary (`0b1010_0001`), and octal (`0o755`). Single `_`
  separators may appear between adjacent digits in any numeric literal. Integer
  literals default to `i32` and floating-point literals to `f64`.
- **Strings**: `"text"` or `'text'`.
- **Template Literals**: `` `text ${expression}` `` (Backtick-delimited with
  interpolation).

### String Escape Sequences

String literals support the following escape sequences:

| Escape   | Character                                                   |
| -------- | ----------------------------------------------------------- |
| `\\`     | Backslash (`\`)                                             |
| `\n`     | Newline                                                     |
| `\r`     | Carriage return                                             |
| `\t`     | Tab                                                         |
| `\"`     | Double quote                                                |
| `\'`     | Single quote                                                |
| `\0`     | Null character                                              |
| `\uXXXX` | The UTF-16 code unit `XXXX` (four hex digits)               |
| `\u{X…}` | The code point `X…` (one to six hex digits, up to `10FFFF`) |

```zena
let message = 'Hello\nWorld'; // Contains a newline
let path = 'C:\\Users\\file'; // Escaped backslashes
let quote = 'She said "Hi"'; // Escaped double quotes
let apostrophe = "it's"; // Escaped single quote
```

A high surrogate escaped as `\uXXXX` and followed by an escaped low surrogate
is the one code point the pair encodes (`'\uD83D\uDE00'` is `'😀'`, as is
`'\u{1F600}'`); an unpaired surrogate becomes `U+FFFD`, since a `String` holds
Unicode scalar values only. A malformed Unicode escape (`\u{110000}`, `\u12`)
is kept as written, as an unknown escape is. Since Zena source files are UTF-8,
you can also include Unicode characters directly in the string.

### Strings

Strings are immutable sequences of characters.

- **Literals**: `'text'` or `"text"`.
- **Concatenation**: `+` operator.
- **Length**: `str.utf8.length` and `str.utf16.length` return the length in UTF-8 bytes and UTF-16 code units, whatever the string's own encoding; `str.isEmpty` checks for an empty string; `str.graphemes.count()` and `str.codePoints.count()` count extended grapheme clusters and Unicode scalar values in $O(n)$ time.
- **Indexing and Slicing**: Raw integer indexing (`str[0]`) is a compile-time error. Strings are indexed by `StringIndex` (`str.startIndex`, `str.endIndex`, `str.indexAfter(i)`, `str.indexBefore(i)`, `str.indexOffsetBy(i, n)`, `str.indexOf(needle)`). `str[i]` returns the grapheme cluster at `i`, and `str[start..end]`, `str[start..]`, `str[..end]`, and `str[..]` return zero-copy `String` slices.
- **Iteration and Views**: Iterating a `String` (`for (let g in str)` or `str.graphemes`) yields extended grapheme clusters as `String` slices, and `str.reverse()` reverses by grapheme clusters. `str.codePoints` iterates decoded Unicode scalar values (`i32`), `str.utf8` provides an indexed (`str.utf8[i]`) and iterable `u8` UTF-8 byte view, and `str.utf16` provides an indexed (`str.utf16[i]`) and iterable `u16` UTF-16 code unit view.

### Template Literals

Template literals are backtick-delimited strings that support embedded
expressions and preserve raw string content.

#### Basic Template Literals

```zena
let greeting = `Hello, World!`;
let multiline = `Line 1
Line 2`;
```

#### String Interpolation

Expressions can be embedded using `${}`:

```zena
let name = 'Alice';
let greeting = `Hello, ${name}!`; // "Hello, Alice!"

let a = 5;
let b = 10;
let sum = `${a} + ${b} = ${a + b}`; // "5 + 10 = 15"
```

#### Escape Sequences in Templates

Template literals support the same escape sequences as regular strings, plus:

| Escape   | Character                              |
| -------- | -------------------------------------- |
| `` \` `` | Backtick                               |
| `\$`     | Dollar sign (to prevent interpolation) |

```zena
let code = `Use \`backticks\` for templates`;
let price = `Cost: \$100`; // Prevents ${} interpolation
```

#### Tagged Template Literals

Tagged templates allow custom processing of template literals by preceding them
with a tag function:

```zena
let tag = (strings: Array<String>, values: Array<i32>): String => {
  // strings: array of string literals between expressions
  // values: array of evaluated expressions
  return strings[0];
};

let result = tag`Hello ${42} World`;
```

The tag function receives:

1. **strings**: An array of the literal string parts. This array has a `raw`
   property containing the original source strings (before escape processing).
2. **values**: An array of the interpolated expression values.

The strings array length is always `values.length + 1`.

Each interpolation is checked against the element type of the tag's second
parameter, and a value the tag cannot hold is an error at the interpolation.
A tag opts into boxing by accepting a primitive's box among its values — either
directly (`Box<i32>`) or through an interface that `Box<P>` conditionally
implements (such as `Stringable`). When an interpolation is a primitive the
tag does not take as it is, and the tag's value type accepts `Box<P>` for it,
the compiler wraps the value in `Box<P>` (and packs it into the interface if
needed). A tag that accepts no box for the type keeps the error.

```zena
type Value = String | Box<i32> | null;
let count = (strings: TemplateStringsArray, values: FixedArray<Value>): i32 =>
  values.length;

let n = 3;
let parts = count`${n} ${'items'}`;   // n crosses as a Box<i32>
```

Because `Box<T>` conditionally implements `Stringable` when `T extends
Stringable`, tags whose value type accepts `Stringable` — including `dedent`,
`dedentRaw`, and `zena:http`'s `html` — accept primitives, `String`, and custom
`Stringable` values while still rejecting non-`Stringable` classes.

**Note**: The strings array maintains identity across evaluations of the same
template expression, allowing it to be used as a cache key for expensive
one-time processing.

```zena
// Example: SQL query builder
let sql = (strings: Array<String>, values: Array<i32>): String => {
  // Build parameterized query from strings
  // Use values for parameters
  return strings[0];
};

let userId = 123;
let query = sql`SELECT * FROM users WHERE id = ${userId}`;
```

The standard library ships two tags: `dedent` from
`zena:core`, which strips the source indentation from a
multi-line literal, and `regex` from `zena:regex`, which compiles a pattern
from the raw strings so backslashes need no escaping.

```zena
let usage = dedent`
  zena build <entry>
    -o <path>   where to write the module
`;
// "zena build <entry>\n  -o <path>   where to write the module"
```

### Unary Operators

- `!` (Logical NOT) - Inverts a boolean value.
- `-` (Negation) - Negates a numeric value.

Unary operators apply to primitives only: a class cannot overload them, so a
type that needs negation names it (`value.neg()`). See [Unary
Operators](#unary-operators-1) under operator overloading.

### Binary Operators

Supported arithmetic operators for numeric types (`i32`, `u32`, `f32`, `f64`, `i64`, `u64`):

- `+` (Addition / String Concatenation / Custom via `operator +`)
- `-` (Subtraction)
- `*` (Multiplication)
- `/` (Division) - Always returns a floating-point value (`f32` or `f64`).
  Integer division is `div(a, b)` from `zena:math`.
- `%` (Modulo - integer types only) - Signed for `i32`, unsigned for `u32`.
- `**` (Exponentiation) - Right-associative (`2 ** 3 ** 2` is `2 ** (3 ** 2) = 512`), with higher precedence than multiplication.

Classes can define custom behavior for `+`, `-`, `*`, `/`, `%`, and `**` via `operator` methods. See [Operator
Overloading](#operator-overloading). Extension classes over a primitive may do
the same: the vector types in `zena:simd` define `+`, `-` and `*` as
elementwise operations over a `v128`, where `a * b` multiplies lane i by lane
i rather than forming a dot product.

Supported bitwise operators for integer types (`i32`, `u32`, `i64`, `u64`):

- `&` (Bitwise AND)
- `|` (Bitwise OR)
- `^` (Bitwise XOR)
- `<<` (Left Shift)
- `>>` (Right Shift) - Arithmetic shift (sign-extends for signed types,
  zero-fills for unsigned types)
- `>>>` (Unsigned Right Shift) - Always zero-fills (logical shift)

Classes and extension classes can also define custom behavior for `&`, `|`, `^`, `<<`, `>>`, and `>>>` via `operator` methods.

**Examples:**

```zena
// Bitwise operations
let mask = 0b1111 & 0b1010;  // 0b1010 (10)
let bits = 0b1100 | 0b0011;  // 0b1111 (15)
let flip = 0b1100 ^ 0b1010;  // 0b0110 (6)

// Shift operations
let doubled = 5 << 1;        // 10 (shift left by 1 = multiply by 2)
let halved = 10 >> 1;        // 5 (shift right by 1 = divide by 2)
let quadrupled = 3 << 2;     // 12 (shift left by 2 = multiply by 4)

// Signed vs unsigned right shift
let negative: i32 = -8;
let signExtended = negative >> 1;    // -4 (sign bit preserved)
let zeroFilled = negative >>> 1;     // 2147483644 (zero-filled)

// With unsigned types
let value: u32 = 16 as u32;
let shifted = value >> 2;    // 4 (always zero-fills for u32)
```

Operands must be of the same type, with the exception of mixing `i32` and `f32`.
**Mixing other numeric types (e.g., `i32` and `i64`) is not allowed**; you must
explicitly cast using `as`.

```zena
let a = 10;
let b = 20;
let c = a + b; // Valid
let s = 'Hello' + ' World'; // Valid (String Concatenation via operator +)
// let d = a + "string"; // Error: Type mismatch

// Unsigned example
let x: u32 = 10 as u32;
let y: u32 = 3 as u32;
let q = x / y;  // Result is 3.333... (f32)

// Mixing i32 and f32 is allowed (result is f32)
let i: i32 = 5;
let f: f32 = 2.5;
let sum = i + f; // OK, result is 7.5 (f32)

// Mixing i32 and i64 requires explicit cast
let big: i64 = 100 as i64;
// let res = i + big; // Error: Cannot mix i32 and i64
let res = (i as i64) + big; // OK
```

### Function Calls

Functions can be called using parentheses `()`.

```zena
let result = add(1, 2);
```

### Assignment

Mutable variables (declared with `var`) can be reassigned.

```zena
var x = 1;
x = 2;
```

#### Compound Assignment

Compound assignment operators combine a binary operation with assignment. They
read the current value, apply the operator with the right-hand side, and write
the result back.

- `+=` (Add and assign)
- `-=` (Subtract and assign)
- `*=` (Multiply and assign)
- `/=` (Divide and assign)
- `%=` (Modulo and assign)
- `**=` (Exponentiate and assign)
- `??=` (Nullish assign — assign if `null`)

```zena
var x = 10;
x += 5;   // x is now 15
x -= 3;   // x is now 12
x *= 2;   // x is now 24
x /= 4;   // x is now 6
x %= 4;   // x is now 2
x **= 3;  // x is now 8
```

The nullish assignment operator `??=` assigns the right-hand side only when the
left-hand side is `null`. It short-circuits: the right side is not evaluated
when the left is non-null.

```zena
var name: String? = null;
name ??= 'Anonymous';  // name is now 'Anonymous'

var value: String? = 'hello';
value ??= 'default';   // value is still 'hello'
```

Compound assignment works with variables, class fields, and array indices:

```zena
class Counter {
  var count: i32 = 0;
  increment(n: i32): void { this.count += n; }
}

let arr = fixed([10, 20, 30]);
arr[1] += 5;  // arr[1] is now 25
```

Compound assignment also works with `operator +` overloading on classes.

### Grouping

Parentheses `( )` can be used to group expressions and control precedence.

```zena
let result = (1 + 2) * 3;
```

### Comparison Operators

- `==` (Equal) - Value equality for primitives, strings, records and tuples.
  On a class, a virtual call to the operands' `operator ==` (see
  [Equality on classes](#equality-on-classes)).
- `!=` (Not Equal) - The negation of `==`.
- `===` (Strict Equal) - Checks for reference equality, bypassing custom
  `operator ==`.
- `!==` (Strict Not Equal) - Checks for reference inequality, bypassing custom
  `operator ==`.

An object is the same object however the operands hold it: as its class,
as an interface it implements, or as `anyref`. `shape === circle` is true
when `shape`, of an interface type, was assigned from `circle`.

`===` and `!==` are compile errors on record and tuple operands:
records and tuples are values with no observable identity (the
compiler is free to copy or dissolve them), so `==` is their equality
and `== null` their null test.

- `<` (Less Than) - Signed comparison for `i32`, unsigned for `u32`.
- `<=` (Less Than or Equal) - Signed comparison for `i32`, unsigned for `u32`.
- `>` (Greater Than) - Signed comparison for `i32`, unsigned for `u32`.
- `>=` (Greater Than or Equal) - Signed comparison for `i32`, unsigned for
  `u32`.

These operators return a boolean value. **Comparing `i32` and `u32` directly is
not allowed**; cast one to the other first.

### Logical Operators

- `&&` (Logical AND) - Short-circuiting AND. Returns `true` if both operands are
  `true`.
- `||` (Logical OR) - Short-circuiting OR. Returns `true` if at least one
  operand is `true`.

Operands must be of type `boolean`.

### Nullish Coalescing (`??`)

The nullish coalescing operator `??` returns its right-hand operand when the
left-hand operand is `null`, and the left-hand operand otherwise. It is a
short-circuiting operator: the right side is only evaluated if the left is
`null`.

```zena
let name: String? = null;
let display = name ?? 'Anonymous';  // 'Anonymous'

let value: String? = 'hello';
let result = value ?? 'default';    // 'hello'
```

`??` has the same precedence as `||`. Unlike JavaScript, Zena allows mixing
`??` with `||` and `&&` without parentheses.

Beyond nullable values, `??` can consume the language's other two
maybe-forms (patterns are the general way to consume them):

- **Optional record fields** — `opts.timeout ?? 30_000` reads the
  field when present, else the default. Direct access to an optional
  field stays a compile error; only the immediate left operand of
  `??` may read one.
- **Protocol inline tuples** — a two-arm
  `inline (true, V, ...) | inline (false, ...)` union (the
  `Map.get` / Result shapes) coalesces to the true
  arm's payload or the default: `m.get(key) ?? 0`. A Result-shaped
  union's error lane is discarded — `??` means "value or default,
  regardless of why"; use `if let` or `match` to observe the error.

In all three forms the right side stays lazily evaluated.

The default takes its type from whatever context types the `??` as a whole, so
a literal there does not have to spell out a type it could infer:

```zena
getTags(name: String): Array<String> {
  return this.#tags.get(name) ?? [];   // the empty literal is an Array<String>
}
```

The arms of an `if` expression and of a `match` expression are typed the same
way.

### Optional Chaining (`?.`, `?[]`, `?()`)

Optional chaining operators allow safe access to properties, elements, and
methods on values that may be `null`. If the value before the operator is
`null`, the entire chain short-circuits and evaluates to `null`.

```zena
class User {
  name: String;
  new(this.name);
  greet(): String { return `Hi, ${this.name}`; }
  log(): void {}
}

let user: User? = null;

// Property access and short-circuiting across the postfix chain
let name = user?.name;                 // null (not a runtime error)
let upper = user?.name.toUpperCase();  // null (skips .toUpperCase() when user is null)

// Index access
let items: Items? = null;
let first = items?[0];       // null

// Method call
let greeting = user?.greet(); // null
user?.log();                  // skipped when user is null

// Call of a function value
let callback: ((a: i32) => String)? = null;
let result = callback?(42);  // null
```

Calling a `void` method or function through `?.` or `?()` evaluates to `void`: it runs the call when the receiver or callee is non-null and skips it otherwise.

Optional chaining can be combined with nullish coalescing to provide defaults:

```zena
let display = user?.name ?? 'Anonymous';
```

The result type of an optional chain is `T?`, where `T` is the type of the
accessed property, element, or call result.

**Primitive results require immediate coalescence.** When `T` is a primitive
(`i32`, `f64`, `boolean`, …), the union `T | null` has no runtime
representation — primitives are not references and are never boxed — so the
chain must appear directly as the left operand of `??`:

```zena
let p: Point? = null;

let x = p?.x ?? 0;   // OK: the miss becomes the ?? arm; only i32 exists
let y = p?.x;        // error: optional access to a primitive requires
                     //        immediate coalescence
```

This guarantees `primitive | null` never flows into a variable, field,
parameter, or return value. Reference-typed results are unaffected.

### Operator Precedence

Operators are listed from highest to lowest precedence:

1. Unary (`!`, `-`)
2. Multiplicative (`*`, `/`, `%`)
3. Additive (`+`, `-`)
4. Shift (`<<`, `>>`, `>>>`)
5. Range (`..`)
6. Comparison (`<`, `<=`, `>`, `>=`)
7. Equality (`==`, `!=`, `===`, `!==`)
8. Bitwise AND (`&`)
9. Bitwise XOR (`^`)
10. Bitwise OR (`|`)
11. Logical AND (`&&`)
12. Logical OR / Nullish Coalescing (`||`, `??`)
13. Pipeline (`|>`)
14. Assignment (`=`, `+=`, `-=`, `*=`, `/=`, `%=`)

Operators at the same precedence level are left-associative (evaluated
left-to-right).

```zena
let x = 2 + 3 * 4;      // 2 + (3 * 4) = 14
let y = 8 << 1 + 1;     // 8 << (1 + 1) = 8 << 2 = 32
let z = 5 & 3 == 1;     // Type error: Cannot mix integer and boolean
let w = (5 & 3) == 1;   // OK: (5 & 3) == 1 -> 1 == 1 -> true
```

### Range Operators

Range operators create range objects that represent sequences of indices. They
are primarily used for array slicing and iteration. The range operator is `..`
(two dots).

Each form of range is its own class, and `Range` is the sealed class over
all four (see [Range Type](#range-type)). All five are in the prelude.

#### Bounded Range: `a..b`

Creates a half-open range `[a, b)` that includes `a` but excludes `b`.

```zena
let r = 1..10;  // BoundedRange from 1 to 10 (exclusive)
// Represents indices: 1, 2, 3, 4, 5, 6, 7, 8, 9
```

A `BoundedRange` is `Iterable<i32>`, so `for (let i in 1..10)` visits those
same numbers. `FromRange` is iterable too. See
[For-In Statement](#for-in-statement).

#### From Range: `a..`

Creates a range from `a` to the end of a collection.

```zena
let r = 5..;  // FromRange starting at 5
// When used with an array, goes from index 5 to the end
```

#### To Range: `..b`

Creates a range from the beginning to `b` (exclusive).

```zena
let r = ..10;  // ToRange from 0 to 10 (exclusive)
// Represents indices: 0, 1, 2, 3, 4, 5, 6, 7, 8, 9
```

#### Full Range: `..`

Creates a range representing all elements.

```zena
let r = ..;  // FullRange (all elements)
```

#### Range Type

`Range<T = i32>` is a generic sealed class whose variants are the four range
classes (`BoundedRange<T = i32>`, `FromRange<T = i32>`, `ToRange<T = i32>`,
`FullRange<T = i32>`). Unparameterized mentions (`Range`, `BoundedRange`, etc.)
default to `T = i32`:

```zena
sealed class Range<T = i32> {
  case BoundedRange, FromRange, ToRange, FullRange

  abstract bounds(length: T): inline (T, T);
  abstract contains(value: T): boolean;
}
```

A parameter typed `Range<T>` accepts any range of `T`, and a `match` over one
is checked for exhaustiveness like any sealed class. `bounds(length)` gives the
start and end a range covers in a sequence of `length` elements: a range with
no start starts at 0, and one with no end ends at `length`. `contains(value)`
tests whether `value` falls within the half-open interval.

```zena
let r: Range = 3..;
let (start, end) = r.bounds(10);  // (3, 10)

let unit = 0.0..1.0;              // BoundedRange<f64>
unit.contains(0.5);               // true
unit.contains(1.0);               // false
```

Arrays take any `i32` range through one operator, `operator [](r: Range)`,
which returns a copy of those elements with the bounds clamped to the array:

```zena
let xs = [1, 2, 3, 4, 5];
xs[1..3];  // [2, 3]
let r: Range = ..2;
xs[r];     // [1, 2]
```

**Note**: Range bounds may be any numeric type (`i32`, `i64`, `f32`, `f64`,
etc.) or `StringIndex` (producing `BoundedRange<T>`, `FromRange<T>`, or
`ToRange<T>`, subclasses of `Range<T>`). Only `i32` ranges (`BoundedRange<i32>`
and `FromRange<i32>`) are iterable in `for-in` loops. Ranges with arithmetic
expressions are evaluated at creation time:

```zena
let start = 5;
let end = 10;
let r = start..end;           // BoundedRange(5, 10)
let r2 = (x + 1)..(y * 2);    // Expressions evaluated before range creation
```

### Pipeline Operator

The pipeline operator `|>` enables fluent data transformation chains by passing
the result of one expression as input to the next. The piped value is accessed
via the placeholder `$`.

```zena
// Without pipeline - hard to read (inside-out)
let result = validate(transform(normalize(parse(data)), options), schema);

// With pipeline - read left-to-right
let result = data |> parse($) |> normalize($) |> transform($, options) |> validate($, schema);
```

#### Syntax

The left-hand side is evaluated first, and its result becomes available to the
right-hand side via `$`:

```zena
expression |> expression  // $ refers to the left expression's result
```

Pipelines can be chained:

```zena
a |> f($) |> g($) |> h($)  // ((a |> f($)) |> g($)) |> h($)
```

#### Placeholder (`$`)

The placeholder `$` refers to the piped value. It can be used multiple times in
the right-hand side:

```zena
// Use $ multiple times
10 |> $ + $  // 20

// With other arguments
data |> process($, config) |> validate($)
```

`$` is only valid inside the right-hand side of a pipeline expression. Using it
elsewhere is a compile-time error:

```zena
let x = $;  // Error: '$' can only be used inside a pipeline expression
```

#### With Tuple Indexing

When the piped value is an inline tuple (e.g., from a multi-return function),
use tuple indexing to access elements:

```zena
// getNames() returns (String, String)
person.getNames() |> formatFullName($[0], $[1])
```

#### Precedence

The pipeline operator has very low precedence, below assignment but above comma:

```zena
let result = data |> transform($) |> validate($);  // Works as expected
```

#### With Method Calls

Pipeline works naturally with method calls on the piped value:

```zena
text |> $.trim() |> $.toUpperCase() |> $.split(' ')
```

Though for pure method chaining, regular `.` syntax may be clearer:

```zena
text.trim().toUpperCase().split(' ')
```

Pipelines are most useful when mixing functions and methods, or when passing the
value as an argument to functions.

## 6. Control Flow

### Optional Semicolons

Semicolons are generally required to terminate statements. However, for
block-ended expressions (`if`, `match`, `try`) used as standalone statements,
the trailing semicolon is optional.

```zena
// Optional semicolon
if (x) { ... } else { ... }

match (x) {
  case 1: ...
}

try {
  ...
} catch {
  ...
}
```

**Note**: When these expressions are used as part of another statement (e.g.,
variable declaration, return statement), the semicolon is still required.

```zena
// Required semicolon
let x = if (cond) 1 else 2;
return match (x) { ... };
```

### Blocks

A block statement groups zero or more statements within curly braces `{}`.
Blocks introduce a new **lexical scope**. Variables declared within a block are
only accessible within that block and any nested blocks.

```zena
let outer = 1;
{
  let inner = 2;
  // outer and inner are visible
}
// inner is not visible here
```

### If Statement

Zena supports `if` and `else` for conditional execution.

```zena
if (condition) {
  // consequent
} else {
  // alternate
}
```

### If Expression

Like Rust, Zena's `if/else` can be used as an expression. Each block evaluates
to the value of its last expression. When used as an expression, the `else`
clause is required.

```zena
// Simple if expression
let x = if (condition) 1 else 2;

// With block bodies - the last expression is the value
let y = if (a > b) {
  let temp = a * 2;
  temp + 1
} else {
  b
};

// Chained else-if
let sign = if (n < 0) {
  -1
} else if (n == 0) {
  0
} else {
  1
};

// As function body
let max = (a: i32, b: i32) => if (a > b) a else b;
```

**Key differences from if statements:**

- When used as an expression, `else` is required
- Block bodies don't need semicolons after the final expression
- Both branches must produce compatible types

### While Statement

Zena supports `while` loops.

```zena
while (condition) {
  // body
}
```

### Let-Pattern Conditions

Both `if` and `while` statements support let-pattern conditions, which combine
pattern matching with control flow. The pattern variables are only in scope
inside the statement body.

```zena
// With if - execute body only if pattern matches
if (let (true, value) = maybeGetValue()) {
  // value is in scope here
  console.log(value);
}
// value is NOT in scope here

// With while - iterate while pattern matches
while (let (1, item, _) = iterator.next()) {
  // Process item
  console.log(item);
}
```

This is particularly useful for iterating over discriminated union iterators:

```zena
class Counter {
  var value: i32 = 0;

  next(): Step<i32> {
    this.value = this.value + 1;
    if (this.value <= 3) {
      return (1, this.value, _);
    }
    return (0, _, _);
  }
}

let counter = new Counter();
var sum = 0;
while (let (1, v, _) = counter.next()) {
  sum = sum + v;
}
// sum = 6 (1 + 2 + 3)
```

### For Statement

Zena supports C-style `for` loops. The loop variable must be declared with `var`
since it is mutable.

```zena
for (var i = 0; i < 10; i = i + 1) {
  // body
}
```

The `for` statement consists of three optional parts:

- **init**: A variable declaration or expression, executed once before the loop
  starts.
- **test**: A boolean expression evaluated before each iteration. If false, the
  loop exits.
- **update**: An expression executed after each iteration.

Any of these parts can be omitted:

```zena
// Infinite loop (test omitted)
for (;;) {
  // Use return or break to exit
}

// Init omitted
var i = 0;
for (; i < 10; i = i + 1) {
  // ...
}

// Update omitted (increment in body)
for (var i = 0; i < 10; ) {
  i = i + 1;
}
```

### For-In Statement

The `for-in` loop iterates over collections that implement the `Iterable<T>`
interface.

```zena
let arr = [10, 20, 30];
var sum = 0;
for (let x in arr) {
  sum = sum + x;
}
// sum == 60
```

The iterable expression must implement `Iterable<T>`:

```zena
// Works with FixedArray (implements Iterable)
let numbers = [1, 2, 3, 4, 5];
for (let n in numbers) {
  console.log(n);
}

// Works with any class implementing Iterable<T>
class Counter with IterableUtils<i32> implements Iterable<i32> {
  #max: i32;

  new(max: i32) : #max = max;

  [Iterable.iterator](): Iterator<i32> {
    return new CounterIterator(this.#max);
  }
}

let counter = new Counter(5);
for (let n in counter) {
  console.log(n);  // Prints 1, 2, 3, 4, 5
}
```

A bounded range `a..b` and a from range `a..` are `Iterable<i32>`. Iterating one
counts up from `a`, so a range is the usual way to write a counting loop:

```zena
var sum = 0;
for (let i in 0..n) {
  sum += i;  // i = 0, 1, ..., n - 1
}
```

This compiles to the same WebAssembly as `for (var i = 0; i < n; i += 1)`: no
range object is made when the range is written in the loop header. The bounds
are evaluated once, before the first iteration. A range whose end is at or
before its start runs no iterations.

`a..` has no end, so the loop runs until something leaves it. If nothing does,
it stops after `i` reaches the largest `i32`, 2147483647, instead of wrapping
around to negative numbers. `..b` and `..` are not iterable, because they have
no start to count from.

A `for` accepts only synchronous iteration: arrays, `Iterator<T>` and
`Iterable<T>`. Over an `AsyncIterator<T>` or `AsyncIterable<T>` (from
`zena:async`) it is a compile error, since the loop never waits for a
value. Inside an `async` function, `for await` accepts both, and waits
whenever the iterator reports that a value is still coming:

```zena
let total = async (source: AsyncIterable<i32>): Future<i32> => {
  var sum = 0;
  for await (let x in source) {
    sum += x;
  }
  return sum;
};
```

A synchronous consumer of an asynchronous source wraps it in
`requireSync` (an `AsyncIterable<T>` as an `Iterable<T>`) or
`requireSyncIterator` (an `AsyncIterator<T>` as an `Iterator<T>`). The
wrapper passes values through and throws `AsyncInSyncIteration` when a
value is not available yet:

```zena
for (let x in requireSync(source)) {
  sum += x;  // throws if `source` ever reports a pending value
}
```

The loop variable is immutable (`let`) and scoped to the loop body. `break` and
`continue` work as expected:

```zena
let arr = [1, 2, 3, 4, 5];
var sum = 0;

for (let x in arr) {
  if (x == 3) {
    continue;  // Skip 3
  }
  if (x > 4) {
    break;  // Stop at 5
  }
  sum = sum + x;
}
// sum == 7 (1 + 2 + 4)
```

### Break and Continue Statements

The `break` statement exits the innermost enclosing loop immediately.

```zena
var i = 0;
while (true) {
  if (i >= 10) {
    break;  // Exit the loop
  }
  i = i + 1;
}
// i == 10
```

The `continue` statement skips the rest of the current iteration and proceeds to
the next iteration. In a `while` loop, this jumps to the condition check. In a
`for` loop, this executes the update expression first, then checks the
condition.

```zena
var sum = 0;
for (var i = 0; i < 10; i = i + 1) {
  if (i - ((i / 2) as i32) * 2 == 0) {
    continue;  // Skip even numbers
  }
  sum = sum + i;
}
// sum == 25 (1 + 3 + 5 + 7 + 9)
```

Both `break` and `continue` apply only to the innermost loop:

```zena
var count = 0;
var i = 0;
while (i < 3) {
  var j = 0;
  while (j < 5) {
    j = j + 1;
    if (j == 3) {
      break;  // Only exits inner loop
    }
    count = count + 1;
  }
  i = i + 1;
}
// count == 6 (2 iterations per outer loop × 3 outer loops)
```

A loop whose condition is the literal `true`, or a `for` loop with no
condition, never finishes unless a `break` in its body leaves it. With no such
`break`, the only ways out are `return` and `throw`, so nothing needs to follow
the loop, and code after it is unreachable:

```zena
let firstSquareAbove = (limit: i32): i32 => {
  var i = 0;
  while (true) {
    if (i * i > limit) {
      return i;
    }
    i = i + 1;
  }
  // No return needed here.
};
```

### Match Expression

Zena supports pattern matching using the `match` expression.

```zena
let x = 1;
let result = match (x) {
  case 1: "one"
  case 2: "two"
  case _: "other"
};
```

#### Patterns

- **Literals**: Match exact values.

  ```zena
  case 1: ...
  case 'hello': ...
  case true: ...
  case null: ...
  ```

- **Bindings**: `let` (or `var`) binds the matched value to a new variable.

  ```zena
  case let x: x + 1
  ```

- **Type patterns**: A bare name matches instances of the class it names.

  ```zena
  case Circle: ... // matches any Circle
  ```

- **Wildcard**: `_` matches any value without binding.

  ```zena
  case _: ...
  ```

- **Class Patterns**: Match class instances and destructure fields.

  ```zena
  case let Point { x: 0, y }: ... // Matches Point with x=0, binds y
  ```

  A class pattern can name an instantiation of a generic class, with or
  without a field list. It matches instances of that instantiation, as
  `value is Box<f64>` does, and binds fields at its type arguments.

  ```zena
  match (value) {
    case Box<f64> as b: b.value
    case Box<String> { value }: value.length
    case Pair<i32, String> { first }: first
  }
  ```

  Without type arguments, a generic class takes them from the type of the
  matched value, through the supertypes the class extends:

  ```zena
  sealed class Either<L, R> {
    case Left, Right
  }
  final class Left<L, R>(value: L) extends Either<L, R>
  final class Right<L, R>(value: R) extends Either<L, R>

  let size = (e: Either<i32, String>) => match (e) {
    case Left { value }: value         // Left<i32, String>: value is an i32
    case Right { value }: value.length // Right<i32, String>
  };
  ```

  When the matched type leaves a type argument open (an `anyref`, or a
  union holding `Box<i32>` and `Box<String>`), the pattern has to write
  them, and leaving them out is an error. Exhaustiveness counts each
  instantiation separately: `case Box<i32>` does not cover a
  `Box<String>`.

- **Record Patterns**: Match records and destructure fields.

  ```zena
  case let { a: 1, b }: ...
  ```

  Shorthand fields bind, exactly like `let { a, b } = record` destructuring: in
  `case { a: 1, b }` the `b` introduces a new variable holding the record's `b`
  field. Use `as` to bind a field under a different name.

  ```zena
  match (record) {
    case { a: 1, b }: b          // binds `b` to record.b
    case { a as first }: first   // binds record.a as `first`
  }
  ```

- **Tuple Patterns**: Match tuples and destructure elements.

  ```zena
  case let (1, x): ...
  ```

- **Logical Patterns**: Combine patterns using `|` (OR) and `&` (AND).

  ```zena
  case 1 | 2: ... // Matches 1 or 2
  case let Point { x } & { y }: ... // Matches Point and binds x and y
  ```

Patterns can be nested.

```zena
case let Point { x: 0, y: (1, z) }: ...
```

#### Names in Patterns

Whether a name in a pattern _binds_ a new variable or _refers_ to something
that already exists is decided syntactically, by the enclosing `let`/`var` —
never by whether the name happens to resolve.

- Under a `let` or `var`, every name in the pattern binds. `let` distributes
  into nested patterns, so `case let Point { x, y }` binds both `x` and `y`.
- Otherwise a bare name is a reference: it must name a class, and it matches
  instances of that class. A name that resolves to nothing is an error.
- Shorthand fields (`{ x }`) always bind, since they are destructuring; use
  `as` to bind a field under a different name.

This is why a mistyped variant name is reported instead of quietly becoming a
catch-all:

```zena
match (shape) {
  case Circle: "circle"
  case Squre:  "square" // Error: 'Squre' does not name a class. Did you mean 'Square'?
}
```

Zena deliberately does not follow Rust in using capitalization to decide
binder-versus-matcher. Making the decision depend on a naming convention means
a name that is merely misspelled still parses as a valid binding; making it
depend on the explicit `let`/`var` (as Swift does) means every unresolved name
is a diagnosable error.

There is no pattern that compares against an existing variable's _value_. Use a
guard instead:

```zena
match (x) {
  case let n if n == expected: "matched"
  case _: "other"
}
```

#### Guard Patterns

Match cases can include an optional guard expression using `if`. The guard is a
boolean expression that must evaluate to `true` for the case to match. The guard
can reference variables bound in the pattern.

```zena
match (x) {
  case let i if i > 10: "greater than 10"
  case let i if i < 0: "negative"
  case _: "between 0 and 10"
}
```

#### Block Cases

Match cases can contain a block of statements. The value of the block is the
value of the last expression.

```zena
match (x) {
  case 1: {
    let result = x * 2;
    result + 1
  }
  case _: 0
}
```

#### Exhaustiveness CheckingMatch expressions must be exhaustive, meaning they must cover all possible values of the discriminant type. If the compiler detects that some values are not covered, it will report an error.

```zena
type T = 1 | 2;
let x: T = 1;

// Error: Non-exhaustive match. Remaining type: 2
match (x) {
  case 1: "one"
}

// OK
match (x) {
  case 1: "one"
  case 2: "two"
}
```

You can use a wildcard pattern `_` or a variable pattern to cover all remaining
cases.

```zena
match (x) {
  case 1: "one"
  case _: "other"
}
```

The compiler also checks for unreachable cases. If a case appears after a
pattern that covers all remaining possibilities (like a wildcard), it is flagged
as unreachable.

## 7. Classes and Objects

Zena supports object-oriented programming with classes.

### Class Declaration

Classes are declared using the `class` keyword.

```zena
class Point {
  x: i32;       // Immutable field (default)
  var y: i32;   // Mutable field

  new(this.x, this.y);

  moveY(dy: i32) {
    this.y = this.y + dy;  // OK - y is mutable
    // this.x = 0;         // Error - x is immutable
  }
}
```

### Field Mutability

Fields are **immutable by default**. Use `var` to make a field mutable. The
`let` modifier is accepted but redundant — bare fields are already immutable.
Field types can be inferred from their initializer expression.

### Nullable Fields

A field that may hold `null` is declared with a nullable type. Such a field
needs no initializer and no constructor assignment — reference fields default
to `null`:

```zena
class TreeNode {
  value: i32;
  var left: TreeNode?;
  var right: TreeNode?;

  new(this.value);
}
```

Fields themselves cannot be marked optional: `bar?: Bar` is an error. `?`
after a name means "may be absent" (as on record properties),
and a constructed object's fields are never absent. Nullable fields work in
classes, interfaces, and mixins:

```zena
interface Container {
  child: Element?;       // OK: reference type
  // count: i32?;        // Error: primitives cannot be null
}

mixin Linkable {
  var next: Node?;
}
```

### Case Classes

A class with a parameter list after its name is a **case class** — a concise
declaration that auto-generates fields, a constructor, `operator ==`, and
`hashCode()`:

```zena
class Point(x: f64, y: f64)
```

This desugars to a class with immutable fields and a constructor that assigns
each parameter to the corresponding field.

**Case classes are implicitly final** — they cannot be extended by other
classes. This ensures the correctness of auto-generated equality (which uses
exact type identity) and enables WASM `sub final` optimization.

`operator ==` and `hashCode()` are generated together, and neither is
generated when the case class inherits either one from its base class. The
base's pair is then the equality of the whole hierarchy, which keeps `==` and
`hashCode()` in agreement: a base that hashes by identity and cases that
compared structurally would put equal objects in different hash buckets.

```zena
sealed class Ty implements Hashable {
  uid: i32 = nextUid();
  operator ==(other: Ty): boolean { return this === other; }
  hashCode(): i32 { return this.uid; }

  case Pair(a: i32, b: i32)
}

new Pair(1, 2) == new Pair(1, 2); // false: Ty's identity equality
```

Case classes can also have a body
for additional members:

```zena
class Point(x: f64, y: f64) {
  distance(): f64 { return sqrt(x * x + y * y); }
}
```

#### Writing your own `==` and `hashCode()`

A case class body can declare `operator ==` and `hashCode()` itself, and then
neither is generated. It declares both or neither: a body that declares only
one is a compile error, since the generated other half would disagree with it
and put values the written `==` calls equal in different hash buckets. A case
class that declares both is still `Hashable` and `Equatable` without an
`implements` clause.

The generated pair is equivalent to this hand-written one, which is the place
to start from when changing it:

```zena
import { hash } from 'zena:core';

class Line(from: Pos, label: (i32, String), note: String? = null) {
  operator ==(other: Line): boolean {
    return this.from == other.from && this.label == other.label &&
        this.note == other.note;
  }

  hashCode(): i32 {
    var h = hash(this.from);
    h = h * 31 + hash(this.label);
    let note = this.note;
    h = h * 31 + (if (note == null) 0 else hash(note));
    return h;
  }
}
```

- `==` compares each field with `==`: numbers by value, Strings by content,
  records and tuples by their fields, and classes through their own
  `operator ==`, which is identity for a class that declares none.
- `hashCode()` starts from the first field's `hash()` and folds in the rest in
  declaration order, as `h * 31 + hash(field)`. A case class with no fields
  hashes to 0.
- `hash()` takes no nullable value, so a nullable field hashes null as 0
  explicitly.
- A field whose type has no hash, such as a class without `hashCode()`, an
  array or a function, adds 0.

#### Mutable fields

By default, case class parameters become immutable fields. Use `var` for
mutable fields:

```zena
class Counter(name: String, var count: i32)
// name is immutable, count is mutable
```

#### Default parameter values

Case class parameters can specify a default value with `=`, allowing trailing
arguments to be omitted in `new` calls:

```zena
class Node(value: i32, label: String? = null, weight: i32 = 1)

let a = new Node(1);          // label is null, weight is 1
let b = new Node(1, 'hello'); // label is 'hello', weight is 1
```

Default values and `var` can be combined:

```zena
class Config(name: String, var cache: Cache? = null)
```

#### Generic case classes

```zena
class Pair<A, B>(first: A, second: B)
class Box<T>(value: T)
```

#### Inheritance

Case classes support `extends`, `with`, and `implements`:

```zena
class Binary(left: Expr, right: Expr) extends Expr
class Event(name: String) with Timestamped implements Hashable
```

The class body is optional when there are no additional members.

```zena
class User {
  id: i32;                    // Immutable (default)
  let created: i64;           // Immutable (explicit, same as bare)
  var email: String;          // Mutable
  var(#phone) phone: String;  // Mutable with private setter
}
```

| Syntax                  | Getter | Setter            | Mutability |
| ----------------------- | ------ | ----------------- | ---------- |
| `name: Type`            | Public | None              | Immutable  |
| `let name: Type`        | Public | None              | Immutable  |
| `var name: Type`        | Public | Public            | Mutable    |
| `var(#name) name: Type` | Public | Private (`#name`) | Mutable    |

A constructor's body cannot assign a field declared without `var`. Set such a
field with a `this.` parameter, with its own initializer, or in an
[initializer list](#initializer-lists).

#### Private Setters

The `var(#name)` syntax creates a field that is publicly readable but only
writable via the private name:

```zena
class Counter {
  var(#count) count: i32 = 0;

  increment() {
    this.#count = this.count + 1;  // Write via #count
  }
}

let c = new Counter();
let n = c.count;  // OK - reading is public
c.count = 5;      // Error - no public setter
```

### Initializer Lists

For immutable fields that need constructor parameters, use Dart-style initializer
lists. Expressions in the initializer list cannot reference `this`:

```zena
class Point {
  let x: i32;
  let y: i32;

  // Initializer list before the body
  new(x: i32, y: i32) : x = x, y = y { }
}

class Rectangle {
  let width: i32;
  let height: i32;
  let area: i32;

  // Can compute values from parameters
  new(w: i32, h: i32) : width = w, height = h, area = w * h { }
}
```

Initializer list expressions can reference:

- Constructor parameters
- Earlier fields in the initializer list (by bare name)

They **cannot** reference `this` because the object doesn't exist yet.

#### Derived Classes

For derived classes, `super()` must appear as the **last** entry in the initializer list:

```zena
class Point3D extends Point {
  let z: i32;

  // Initialize z, then call super
  new(x: i32, y: i32, this.z) : super(x, y) {
    // Body runs after super(), full this access
  }
}
```

This ensures subclass fields are initialized before the superclass constructor runs,
preventing uninitialized field access if the superclass calls virtual methods.

The arguments to `super()` are checked against the superclass
constructor exactly like a `new` expression's: arity and argument types
are enforced, and trailing parameters with defaults may be omitted:

```zena
class Base {
  a: i32;
  b: i32;
  new(this.a, this.b = 7);
}

class Derived extends Base {
  new() : super(1);   // b defaults to 7
}
```

#### Restrictions

- Only actual fields can be initialized (not setters/accessors)
- `super()` is required for derived classes and must be last
- Private fields use `#` prefix: `new(x: i32) : #field = x { }`

#### Semicolon Body

Constructors with no body logic can use a semicolon instead of `{}`:

```zena
class Point {
  let x: i32;
  let y: i32;
  new(x: i32, y: i32) : x = x, y = y;
}
```

A class whose fields all have initializers, or that has no fields, gets a
constructor with no parameters; don't write an empty one.

#### `this.` Constructor Parameters

For the common pattern of constructor parameters that directly assign to fields,
use Dart-style `this.field` (or `this.#field` for private fields) parameters.
The type is inferred from the field declaration:

```zena
class Point {
  let x: i32;
  let #y: i32;
  new(this.x, this.#y);
}
```

This is equivalent to:

```zena
class Point {
  let x: i32;
  let #y: i32;
  new(x: i32, y: i32) : x = x, #y = y;
}
```

`this.` parameters can be mixed with regular parameters and explicit initializer lists:

```zena
class Rect {
  width: i32;
  height: i32;
  new(this.width, this.height, scale: i32)
    : width = width * scale, height = height * scale {}
}
```

When combined with an explicit initializer list, the `this.` assignments are applied
first, then the explicit initializer list entries (which can override them).

Private fields use the same `this.#field` shorthand:

```zena
class Grid {
  rows: i32;
  cols: i32;
  #cells: Array<i32>;
  new(this.rows, this.cols, this.#cells);
}
```

### Named Constructors

Classes can declare multiple constructors by providing a name after `new`:

```zena
class Point {
  x: i32;
  y: i32;

  new(this.x, this.y);

  new origin()
    : x = 0, y = 0;

  new fromX(x: i32)
    : x = x, y = 0;
}
```

Call named constructors with `new ClassName.constructorName(...)`:

```zena
let p1 = new Point.origin();
let p2 = new Point.fromX(10);
```

Named constructors also support private names (`#name`) and symbol names (`[name]`):

```zena
symbol fromByteArray;

class String {
  new #fromBytes(data: ByteArray) { ... }
  new [fromByteArray](data: ByteArray) { ... }
}

let s1 = new String.[fromByteArray](bytes);
```

#### Calling Super Constructors

A derived class can call a named superclass constructor using `super.name(...)` in its initializer list:

```zena
class Base {
  x: i32;
  new fromInt(this.x);
}

class Derived extends Base {
  y: i32;
  new(v: i32, this.y)
    : super.fromInt(v);
}
```

#### Namespace and Default Constructor Rules

Named constructors share the class namespace with static members. Declaring a static member and a named constructor with the same name on the same class is an error:

```zena
class Foo {
  static fromBar() { }
  new fromBar() { } // Error: collision with static method
}
```

If a class defines at least one named constructor and no explicit default constructor (`new(...)`), the compiler does not synthesize a default constructor:

```zena
class OnlyNamed {
  x: i32;
  new fromInt(this.x);
}

let a = new OnlyNamed.fromInt(10); // OK
let b = new OnlyNamed();            // Error: class 'OnlyNamed' has no default constructor
```

### Interface Constructors

An interface can declare constructors too. An interface has no fields and
no instances of its own, so an interface constructor is a factory: its body
returns an instance of some class that implements the interface. The
expression `new Shape()` then has the interface type, and the caller never
names the implementing class:

```zena
interface Shape {
  new() {
    return new Circle(1);
  }

  new square(side: i32) {
    return new Square(side);
  }

  area(): i32;
}

class Circle implements Shape {
  radius: i32;
  new(this.radius);
  area(): i32 { return 3 * this.radius * this.radius; }
}

class Square implements Shape {
  side: i32;
  new(this.side);
  area(): i32 { return this.side * this.side; }
}

let a: Shape = new Shape();        // a Circle, typed as Shape
let b = new Shape.square(3);       // a Square, typed as Shape
```

The standard library uses this for its collection interfaces: `new Map()`
builds a `HashMap`, `new Map.ordered()` an `OrderedHashMap`, `new Set()` a
`HashSet`, `new Array()` a `GrowableArray`, and `new Array.fixed(n, value)`
a `FixedArray`.

A generic interface's constructors see its type parameters. The type
arguments are written at the call, or inferred from the constructor's own
parameters, exactly as for a generic class:

```zena
interface Stack<T> {
  new() {
    return new ListStack<T>();
  }

  new withFirst(first: T) {
    let s = new ListStack<T>();
    s.push(first);
    return s;
  }

  push(value: T): void;
  pop(): T;
}

let s = new Stack<i32>();          // Stack<i32>
let t = new Stack.withFirst(20);   // Stack<i32>, T inferred from the argument
```

The rules that follow from "a factory with no class behind it":

- The body must return a value assignable to the interface, on every path.
  A body-less `new bare();` is an empty body and is rejected for the same
  reason.
- The result type is the interface unless the constructor declares a
  narrower one: `new(): GrowableArray<T>` on `Array<T>` gives the caller the
  class's full API (`push`, and so on) while `Array<T>` itself is the
  read-only view. A declared type must still be an instance of the
  interface.
- There is no initializer list, no `super(...)` call, no `this.` parameter,
  and no `this` in the body.
- A constructor may restate the interface's type parameters with tighter
  bounds, when its body needs more of them than the interface asks. `Map<K,
V>` asks nothing of `K`, but the hash table `new Map()` builds needs it to
  be `Hashable`:

  ```zena
  interface Map<K, V> extends Iterable<MapEntry<K, V>> {
    new<K extends Hashable, V>(capacity: i32 = 16) {
      return new HashMap<K, V>(capacity);
    }
    // ...
  }

  let m = new Map<String, i32>();  // OK: String is Hashable
  let n = new Map<Opaque, i32>();  // Error: 'Opaque' does not satisfy constraint 'Hashable'
  ```

  The restatement names the interface's parameters, all of them and in
  order; the bounds are checked at each `new`, and inside the body the
  parameters carry them.

- Constructors are not inherited: `interface MutableArray<T> extends Array<T>`
  does not get `new MutableArray()` from `Array`.
- Default parameter values work as they do on class constructors.
- The interface declaring the constructor imports the class it builds, and
  that class's module usually imports the interface back. That import cycle
  is fine: classes and interfaces may cross one (see
  `docs/design/import-cycles.md`).

Implementing classes owe nothing to an interface constructor. It is a
convenience of the interface, the way a named constructor is a convenience
of its class. (Static members that every implementing class must provide
are a different, future feature; see `docs/design/classes.md` §11.)

### Sealed Classes

A `sealed` class restricts which classes can extend it. All variants must be
declared in the same source file using `case` declarations inside the class body.

Sealed classes are implicitly abstract — they cannot be instantiated directly,
only their variants can:

```zena
sealed class Shape {
  case Circle(radius: i32)
  case Rect(width: i32, height: i32)
}

let s: Shape = new Circle(5); // OK
// new Shape() would be an error — sealed classes are abstract
```

Each `case` declaration creates a subclass with the specified fields. Variants
can also be declared without fields (**unit variants**):

```zena
sealed class Color {
  case Red, Green, Blue
}
```

Unit variants are allocated as singletons — multiple calls to `new Red()`
return the same instance.

Instances are created with `new`:

```zena
let s: Shape = new Circle(5);
let c: Color = new Green();
```

#### Exhaustive pattern matching

Match expressions on sealed class types must cover all variants:

```zena
let area = match (s) {
  case let Circle { radius as r }: r * r * 3
  case let Rect { width as w, height as h }: w * h
};
```

Unit variants use identifier patterns:

```zena
let name = match (c) {
  case Red: "red"
  case Green: "green"
  case Blue: "blue"
};
```

#### Distributed variants

Variants can also be declared as separate classes that extend the sealed base.
These must still be listed in the sealed class's `case` declaration:

```zena
sealed class Expr {
  case Add, Lit
}

class Add(left: Expr, right: Expr) extends Expr
class Lit(value: i32) extends Expr
```

A distributed variant can itself be a sealed class, enabling nested sum types
(sum of sums):

```zena
sealed class Node {
  case Expr, Stmt
}

sealed class Expr extends Node {
  case Binary, Literal
}
```

Only classes named in the `case` declaration may extend a `sealed` class.

#### Abstract fields

Sealed and abstract classes can declare `abstract` fields. An abstract field
has no storage in the base class — subclasses must provide a concrete field
or case parameter with the same name and type:

```zena
sealed class Node {
  case Binary, Literal
  abstract loc: i32;
}

class Binary(left: Node, right: Node, loc: i32) extends Node
class Literal(value: i32, loc: i32) extends Node
```

The abstract field generates a virtual getter in the base class vtable,
so it can be accessed polymorphically:

```zena
let getLoc = (n: Node): i32 => n.loc;  // dispatches via vtable
```

Abstract fields can also be satisfied by regular fields in non-case subclasses:

```zena
abstract class Base {
  abstract id: i32;
}

class Derived extends Base {
  id: i32;
  new(this.id) : super();
}
```

### Generic Classes

Classes can be generic by specifying type parameters:

```zena
class Box<T> {
  value: T;

  new(this.value);

  getValue(): T {
    return this.value;
  }
}

let b = new Box<i32>(42);
```

Generic type parameters can be constrained using the `extends` keyword:

```zena
class Animal {
  name: String;
  new(this.name);
}

class Zoo<T extends Animal> {
  animals: ImmutableArray<T>;

  new() : animals = [];
}
```

Multiple type parameters can have constraints that reference other type parameters:

```zena
class Container<T extends Box<V>, V> {
  item: T;

  new(this.item);
}
```

#### A slot that may be empty

`T | null` is not a type when `T` may be a primitive (see "Constraints"
under "Union Types"). A field for a `T` the object may not have yet is a
`WithDefault<T>` from `zena:core`: `T` itself at a primitive and
`T | null` at a reference. `defaultValue<T>()` is its empty value, zero or
null; a `T` fills it; and `as T` reads it back, failing on an empty slot
at a non-null reference `T`. Nothing is boxed.

```zena
import {WithDefault, defaultValue} from 'zena:core';

class Cell<T> {
  var #value: WithDefault<T> = defaultValue<T>();
  set(value: T): void {
    this.#value = value;
  }
  get(): T {
    return this.#value as T;
  }
}
```

`isFirstClass<T>()`, also from `zena:core`, is a constant in each
specialization: false where `T` may be an owner, a borrow or a value
holding one, true elsewhere. A `scoped T` class branches on it for
behavior only one kind of instantiation needs, and the other branch is
compiled away.

### Conditional Conformance

A generic class can declare `when` blocks inside its body to implement interfaces or expose methods only on specializations whose type arguments satisfy additional constraints:

```zena
import { equals, hash } from 'zena:core';

class Wrapper<T> {
  value: T;
  new(this.value);

  when (T extends Stringable) implements Stringable {
    [Stringable.toString](): String {
      return toString(this.value);
    }
  }

  when (T extends Equatable) implements Equatable {
    operator ==(other: Wrapper<T>): boolean {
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

- `when` is a contextual keyword inside class bodies. Multiple constraints are separated by commas (`when (A extends Equatable, B extends Equatable)`), and `implements` may be omitted to declare conditional methods without an interface.
- Inside a `when` block, each constrained type parameter gains the block's upper bound, so its methods and operators can be used directly and other conditional members whose constraints are implied are visible.
- `Wrapper<i32>` and `Wrapper<Wrapper<i32>>` implement `Stringable`, `Equatable`, and `Hashable` (primitives satisfy `Stringable`, `Equatable`, and `Hashable` as type-parameter bounds). `Wrapper<User>` implements none of them; `x is Stringable` at runtime reflects each specialization's effective interfaces.
- `when` blocks may contain instance methods (including symbol-keyed methods and operators) and instance accessors. Fields, constructors, `static` members, and nested `when` blocks are disallowed.

### Statics on a Generic Class

A `static` belongs to the class itself, of which there is one however
many types the class is used at. Its type parameters are therefore out
of scope inside a static — field, method and accessor alike:

```zena
class Boxed<T> {
  item: T;
  new(this.item);
  static of(v: T): Boxed<T> { ... }
  // Static method 'of' cannot use the class's type parameter 'T'.
}
```

A static that needs a type parameter declares its own, and it is solved
or written exactly as any generic function's is:

```zena
class Boxed<T> {
  item: T;
  new(this.item);
  static of<A>(v: A): Boxed<A> { return new Boxed<A>(v); }
  static none<A>(): Boxed<A>? { return null; }
}

let b = Boxed.of(11);            // Boxed<i32>, solved from the argument
let e = Boxed.none<String>();    // written: nothing else determines A
```

A static that names no type parameter at all is reached through the bare
class name, and static storage is one cell shared by every use of the
class:

```zena
class Counted<T> {
  item: T;
  new(this.item);
  static var count: i32 = 0;
  static bump(): i32 { Counted.count += 1; return Counted.count; }
}
```

There is no way to write a class's type arguments in expression
position — `Counted<i32>.bump()` is not a form. A static never varies
with them, so there would be nothing for them to select.

### `void` as a Type Argument

`void` is a valid type argument. It is a **zero-width** type: a value of
type `void` occupies no space at runtime, so a `T`-typed field or
parameter simply disappears when `T` is `void`.

The visible consequence is at call sites. There is no way to write a
`void` value, so an argument for a `void` parameter is **omitted**:

```zena
class Cell<T> {
  var value: T;
  new(this.value);
  set(v: T): void { this.value = v; }
  get(): T { return this.value; }
}

let c = new Cell<void>();  // the constructor argument is omitted
c.set();                   // so is the method argument
c.get();                   // a void result is a statement, not a value
```

Omitting is permitted, not required: an expression that is _already_
`void` can be passed explicitly, and still runs for its side effects.

```zena
let log = (): void => { /* ... */ };
c.set(log());  // runs log(), stores nothing
```

Nothing but `void` is assignable to a `void` parameter, so an omitted
argument can never be silently filled by the next one along — a
misaligned argument fails its own type check.

This is what makes `Future<void>` work — the fire-and-forget async
shape — with no special case in the language:

```zena
let save = async (): Future<void> => {
  await write(data);
};

await save();  // a statement: there is no value to bind
```

### Generic Methods

Classes and Mixins can define generic methods. Type parameters are specified after the method name.

```zena
class Container {
  value: i32;

  new(this.value);

  map<T>(fn: (val: i32) => T): T {
    return fn(this.value);
  }
}
```

Generic methods can be called with explicit type arguments or inferred.

```zena
let c = new Container(10);
let s = c.map<String>((v) => `Value: ${v}`); // Explicit
let n = c.map((v) => v * 2); // Inferred
```

Interfaces can declare generic methods, and calls through
interface-typed receivers dispatch to the runtime class's
implementation like any other interface method:

```zena
import { Array } from 'zena:core';

let a: Array<i32> = [1, 2, 3];   // interface-typed
let doubled = a.map((x) => x * 2);
```

### Method Overloading

Zena supports method overloading, allowing multiple methods with the same name
but different parameter types or counts.

```zena
class Printer {
  print(val: i32): void {
    console.log('i32: ' + val);
  }

  print(val: f32): void {
    console.log('f32: ' + val);
  }

  print(val: String): void {
    console.log('string: ' + val);
  }
}

let p = new Printer();
p.print(42);      // Calls print(i32)
p.print(3.14);    // Calls print(f32)
p.print('hello'); // Calls print(string)
```

The compiler resolves the correct overload based on argument types at compile
time.

#### Overloading with Different Parameter Counts

Methods can also be overloaded by having different numbers of parameters:

```zena
class Calculator {
  add(a: i32): i32 {
    return a;
  }

  add(a: i32, b: i32): i32 {
    return a + b;
  }

  add(a: i32, b: i32, c: i32): i32 {
    return a + b + c;
  }
}
```

#### Operator Overloading

Classes can define custom behavior for unary `-`, binary arithmetic (`+`, `-`,
`*`, `/`, `%`, `**`), bitwise and shift (`&`, `|`, `^`, `<<`, `>>`, `>>>`),
relational (`<`, `<=`, `>`, `>=`), equality (`==`), and subscript (`[]`, `[]=`)
operators. Operator methods may be overloaded by parameter count or parameter
type, and compound assignments (`+=`, `-=`, and so on) resolve through the
corresponding binary operator.

##### Binary Operators

Binary arithmetic and bitwise operators dispatch to an `operator` method on the
left operand (`operator +`, `operator &`, `operator <<`, and so on):

```zena
class Vector {
  x: i32;
  y: i32;

  new(this.x, this.y);

  operator +(other: Vector): Vector {
    return new Vector(this.x + other.x, this.y + other.y);
  }

  operator *(scale: i32): Vector {
    return new Vector(this.x * scale, this.y * scale);
  }
}

let v1 = new Vector(1, 2);
let v2 = new Vector(3, 4);
let v3 = v1 + v2; // Vector(4, 6)
```

An operator may declare multiple overloads with distinct parameter types (for
example, `Instant` in `zena:time` defines `operator -(other: Instant): Duration`
and `operator -(d: Duration): Instant`). Overload selection uses the same
most-specific rule and literal adaptation as ordinary method calls.

##### Unary Negation

Zero-parameter `operator -()` defines unary negation (`-a`), and can coexist on
the same class with binary `operator -(other)`:

```zena
class Vector {
  x: i32;
  y: i32;
  new(this.x, this.y);

  operator -(): Vector {
    return new Vector(-this.x, -this.y);
  }

  operator -(other: Vector): Vector {
    return new Vector(this.x - other.x, this.y - other.y);
  }
}

let neg = -v1;
let diff = v2 - v1;
```

##### Relational Operators

`<`, `<=`, `>`, and `>=` check first for a direct `operator <`, `operator <=`,
`operator >`, or `operator >=` method on the left operand's class. When that
operator is not declared, the compiler falls back to `compareTo(other): i32` and
compares the returned `i32` against `0` (`< 0`, `<= 0`, `> 0`, `>= 0`).

Types with a total order (`BigInt`, `String`, `Instant`, `Duration`) get all
four relational operators from a single `compareTo`:

```zena
class Version(major: i32, minor: i32) {
  compareTo(other: Version): i32 {
    if (this.major != other.major) {
      return if (this.major < other.major) -1 else 1;
    }
    return if (this.minor < other.minor) -1 else if (this.minor > other.minor) 1 else 0;
  }
}

let ok = new Version(1, 2) < new Version(2, 0); // true
```

Types with a partial order (such as IEEE 754 floating-point or decimal types
where `NaN` is unordered) declare `operator <`, `operator <=`, `operator >`, and
`operator >=` directly so unordered pairs return `false` on every relational
operator.

The `operator ==` method enables custom equality comparison:

```zena
class Point {
  x: i32;
  y: i32;

  operator ==(other: Point): boolean {
    return this.x == other.x && this.y == other.y;
  }
}
```

##### Equality on classes

`==` on a class is a virtual call. Every class hierarchy has an equality,
identity unless some class in it declares `operator ==`, and the operands'
runtime class decides which operator answers, not their static type:

```zena
sealed class Shape {
  case Circle(radius: i32)
  case Square(side: i32)
}

let s1: Shape = new Circle(5);
let s2: Shape = new Circle(5);
s1 == s2; // true: Circle's generated operator answers
```

A subclass declares its equality over its own type, which overrides the
inherited operator:

```zena
class Point3 extends Point {
  z: i32;
  new(x: i32, y: i32, this.z) : super(x, y);

  operator ==(other: Point3): boolean {
    return this.x == other.x && this.y == other.y && this.z == other.z;
  }
}
```

Before a declared `operator ==` runs, the compiler tests that `other` is of
exactly the receiver's runtime class, and the comparison is false otherwise.
So a `Point3` never equals a plain `Point`, in either order, even when their
shared fields match; an instance-of test would make `point == point3` true
while `point3 == point` is false. A program that wants equality across
classes writes a method for it, with a name.

A `null` operand is compared before any operator runs: two nulls are equal,
and null never equals an object. `===` compares identity whatever the
class declares.

The answer is the same when the operands are typed as an interface, as
`anyref`, or as an unconstrained type parameter: the runtime class's operator
answers, and objects of different classes are not equal.

```zena
let a: Named = new Point(1, 2);
let b: Named = new Point(1, 2);
a == b; // true: Point's operator answers
```

A hierarchy where no class declares `operator ==` compiles `==` to an
identity test, so the virtual call costs nothing until some class asks for
it.

##### Operators on Extension Classes

An [extension class](#extension-classes) may define operators, including
one whose `on` type is a primitive. Extension classes are erased, so the
operator method takes and returns the underlying primitive, and using it
costs a call and nothing else — there is no wrapper to allocate or unpack.

```zena
final extension class Celsius on f64 {
  operator +(other: Celsius): Celsius {
    return ((this as f64) + (other as f64)) as Celsius;
  }
}

let warm = (20.0 as Celsius) + (5.0 as Celsius);
```

The casts in both directions are what make the underlying value
reachable. How tightly they are policed depends on the `on` type: an
extension on a numeric primitive inherits the ordinary numeric cast
rules, so `20.0 as Celsius` and `celsius as i32` are both accepted. An
extension on `v128` is stricter — a `v128` converts only to and from a
view of itself, because there is no numeric conversion for it to inherit.

`zena:simd`'s vector types are built this way — `I32x4` is an extension
class on `v128` whose `+` is a single wasm instruction.

##### Index Operators

Overloading also works with index operator methods:

```zena
class MultiMap {
  data: Map<i32, String>;

  operator [](key: i32): String {
    return this.data.get(key);
  }

  operator [](key: String): String {
    // Lookup by string key (hashed)
    return this.data.get(hash(key));
  }
}
```

#### Inheritance and Overloading

Subclasses can override specific overloads while inheriting others:

```zena
class Base {
  process(val: i32): i32 {
    return val;
  }

  process(val: f32): i32 {
    return 100;
  }
}

class Child extends Base {
  // Override only the i32 version
  process(val: i32): i32 {
    return val * 2;
  }
  // Inherits process(f32) from Base
}
```

Subclasses can also add new overloads not present in the base class.

#### Overloading in Interfaces

An interface can declare a method or operator more than once with different
parameter types. A class that implements the interface must provide every
overload, and a call through the interface picks the overload by argument type,
as it does on a class:

```zena
interface Seq {
  operator [](index: i32): i32;
  operator [](r: BoundedRange): Seq;
}

final class Nums implements Seq {
  #items: FixedArray<i32>;
  new(this.#items);
  operator [](index: i32): i32 { return this.#items[index]; }
  operator [](r: BoundedRange): Nums { return new Nums(this.#items[r]); }
}
```

An implementation may return a narrower type than the interface declares, as
`Nums` does above: a call through `Seq` still gets a `Seq`.

`readonly` and contract clauses belong to the signature they are written on. A
method takes on those of the signature it implements or overrides, and nothing
of the name's other signatures:

```zena
interface Scale {
  readonly at(index: i32): i32 ensures (result >= 0);
  at(index: i32, reset: boolean): i32;
}
```

A class's `at(index: i32)` may change nothing and checks `result >= 0`. Its
`at(index: i32, reset: boolean)` is held to neither.

````

- **Fields**: Immutable by default. Use `var` for mutable fields. See [Field Mutability](#field-mutability).
- **Constructor**: Named `new`.
- **Methods**: Functions defined within the class.

### The `this` Type

`this` is a type as well as a value. A method that declares it returns
`this` hands the caller back whatever type the receiver had:

```zena
class Animal {
  clone(): this { return this; }
}

class Dog extends Animal {
  bark(): void {}
}

let d = new Dog();
d.clone().bark();  // clone() gave back a Dog, so bark() is in scope
```

Had `clone()` been declared `(): Animal`, the result would have been an
`Animal` and `bark()` would not resolve. The same works for parameters:
`equals(other: this)` on `Animal` takes an `Animal`, and on `Dog` a `Dog`.

Inside a body, `this` as a type means the class being checked — there is
nothing left to vary, since the body belongs to one class. So a cast
whose target is `this` is a cast to that class:

```zena
class Builder {
  fresh(): this {
    let b = new Builder();
    return b as this;  // `this` here is Builder
  }
}
```

The declaration still promises the caller their own type, so a subclass
inheriting `fresh()` gets the subclass back. A `this` return that does
not actually hand back the receiver relies on the cast being right, the
same as any other `as`.

Outside a class, mixin or interface there is no receiver for `this` to
name, and writing it as a type is an error.

### Extension Classes

Extension classes define a typed view over an existing type, erased at run time.
Methods and operators are called on the extension type rather than on the
underlying type.

```zena
extension class ArrayExtensions<T> on array<T> {
  // Add methods to an array<T> view
  last(): T {
    let arr = this as array<T>;
    return arr[arr.length - 1];
  }
}
```

- **`extension class`**: Keywords to define an extension.
- **`on Type`**: Specifies the type being extended.
- **`declare` fields**: Extension classes can declare fields that exist on the
  underlying type but are not implemented in the extension (e.g., for
  intrinsics).

```zena
export final extension class FixedArray<T> on array<T> {
  @intrinsic('array.len')
  declare length: i32;
}
```

#### Constructors

An extension-class constructor builds a value of the extended type. It takes
only its declared parameters (there is no receiver — nothing exists yet), and
it must call `super` with exactly one argument: the underlying value, which
must be assignable to the `on` type. `new Ext(...)` evaluates to that value,
viewed as the extension type. A constructor body may follow the `super`
initializer; it runs with `this` bound to the value.

```zena
export final extension class FixedArray<T> on array<T> {
  new(length: i32, value: T) : super(__array_new(length, value));
}
```

Because extension classes are erased, `new Ext(...)` compiles to an ordinary
call — no allocation happens beyond what the `super` argument itself creates.

Rules:

- The `super` call is required: without it the constructor has no value to
  return.
- `super` takes exactly one argument, assignable to the `on` type.
- Field initializer lists (`this.x` parameters) are not available — extension
  classes cannot declare instance fields.

In a method body, `this` has the extension class's own type — just like in an
ordinary class — so an extension class's own getters, methods, and operators
resolve directly on `this`, and `return this` satisfies a `: this` return. To
reach the underlying representation, cast `this as T` (which compiles to a
no-op):

```zena
extension class Path on String {
  new(value: String) : super(value);

  same(): this { return this; }

  withoutLeadingSlash(): this {
    let s = this as String;
    let cut = if (s.sliceBytes(0, 1) == '/') s.sliceBytes(1, s.length) else s;
    return cut as this;
  }

  parent(): Path {
    return this.withoutLeadingSlash();
  }
}
```

#### Extending Another Extension Class

An extension class can extend another extension class over the same
underlying type:

```zena
extension class RootedPath on String {
  new(value: String) : super(value);
  parent(): RootedPath { ... }
}

extension class RootedFilePath extends RootedPath {
  new(value: String) : super(value);
  fileExtension(): String { ... }
}

extension class RootedDirectoryPath extends RootedPath {
  new(value: String) : super(value);
  join(segment: String): RootedPath { ... }
}
```

`RootedFilePath` is a subtype of `RootedPath`, so a function taking a
`RootedPath` accepts either subclass, and both inherit `parent()`. All three
are a `String` at runtime, so the hierarchy costs nothing: no allocation, no
vtable, and method calls still resolve statically from the type at the call
site.

Rules:

- The superclass must be an extension class. An extension class cannot extend
  an ordinary class, and an ordinary class cannot extend an extension class:
  an extension class is erased to its underlying value, so neither side has an
  object for the other to inherit.
- Both classes must be declared on the same underlying type. The `on` clause
  may be left out, and then it comes from the superclass; written out, it goes
  before the `extends` clause and must name the same type.
- A subclass constructor calls `super` with the underlying value, the same as
  any other extension-class constructor.
- A subclass may override an inherited method and call the inherited one with
  `super.m()`. Dispatch stays static: which body runs follows the static type
  of the receiver, not the value.

The subclasses in a hierarchy are still indistinguishable at runtime from each
other and from the base, so `RootedFilePath | RootedDirectoryPath` is still an
ambiguous union (see [Limitations](#limitations)). Writing an API against
`RootedPath` is what the hierarchy is for.

### Static Symbols

Static Symbols allow you to define unique identifiers for methods and fields
that are distinct from string names. This is useful for defining "protocol"
methods (like iterators) or internal APIs that should not collide with public
members.

#### Declaration

A `symbol` declaration creates a compile-time-only, globally unique value. It
can be declared at the top level of a module, or as a static member of a class,
interface or mixin.

```zena
// Top-level symbol
export symbol mySymbol;

// Static member symbol (Recommended for Interfaces)
interface Iterable<T> {
  static symbol iterator;

  [Iterable.iterator](): Iterator<T>;
}
```

A static symbol is named through its type, like any static member — so
`Iterable` itself writes `[Iterable.iterator]`.

#### Usage

To define a member using a symbol, wrap the symbol name in brackets `[symbol]`.
To access a symbol-keyed member, use `.[symbol]`.

```zena
class MyList<T> implements Iterable<T> {
  // Define a method with a symbol key
  [Iterable.iterator](): Iterator<T> {
    // ...
  }
}

let list = new MyList();
// Access a symbol-keyed method
let it = list.[Iterable.iterator]();
```

#### Semantics

- **Compile-Time Resolution**: Symbols are resolved at compile time. The name
  inside `[...]` is a symbol name or `Type.symbol`, never an arbitrary
  expression.
- **Access Control**: Visibility is controlled via standard `export` rules. If a
  symbol is not exported — or, for a static symbol, the type that declares it —
  it cannot be used outside the library.
- **Distinct from Indexing**: The `[symbol]` declaration and `.[symbol]` access
  syntax is distinct from operator `[]` definitions (`operator []`) and indexing
  access (`obj[expr]`), avoiding ambiguity.

### Distinguishable Types & Erasure

Zena uses **type erasure** for certain constructs to maintain zero-cost
abstractions. This means that some types which are distinct at compile time are
identical at runtime.

Types that are identical at runtime are considered **indistinguishable**. This
has implications for:

- **Union Types**: A union cannot contain multiple types that are
  indistinguishable from each other.
- **Pattern Matching**: You cannot match against multiple indistinguishable
  types in the same `match` expression (as the first case would always match).
- **`is` Checks**: Checking if a value `is T` where `T` is an erased type will
  check against the underlying runtime type.

#### Indistinguishable Pairs

The following pairs of types are indistinguishable at runtime:

1.  **Extension Classes on the same type**:

    ```zena
    extension class A on array<i32> {}
    extension class B on array<i32> {}
    // A and B are both array<i32> at runtime.
    ```

2.  **Distinct Types on the same type**:

    ```zena
    distinct type IdA = String;
    distinct type IdB = String;
    // IdA and IdB are both String at runtime.
    ```

    Opaque types are erased the same way — the cast restriction is enforced
    entirely at compile time, so an `opaque type` over `String` is also
    indistinguishable from `String` at runtime.

3.  **Generic Instantiations of Erased Types**:
    ```zena
    // Box<T> is monomorphized, but if T erases to the same type, Box<T> might be the same struct.
    // Currently, Box<Meters> and Box<Seconds> (where Meters/Seconds are i32) are indistinguishable.
    ```

#### Valid Distinguishable Types

- **Classes**: `class A {}` and `class B {}` are always distinguishable.
- **Reified Generics**: `Box<i32>` and `Box<String>` are distinguishable because
  `i32` and `String` have different runtime representations.
- **Primitives**: `i32` and `String` are distinguishable.

### Limitations

Since extension classes and distinct types are erased at runtime, they have some
limitations:

1.  **Unions**: You cannot create a union type containing multiple extension
    classes or distinct types that extend the same underlying type.

    ```zena
    extension class A on array<i32> {}
    extension class B on array<i32> {}

    let x: A | B; // Error: Ambiguous union
    ```

2.  **Pattern Matching**: You cannot have multiple cases in a `match` expression
    that match against extension classes on the same underlying type.
    ```zena
    match (arr) {
      case let A {}: ...
    ```

### Records

Records are immutable, structural types that hold a fixed set of named fields.

```zena
let p = { x: 1, y: 2 };
let x = p.x;
```

#### Closed Record Types

A record type names all the fields of its values: a value of type
`{x: i32}` has exactly the field `x`. So a literal checked against a
record type may write only that type's fields, and a misspelled or extra
field is an error rather than a field that disappears:

```zena
let getX = (p: {x: i32}): i32 => p.x;
getX({x: 1, y: 2}); // Error: Field 'y' is not in '{ x: i32 }'
```

A record that already exists still converts to a type naming fewer of
its fields. The conversion projects: the result is a value of the
narrower type, with only its fields.

```zena
let point = {x: 1, y: 2};
getX(point);                  // OK: `point` projects to {x: i32}
let p2: {x: i32} = {...point}; // OK: a spread is a projection too
```

Because a value has exactly its type's fields, `is` and `as` between
record or tuple types are answered by the types:

- `p is T` is an error when it can never be true, for instance when `T`
  names fields `p`'s type lacks or omits fields it has, and is reported
  as unnecessary when it is always true. A union of record types and a
  nullable record still test at run time.
- `p as T` projects when `T` names a subset of `p`'s fields, and is an
  error when it cannot succeed because `T` names a field `p`'s type
  lacks.

A function that accepts records with more fields than it reads, and
keeps them, takes a [row type parameter](#row-generic-functions).

#### Existential Record Types

A record type ending in a bare `...` is _existential_: `{name: String, ...}`
holds any record that has a `name`, and the record keeps its other fields,
which the type does not name. It is the type for storing records of
different shapes together:

```zena
type Named = {name: String, ...};

let people: Array<Named> = [{name: 'a', age: 3}, {name: 'b'}];
people[0].name; // reads the fields the type names
```

Only the named fields can be read. An existential converts to a closed
record type that names only fields it knows (a projection), and to an
existential naming fewer fields. To reach the other fields, test or
convert the record it holds:

- `e is T`, for a closed record type `T`, is true when the record held is
  exactly a `T`, as for a closed record.
- `e as T` projects the record held to `T` when it has `T`'s fields, and
  traps otherwise.
- `==` and `hash` compare and hash the records held, by their shape and
  fields, so two existentials holding equal records are equal.

Because its fields are not all known, an existential cannot be spread,
taken apart with `...rest`, or used to instantiate a row type parameter.
A class instance does not convert to one, and an existential record type
cannot have optional fields yet.

#### Optional Fields

A record field marked `?` may be **absent** — this is presence, not
nullability. (Class and interface fields cannot be optional at all: a
constructed object's fields are never absent, and a field that may be null
is written `field: T?`.) A literal may omit optional fields, and a record value
that reliably has a field may flow to a type where it is optional (the
reverse is an error — a maybe-absent field cannot satisfy a required
one):

```zena
type Opts = {url: String, timeout?: i32, retries?: i32};

let f = (opts: Opts): i32 => {
  let {timeout = 30_000, retries = 3} = opts;  // defaults where absent
  return timeout + retries;
};

f({url: '/api'});               // both absent — defaults apply
f({url: '/api', timeout: 5});   // retries absent
```

Absence is observable and consumed through patterns:

- Destructuring an optional field requires a default
  (`let {timeout = 30_000} = opts`) in irrefutable positions.
- Naming it _without_ a default in an `if (let ...)` or `match`
  pattern is a presence test — the branch is taken only when the
  field is present, and the binding holds its value.
- Prefixing it with `!` is the absence test: `if (let {!timeout} =
opts)` and `case {a, !b}:` match only when the field is absent, and
  bind nothing. `!` requires an optional field (it is vacuous on a
  required one, and class fields have no presence — match
  `field: null` there instead). Absence patterns make presence
  matrices order-independent:

  ```zena
  match (o) {
    case {a, b}: both()
    case {a, !b}: aOnly()
    case {!a, b}: bOnly()
    case {!a, !b}: neither()
    case _: unreachable()
  }
  ```

Direct member access on an optional field (`opts.timeout`) is a
compile error. Presence is tracked per field, so an explicit
`{timeout: 0}` is present — `0` never triggers a default — and spread
propagates presence (`{...partial, retries: 2}` keeps `timeout`
present or absent as it was in `partial`). For a field that is always
present but whose _value_ may be missing, use `Option<T>` from
`zena:core`.

#### Shorthand Syntax

If a variable name matches the field name, you can use the shorthand syntax:

```zena
let x = 1;
let y = 2;
let p = { x, y }; // Equivalent to { x: x, y: y }
```

#### Spread Syntax

You can use the spread syntax (`...`) to copy properties from another record
into a new record.

```zena
let p = { x: 1, y: 2 };
let p3 = { ...p, z: 3 }; // { x: 1, y: 2, z: 3 }
```

The spread syntax produces the same keys that are available for destructuring.
When a spread and a later explicit property supply the same key, the later
one wins.

```zena
let p = { x: 1, y: 2 };
let p2 = { ...p, x: 10 }; // { x: 10, y: 2 }
```

A spread copies only the fields present in its record. Where the spread's
field is optional and absent, the field keeps whatever an earlier property
or spread supplied, so writing keys before spreading an options record gives
defaults:

```zena
type Opts = { timeout?: i32, retries?: i32 };

let resolve = (o: Opts) => ({ timeout: 30, retries: 3, ...o });
resolve({ retries: 5 }); // { timeout: 30, retries: 5 }
resolve({ timeout: 0 }); // { timeout: 0, retries: 3 }: a present 0 is supplied
```

The result's field is required when an explicit property or a required
spread field supplies it, and optional when only optional spread fields do.

Each key appears once among a literal's explicit properties, and an
explicit property may not come before a spread that always supplies the
same key, since its value could never be read. Both are compile errors:

```zena
let q = { x: 1, x: 2 };     // Error: Duplicate property 'x'
let r = { x: 1, ...p };     // Error: 'x' is always overwritten by the spread
```

#### Evaluation Order

A record literal evaluates its properties left to right, as written,
spreads included. A spread is evaluated whole, even when a later
property replaces one of its fields:

```zena
let r = { a: f(), ...g(), b: h() }; // calls f, g, h in that order
```

#### Unions of Record Types

An `if` or `match` whose arms are records of different shapes has the
union of their types, because nothing in the expression says which shape
to settle on. The union can go anywhere a record type every member
satisfies is expected, and a field every member holds can be read off it
directly:

```zena
type Named = {name: String};

let nameLength = (o: Named): i32 => o.name.length;

// `{name: String, rank: i32} | {name: String}`
let o = if (flag) { {name: 'abc', rank: 1} } else { {name: 'ab'} };

nameLength(o);   // every member satisfies `Named`
o.name.length;   // every member holds `name`, required, as `String`
```

A field read off the union needs it present, required, and at one type
in every member: the read has one value type, and an optional field is
unreadable directly in a plain record too.

Destructuring works on the fields the pattern names, merged into one
shape where a field some member lacks is optional. So the ordinary rules
for an optional field apply — a default in an irrefutable position, a
presence test in a refutable one:

```zena
let {name} = o;            // in every member
let {rank = 9} = o;        // only in one, so the rest take the default
if (let {rank} = o) { … }  // matches only the member that has it
if (let {!rank} = o) { … } // and this matches the ones that do not
```

Writing the type on the binding is the cheaper form: the arms are then
checked against it, there is no union, and nothing has to pick a member
at run time.

```zena
let o: Named = if (flag) { {name: 'abc', rank: 1} } else { {name: 'ab'} };
```

#### Discriminated Record Unions

When every member of a record union has a field of a literal type, each
member a different literal, the field tells the members apart, as
TypeScript's discriminated unions do. Boolean, number and string literals
can all serve:

```zena
type Outcome = {kind: 0, ok: i32} | {kind: 1, err: String};

let make = (good: boolean): Outcome =>
  if (good) ({kind: 0, ok: 5}) else ({kind: 1, err: 'bad'});
```

A record literal for the union takes the member its literals name, so
`{kind: 0, ok: 5}` keeps `kind: 0` instead of widening it to `i32`. One no
member has is an error.

A pattern with the literal matches that member, and a `match` must name
every member, since the field makes the union finite:

```zena
let score = (o: Outcome): i32 => match (o) {
  case {kind: 0, ok}: ok
  case {kind: 1, err}: err.length
};
```

Comparing the field with a literal narrows the union, as a null test
narrows a nullable value. The rest of a block after an early return is
narrowed too:

```zena
let viaIf = (o: Outcome): i32 => {
  if (o.kind == 0) {
    return o.ok;       // o is {kind: 0, ok: i32}
  }
  return o.err.length; // o is {kind: 1, err: String}
};
```

Read off the union, the field has the union of its literals, `0 | 1`
here, or the base type when some member's field is wider than a literal.
A member whose field is wider (`{kind: i32, ...}`) stays on both sides of
a comparison.

A discriminated union can be inline, when its field is a boolean or integer
literal: `inline {kind: 0, ok: i32} | {kind: 1, err: String}` is passed and
returned as its members' fields, which share slots by field and type, and
reads, patterns and narrowing work on it as on the boxed union without
building a record. Its members cannot have optional or inline fields yet.

#### Spreading Record Types

A record type can spread another record type into itself, which builds a
type from parts without repeating their fields:

```zena
type Timestamps = {createdAt: i64, updatedAt: i64};
type PostRow = {title: String, ...Timestamps};
// {title: String, createdAt: i64, updatedAt: i64}
```

Each field is declared once. A field that a spread also supplies is an
error, and so is spreading anything but a record type or a row type
parameter:

```zena
type Twice = {createdAt: i64, ...Timestamps}; // Error: declares 'createdAt' more than once
type Bad = {x: i32, ...i32};                  // Error: cannot spread 'i32'
```

#### Row-Generic Functions

A type parameter declared `R extends record` stands for a set of record
fields, a _row_. Spreading it into a record type gives a function that
accepts any record with some fields and keeps the rest in its result type:

```zena
let moveRight = <R extends record>(p: {x: i32, ...R}): {x: i32, ...R} => p;

let moved = moveRight({x: 1, y: 2, label: 'a'});
moved.label; // String: R was inferred as {y: i32, label: String}
```

`R` is inferred from the argument's fields that the parameter type does not
name. Inside the function only the named fields can be read, since the
caller chooses the rest. The compiler emits one copy of the function per
row it is called with, and each copy reads its fields directly, as for
any other record type.

The fields written beside `...R` in the function's signature are fields
`R` must not have, so instantiating `R` with a row that has one of them is
an error:

```zena
let getX = <R extends record>(p: {x: i32, ...R}): i32 => p.x;
getX<{x: f64}>({x: 1}); // Error: 'R' cannot be '{ x: f64 }': it has field 'x'
```

A record type in the function's body may name beside `...R` only fields
the signature already does. Other rules:

- A record type spreads at most one row type parameter.
- `{...R}` and `R` are the same type.
- A record whose type spreads `R` converts to a record type that names
  only some of its fields, as any wider record does. It converts to a type
  spreading `R` only when it spreads `R` itself.
- Generic aliases, classes and methods take row parameters too:
  `type WithId<R extends record> = {id: i32, ...R};`.

Spreading a value whose type spreads `R` keeps the row, so a row-generic
function can update a field of the caller's record and return the rest
of it as it was:

```zena
let moveRight = <R extends record>(p: {x: i32, ...R}): {x: i32, ...R} =>
    {...p, x: p.x + 1};
```

The literal's other fields must be ones `R` lacks, as for a record type
in the body: by TypeScript's rule a later field replaces an earlier one,
so a field `R` might also have would make the result's type depend on
`R`. A `...rest` pattern on such a value keeps the row too (see
[Record Destructuring](#record-destructuring)).

Tuples have rows too, declared `R extends tuple`, with the same spread
and `...rest` forms (see
[Tuple Spreads and Tuple Rows](#tuple-spreads-and-tuple-rows)).

### Tuples

Tuples are immutable, structural types that hold a fixed sequence of typed
elements.

```zena
let t = (1, "hello");
let n = t[0];
```

#### Tuple Indexing

Indexing a tuple with an integer literal (`t[0]`, `t[1]`) reads that exact
position with its specific element type, and an out-of-bounds literal is a
compile error.

A boxed tuple can also be indexed dynamically with an `i32` expression (`t[i]`)
when all of its element types form a valid union type (for example, a
homogeneous tuple like `(f64, f64, f64)` or a reference tuple like
`(Dog, Cat)`). Dynamic indexing checks bounds at run time and throws
`IndexOutOfBoundsError` if `i` is outside `0..length`:

```zena
let coords = (1.0, 2.0, 3.0);
let i = 1;
let y: f64 = coords[i];  // ✅ 2.0 (homogeneous elements -> f64)

let pets: (Dog, Cat) = (new Dog(), new Cat());
let pet: Dog | Cat = pets[i];  // ✅ reference union

let mixed = (1, "hello");
let first: i32 = mixed[0];     // ✅ literal index
let bad = mixed[i];            // ❌ Error: Union types cannot mix primitive types with reference types
```

An `inline` tuple's positions are separate stack values rather than struct
fields, so an inline tuple can only be indexed with an integer literal.

#### Tuple Subtyping

A tuple type is a subtype of another of the same length when each of its
elements is a subtype of the other's element in that position. So a
tuple of a subclass stands for a tuple of its superclass:

```zena
let pair: (Bird, i32) = (new Bird(), 1);
let wider: (Animal, i32) = pair;  // ✅

wider is (Bird, i32);   // true: the first element is a Bird
wider as (Bird, i32);   // a (Bird, i32); traps when an element is not
```

`is` and `as` against a tuple type test each element, and an `is` test
narrows the tuple like any other value. A tuple keeps this variance inside
other types: a function returning `(Bird, i32)` is a function returning
`(Animal, i32)`, one taking `(Animal, i32)` is one taking `(Bird, i32)`,
and an immutable array of the one is an immutable array of the other.

An element can also stand for an interface its class implements, or for
an interface its interface extends:

```zena
let named: (Named, i32) = pair;  // ✅ when Bird implements Named
```

The compiler then copies the tuple and wraps that element as an
interface value, so passing the tuple costs an allocation for the copy
and one for each such element. An immutable array of `(Bird, i32)` is not
an immutable array of `(Named, i32)`, since each element would need a
copy.

#### Tuple Element Narrowing

Tuple elements support type narrowing just like variables. Since tuples are
immutable, type narrowing is safe—the element cannot change between the null
check and its use.

```zena
class Container {
  value: i32;
  new(this.value);
}

let process = (t: (Container?, i32)): i32 => {
  if (t[0] !== null) {
    // t[0] is narrowed to Container (non-null)
    return t[0].value;
  }
  return 0;
};

// Works with let indices too:
let process2 = (t: (Container?, i32)): i32 => {
  let idx = 0;
  if (t[idx] !== null) {
    return t[idx].value;  // Narrowed to Container
  }
  return 0;
};
```

#### Tuple Spreads and Tuple Rows

A tuple type can spread another tuple type, which splices in its
elements:

```zena
type Pair = (i32, i32);
type Triple = (...Pair, String); // (i32, i32, String)
```

A type parameter declared `R extends tuple` stands for a sequence of
elements, a _row_, and a tuple type can spread it anywhere among its
elements. As with
[row-generic record functions](#row-generic-functions), the result type
keeps the caller's elements, and the function is compiled once per row:

```zena
let keep = <R extends tuple>(t: (i32, ...R)): (i32, ...R) => t;
let kept = keep((1, 'a', true));
kept[2]; // boolean: R was inferred as (String, boolean)

let lastFixed = <R extends tuple>(t: (...R, String)): (...R, String) => t;
```

`R` is inferred from the argument's elements between the ones the
parameter lists before and after it. Inside the function, an index before
`R` reads that element, and an index at or past `R` is an error, since the
caller chooses how many elements `R` has. `(...R)` and `R` are the same
type, and `(...R)` is a tuple type even though it has one entry: a plain
`(T)` is a parenthesized type. A tuple type spreads at most one row type
parameter, and tuples have no width conversions, so a type spreading `R`
accepts only a tuple spreading `R` at the same position.

A tuple literal can spread tuple values, which splices in their elements.
Spreading a value whose type has a row keeps the row:

```zena
let t = (1, 'a');
let longer = (0, ...t, true); // (i32, i32, String, boolean)

let prepend = <R extends tuple>(t: (...R)): (String, ...R) => ('p', ...t);
```

`(...t)` is a tuple literal, as `(...R)` is a tuple type. A literal spreads
at most one value with a row. A `...rest` pattern takes elements apart
again (see [Tuple Destructuring](#tuple-destructuring)).

#### Unions of Tuples

A union may hold several tuple types, boxed or inline. Every tuple in it must
start with a literal that tells it apart from the others: all boolean literals,
or all integer literals of one type, with a different value in each. The tuples
must also have the same length.

```zena
enum Color { Red, Green }
enum Size { Small, Large }

type Event = (0, Color) | (1, Size);         // OK
type Reply = (true, String) | (false, i32);  // OK
type Bad = (Color, i32) | (Size, i32);       // Error: no literal
type Late = (i32, true) | (f64, false);      // Error: the literal must come first
type Mixed = (true, i32) | (1, f64);         // Error: true and 1 are the same value
```

The literal is needed because primitive types leave no trace at run time: enums
are their backing integers and literal types are their values, so
`(Color, i32)` and `(Size, i32)` are indistinguishable once built. Other members
of the union, such as classes and `null`, are told apart by their own runtime
types. A union with a single tuple needs no literal.

A pattern reads the members by their literal, and `is` and `as` test the
literal too:

```zena
let describe = (e: Event): i32 => match (e) {
  case (0, let c): if (c == Color.Green) 1 else 2
  case (1, let s): if (s == Size.Large) 10 else 20
};

let e: Event = (1, Size.Large);
e is (0, Color);  // false
e as (1, Size);   // OK; `e as (0, Color)` would trap
```

The type in `is` or `as` must be one of the union's tuples; to test for
anything else, match on the literal.

### Inline Tuples (Multi-Value Returns)

Inline tuples enable functions to return multiple values without heap
allocation. Unlike regular tuples which are boxed structs, inline tuples
compile directly to WASM multi-value returns. The `inline` keyword is
required in type position to distinguish them from boxed tuples.

```zena
// Function returning an inline tuple
let divide = (a: i32, b: i32): inline (i32, i32) => {
  return (a / b, a % b);  // quotient and remainder
};

// Destructuring the result
let (quot, rem) = divide(17, 5);
// quot = 3, rem = 2
```

**Key differences from boxed tuples:**

- Inline tuples use `inline (T1, T2)` in type position
- An inline type is written only in return position
- They compile to zero-allocation WASM multi-value returns
- A value converts between the two forms where needed, since a tuple's identity
  cannot be observed: storing an inline result allocates its boxed tuple, and
  returning a boxed tuple from a function with an inline result reads its
  elements out

```zena
type Pair = (i32, i32);
let make = (): inline Pair => (1, 2);

let (a, b) = make();             // destructured: no allocation
let first = make()[0];           // indexed with a literal: no allocation
let stored = make();             // a name holds the boxed (i32, i32)
let all: Array<Pair> = [make()]; // so do arrays, fields and arguments
let back = (): inline Pair => stored; // and back again
```

An inline result's index must be a literal, since its positions are separate
values rather than fields of one, and a result that holds an owner is
destructured rather than indexed, so its other owners are not left behind.

A function value is the exception: `() => inline Pair` and `() => Pair` have
different signatures, and neither is assignable to the other.

#### The `inline` Modifier

`inline` is a prefix modifier on a type. Its operand is a tuple type, a union
of tuple types, or a name for either:

```zena
type Pair = (i32, i32);
type Checked<T, E> = (true, T) | (false, E); // zena:core's Result

let pair = (): inline Pair => (1, 2);
let checkedSub = (a: i32, b: i32): inline Checked<i32, String> => {
  if (b > a) {
    return (false, 'underflow');
  }
  return (true, a - b);
};
```

`inline` takes the whole union to its right, so one modifier covers every
member: `inline A | B` is `inline (A | B)`. Writing `inline` on each member,
as in `inline (true, T) | inline (false, _)`, means the same thing. Parentheses
group as usual, so `(inline A) | B` mixes an inline member with a boxed one,
which is an error.

An inline type may appear as a function's result, as a parameter, and as a
`let` or `var` in a function body. A type argument, a record field, a
module-level `let` and an element of a boxed tuple are storage positions, and
an inline type in one is an error. Because inline-ness is part of a function
type, an arrow written where `() => inline Pair` is expected returns
`inline Pair`.

An inline parameter is passed as its slots, as an inline result is returned,
and an inline `let` holds them:

```zena
type Span = (i32, i32);

function width(s: inline Span): i32 {
  let (start, end) = s;
  return end - start;
}

function clamp(s: inline Span, limit: i32): inline Span {
  let (start, end) = s;
  return (start, if (end > limit) limit else end);
}

let w = width(clamp((0, 50), 10)); // nothing is allocated
```

An inline parameter, `let` or `var` is never put in a heap object. It can be
destructured, matched, indexed with a literal, passed for another inline
parameter, held by another `let` or `var`, and returned as an inline result. A
`let` or `var` initialized from one, directly or through an `if` or `match`
arm, is inline too. An inline `var` is written with `=`; it cannot be written
inside a `try` body or after a `using` in its block, where a handler would need
its value in one place. Anything
that would box it is an error at that use: storing it, passing it for a
parameter that is not inline, capturing it in a closure, and `as`. `==`, `!=`
and `is` compare and test it slot by slot, without boxing it.
A boxed value may be passed for an inline parameter, which reads it without
allocating.

A record can be an inline parameter or `let` too. It is passed as its
fields, one WebAssembly value each, and read through them:

```zena
type Point = {x: i32, y: i32};

function sum(p: inline Point): i32 {
  return p.x + p.y;
}

let s = sum({x: 1, y: 2}); // passed as two i32s
```

The rule is the same as for a tuple, with a field read where a tuple has an
index. A function can return an inline record too, as its fields; a call's
result is read through them, and boxed only where it is stored. An inline
record can be an element of an inline tuple, whose slots then hold its
fields, unless it has optional fields. The record's fields must be known, so it
cannot be existential or spread a row parameter.

A field of an inline record can be inline too, a record or a tuple, and its
values are then the outer record's. Other fields stay references:

```zena
type Vec = {x: i32, y: i32};
type Sprite = inline {pos: inline Vec, id: i32}; // three values

let reach = (s: Sprite): i32 => s.pos.x + s.id; // nothing allocated
```

`inline` on a field is allowed only inside an inline record, as on an element
only inside an inline tuple. A stored `Sprite` holds `pos` boxed, and a name
bound to the field, as in `let {pos} = s`, holds it boxed too. An inline field
cannot be optional or a union yet.

A function with an inline parameter is a top-level function or arrow, a
method, or a constructor, and it is called rather than used as a value. An
override keeps the inline-ness of each parameter it overrides. An inline
parameter cannot be optional, and an exported, async or generator function
cannot take one.

`inline` is shallow. It unboxes the value it is written on, and nothing
inside it: in `inline (i32, (i32, i32))` the second element is a boxed tuple.
An element of an inline tuple may be an inline tuple itself, and then its
values are part of the outer tuple's:

```zena
let spans = (n: i32): inline (String, inline (i32, i32)) => ('x', (n, n + 1));

let (name, (first, last)) = spans(3); // no allocation
let (_, span) = spans(3);            // span holds the boxed (i32, i32)
```

A nested tuple pattern reads the inner values one by one, and a name binding
the inner tuple whole holds it boxed. An element may be an inline record too:
`inline (i32, inline Point)` holds the point's fields, and a name bound to it
reads them without building the record. The element may be an inline union
too: `inline (i32, inline (true, i32) | (false, String))` holds the union's slots
beside the `i32`, and a pattern reaches into it, as in `case (n, (true, v))`.

The members of an inline union may put different types at the same position.
Each position is returned as one WebAssembly value per type its members put
there, and a member leaves the values it does not use at their default (0 or
null). So `inline (true, i32) | (false, String)` needs no `_` holes, and a
pattern such as `(false, message)` reads the `String`. Because the reader finds
the member from a literal, every member must start with one: a boolean literal
in every member, or an integer literal of one type in every member, with a
different value in each. The members must also have the same length. So
`inline (i32, i32) | (f64, f64)`, `inline (i32, true) | (f64, false)` and
`inline (true, i32) | (1, f64)` are errors; in the last, `true` and `1` are the
same value at run time. A pattern that reads a position without matching that
literal reads the union
of the members' types there, so `let (ok, v) = r` on
`inline (true, i32) | (false, String)` is an error, while `(false, message)`
reads the `String`.

`inline` is an error on a type that cannot be unboxed, rather than a no-op:

- a primitive (`inline i32`) or a class (`inline String`), which are already
  unboxed or are references by definition;
- `null`, including `inline (i32, i32)?`, because an inline value has no
  absent form;
- an existential record type (`inline {x: i32, ...}`) or a record that
  spreads a row parameter, whose fields are not known;
- a type parameter (`inline T`), whose argument may not be inlinable. `inline`
  always means the unboxed form is required; on a type parameter, that will be
  a constraint on its argument once types other than tuples can be inline.

`inline? T` is the form for a type parameter whose argument should be unboxed
when it can be: `inline? T` is unboxed when `T` is a tuple, or a name for one,
and is `T` as it is otherwise. So one generic declaration returns its tuples
unboxed without boxing anything else:

```zena
type Step<T> = inline (0, _, _) | (1, inline? T, _);

// Step<(i32, String)> is inline (0, _, _) | (1, inline (i32, String), _),
// and Step<i32> is inline (0, _, _) | (1, i32, _).
```

`inline? T` follows the placement rules of any inline type. It applies only to
a type parameter, since on a known type there is nothing to decide. It cannot
be a member of an inline union, because a member has to start with a literal;
and a union argument is not unboxed, since an inline union cannot nest yet.

#### Boolean Literal Types

The types `true` and `false` are literal types that are subtypes of `boolean`.
This enables discriminated unions with inline tuples.

```zena
// A function that may or may not return a value
let tryParse = (s: String): inline (true, i32) | inline (false, _) => {
  if (s == "42") {
    return (true, 42);
  }
  return (false, _);  // _ is the literal for 'hole'
};
```

#### Pattern-Based Narrowing for Union Tuples

When destructuring a union of tuples with a pattern that contains literal
values, the type system automatically narrows the union based on the literal
pattern. This enables ergonomic iteration with discriminated unions.

```zena
// Iterator.next() returns Step<T>: inline (0, _, _) | inline (1, inline? T, _)
// When the pattern includes '1', only the (1, T, _) variant is considered
while (let (1, elem, _) = iterator.next()) {
  // elem is narrowed to T (not T | _)
  process(elem);
}

// Works with if-let as well
if (let (true, value) = maybeValue()) {
  // value is narrowed to the actual type
  return value * 2;
}
```

The narrowing works by filtering tuple union variants based on literal patterns:

```zena
let data = (): inline (0, _) | (1, i32) | (2, String) => { ... };

// Pattern (1, value) filters to just the second variant
if (let (1, value) = data()) {
  // value is i32, not i32 | String
}
```

This feature enables zero-allocation iteration idioms like `for-in` loops, which
read the step's discriminant lane the same way.

### Mixins

Mixins in Zena allow reuse of code across class hierarchies. A mixin is declared using the `mixin` keyword and applied to a class using the `with` clause. Unlike interfaces, mixins can contain field and method implementations.

```zena
mixin Timestamped {
  var createdAt: i64;
  touch() {
    this.createdAt = now();
  }
}

class Document with Timestamped {
  content: String;
  new(this.content) : createdAt = now();
}
```

#### The `on` Clause

Mixins can restrict their target classes using the `on` clause, which guarantees that `this` in the mixin is treated as a subtype of the constrained type:

```zena
mixin Syncable on Entity {
  sync(): void {
    this.save(); // OK: save() is defined on Entity
  }
}
```

#### Constraint Satisfaction and Type Checking

A target class satisfies a mixin's `on` constraint if the constrained type is assignable to:

1. The target class's **superclass**.
2. The target class's **extension `on` type** (if it is an extension class).
3. Any interface in the target class's **`implements` list**.

This enables a class to implement an interface (e.g. `Iterable<T>`) **via** a mixin that is constrained to that interface (e.g. `on Iterable<T>`). When type checking:

1. The class declares `implements Iterable<T>`, immediately satisfying the mixin's `on` constraint.
2. The mixin is applied, injecting the required implementation methods.
3. The compiler validates that the class has implemented all members of the interface, which succeeds because of the injected mixin methods.

### Decorators

A decorator is written `@name` in front of a declaration. The compiler
defines `@external` and `@intrinsic` (see [Imports (Host Interop)](#imports-host-interop)
and [Intrinsics](#9-intrinsics)); a program declares its own **field
decorators** with the `decorator` keyword.

A field decorator replaces a class field with an accessor and adds the
storage and state that accessor needs to the class, in the same object as
the rest of the fields. Its declaration names a placeholder field, the
subject, and its body is written against that placeholder:

```zena
export decorator signal<T>(var value: T) {
  var #value: T;            // storage: receives the decorated field's value
  var #version: i32 = 0;    // extra per-field state
  value: T {
    get { return this.#value; }
    set(v) {
      this.#value = v;
      this.#version += 1;
    }
  }
}

class Counter {
  @signal var count: i32 = 0;
  @signal var label: String = '';
}

let c = new Counter();
c.count = c.count + 1;    // the read calls the getter, the write the setter
```

The body follows three rules. Its one public member is an accessor named
like the subject, with a getter, and with a setter exactly when the subject
is `var`. A private field named `#<subject>` is the storage: the decorated
field's initializer, `this.` constructor parameters and initializer-list
entries write it directly, and its own initializer is the default when the
decorated field has none. Every other member is private. A decorator has
no constructor and no `on` or `with` clause, and like a mixin its body
resolves names in the module that declares it, so a class applying an
imported decorator needs to import nothing else.

Applying a decorator:

- The field must be a plain instance field with a type annotation. The
  field's type binds the decorator's type parameter when the subject is
  typed by it (`value: T`); a subject with a concrete type accepts fields
  whose type is assignable to it.
- The field's mutability must match the subject's: a `var` subject applies
  to `var` fields and an immutable subject to immutable fields.
- A field takes at most one decorator. `with` cannot name a decorator, and
  `@` cannot name a mixin or a class.

One decorator applied to two fields of one class keeps separate storage
and state for each. A subclass reads and writes an inherited decorated
field through the inherited accessor.

A decorator adds nothing public to the class but the member it decorates.
State it needs beyond the field is private, in one of two scopes. A plain
private member is one copy per decorated field. A member marked `shared`
is one copy per class: every application of the decorator in that class
reads the same field and calls the same method, and its initializer runs
once. A `shared` member must be private, cannot be the storage field, and
its type cannot mention the decorator's type parameters:

```zena
decorator tracked<T>(var value: T) {
  var #value: T;                  // one per decorated field
  shared var #writes: i32 = 0;    // one per class
  shared #record(): void { this.#writes += 1; }
  value: T {
    get { return this.#value; }
    set(v) {
      this.#value = v;
      this.#record();
    }
  }
}
```

When the decorator needs public API from its host, it constrains the host
with `on`, as a mixin does: `decorator property<T>(var value: T) on
ReactiveElement { ... }` may call `this.requestUpdate()`, and applying
`@property` to a field of a class that does not extend or implement
`ReactiveElement` is an error.

A decorator body can also name the field it is applied to. `context` is
bound in the body to a record `{name, get, set}`: the decorated field's
name, and its accessors as functions taking the host, typed by the `on`
clause (`anyref` without one). `set` is present exactly when the subject
is `var`. Each application has its own, so a decorator can declare every
field it is applied to, by name, to something outside the class:

```zena
decorator property<T>(var value: T) on ReactiveElement {
  var #value: T;
  var #declared: i32 =
      declareProperty<T>(context.name, context.get, context.set);
  value: T {
    get { return this.#value; }
    set(v) {
      this.#value = v;
      this.requestUpdate();
    }
  }
}
```

`declareProperty` is a function in the decorator's module, and the
initializer runs once per decorated field when the host is constructed.
Applied to `count` and `label` in one class, the decorator registers
`'count'` with accessors over the field's `i32` and `'label'` with
accessors over its `String`.

Decorator syntax also accepts a dotted name (`@signals.state`) and
arguments (`@property({attribute: false})`), but applying either to a
field is reported as not yet supported. The design and the remaining work
are in [decorators.md](design/decorators.md).

## 8. Libraries & Exports

### Library Bodies

A library body contains **declarations only**: `import`, `let`, `var`,
library-level accessors (`name: Type { get ... set(v) ... }`), `function`,
`class`, `interface`, `mixin`, `decorator`, `enum`, `type`, `symbol`, `declare`,
and their `export` forms. A statement at the top level
is a syntax error — the grammar in §15 says `Library ::= Declaration*`:

```zena
let names = new GrowableArray<String>();

names.push('side effect');   // Error: A module body may only contain
                             //        declarations. Move this statement
                             //        into a function.

export function main(): i32 {
  names.push('fine here');
  return 0;
}
```

Nothing in a library body runs on module instantiation: library variable
initializers evaluate lazily on first read, so importing a library has no
startup side effects and unused libraries and variables are dropped from the
build.

### Imports

Libraries bring exported names from other files into scope using the `import` keyword:

```zena
// Import named bindings
import { Map, Set } from 'zena:collections';

// Import with alias
import { StringBuilder as SB } from 'zena:core';

// Import all exports into a namespace
import * as math from 'zena:math';
```

A specifier names a library (docs/design/import-names.md):

- `./file.zena` or `../dir/file.zena`: a file, relative to the importing one.
- `zena:<library>`: a library of the standard library.
- `<package>/<library>` or `<scope>:<package>/<library>`: a library of a
  package, by the name the importing package's manifest gives it, such as
  `router/server` or `acme:markdown/plugins/gfm`. A `:` before any `/`
  ends the scope, the first `/` after it ends the package's name, and the
  library's name is the rest, its path in the package.
- `<package>` or `<scope>:<package>` alone: the package's main library,
  `main.zena` or the one its manifest's `main` names.
- `<namespace>:<interface>`, where the namespace is a WIT dependency's
  name: a WIT interface, such as `wasi:clocks/system-clock`.

#### Namespace Imports

A namespace import (`import * as x`) defines a read-only variable `x` whose type is a structural **`RecordType`** containing all of the value exports of the imported library as properties.

Since namespace variables are compiled as standard structural records:

- They are first-class values that can be passed to functions, returned, or stored in data structures.
- They can be destructured using record destructuring syntax: `let { add, sub } = math;`.

### Exports

Top-level declarations (variables, accessors, functions, classes) can be
exported using the `export` keyword. This exposes them to other libraries or the
host environment.

```zena
// Export a function
export function add(a: i32, b: i32): i32 {
  return a + b;
}

// Exported variables: `let` is read-only to importers, `var` is writable
export let version = '1.0.0';
export var requestCount = 0;

// Exported getter-only accessor for internally mutable, externally read-only state
var secretCount = 0;
export total: i32 {
  get { return secretCount; }
}

// Export a class
export class Point {
  x: i32;
  y: i32;
  new(this.x, this.y);
}
```

- **`export let`** bindings are read-only everywhere.
- **`export var`** bindings and exported accessors with a `set` clause are live
  and writable from importing libraries (`requestCount += 1`). To expose state
  that only the declaring library can mutate, keep a private `var` and export a
  getter-only accessor.
- At the core WebAssembly boundary, exported entry-point variables and accessors
  are exported as functions named `get:<name>` and (when writable) `set:<name>`.

### Imports (Host Interop)

Zena allows importing functions from the host environment using the `declare`
keyword and the `@external` decorator.

```zena
@external("env", "log")
declare function log(val: i32): void;
```

- **`@external(module, name)`**: Specifies the WASM import module and name.
- **`declare function`**: Defines the function signature. The function body is
  omitted.

These declarations map to WebAssembly imports, allowing Zena to call JavaScript
functions (or other WASM modules).

Two libraries may declare the same host function. The module then imports
the function once, as long as the declarations have the same parameter
and result types in WebAssembly and the same options. A component cannot
import one function two ways, so on the component targets declarations
that disagree are an error.

#### Re-exports

Symbols can be re-exported from other libraries using `export { ... } from` or
`export * from`:

```zena
// Re-export specific names
export { Point, distance } from './geometry.zena';

// Re-export with alias
export { helper as util } from './helpers.zena';

// Re-export all exports from a library
export * from './types.zena';
```

## 9. Intrinsics

Intrinsics are special functions that map directly to compiler-generated code or
WebAssembly instructions. They are primarily used to implement the standard
library and low-level primitives.

Intrinsics are declared using the `@intrinsic` decorator on a `declare function`
statement.

### Equality Intrinsic (`eq`)

The `eq` intrinsic provides a generic equality check that works across all
types.

```zena
@intrinsic('eq')
declare function equals<T>(a: T, b: T): boolean;
```

The behavior depends on the type `T`:

- **Primitives (`i32`, `f32`, `boolean`)**: Performs value equality.
- **Strings**: Performs value equality (byte-wise comparison).
- **Classes**: the same virtual call as `==` (see
  [Equality on classes](#equality-on-classes)): identity unless some class in
  the hierarchy declares `operator ==`, and then the runtime class's operator.
- **Arrays**: reference equality.

#### Custom Equality with `operator ==`

Classes can customize equality behavior by implementing `operator ==`.

```zena
class Point {
  x: i32;
  y: i32;

  new(this.x, this.y);

  operator ==(other: Point): boolean {
    return this.x == other.x && this.y == other.y;
  }
}

let p1 = new Point(1, 2);
let p2 = new Point(1, 2);

// equals(p1, p2) returns true because Point implements operator ==
```

### Hash Intrinsic (`hash`)

The `hash` intrinsic computes a hash code for a value, suitable for use in hash
maps.

```zena
@intrinsic('hash')
declare function hash<T>(val: T): i32;
```

The behavior depends on the type `T`:

- **`i32`, `u32`, `boolean`**: Returns the value itself (or 1/0 for boolean).
- **`i64`, `u64`**: Folds high and low bits: `wrap(x ^ (x >>> 32))`.
- **`f32`, `f64`**: Hashes the float's bits, adding `+0.0` first so `-0.0`
  and `+0.0` (which compare equal) hash equally.
- **Strings**: Computes the FNV-1a hash of the string bytes (cached on the
  string after the first computation).
- **Classes**:
  - If the class implements a `hashCode(): i32` method, it is called.
  - Otherwise, returns 0 (fallback).

The `hash` and `eq` intrinsics are implementation details of the hash-based
collections; they are not exported from the standard library. User code should
rely on the `Hashable` interface and the `==` operator instead.

### The `Hashable` Interface

Hash-based collections constrain their key types to the `Hashable` interface
from `zena:core`:

```zena
export interface Hashable extends Equatable {
  hashCode(): i32;
}

// In zena:collections (HashMap and HashSet are also in zena:map and zena:set):
class HashMap<K extends Hashable, V> { ... }
class HashSet<T extends Hashable> { ... }
class OrderedHashMap<K extends Hashable, V> { ... }
class OrderedHashSet<T extends Hashable> { ... }
```

A hash key declares its equality: `Hashable` extends
[`Equatable`](#the-equatable-interface), so a class that implements it
declares `operator ==` as well as `hashCode()`. The contract: if two values are
equal, they must return the same `hashCode()`. Declaring both in one place puts
that agreement in front of the class author.

A class whose equality is identity says so, and returns an identity hash, such
as a per-instance counter assigned at construction:

```zena
class Session implements Hashable {
  #id: i32 = nextSessionId();
  operator ==(other: Session): boolean { return this === other; }
  hashCode(): i32 { return this.#id; }
}
```

Classes must declare `implements Hashable` explicitly (interface conformance
is nominal), with two exceptions:

- **`String`** implements `Hashable` in the standard library.
- **Case classes** implicitly implement `Hashable`: their `hashCode()` and
  `operator ==` are compiler-generated (structural, with reference-typed
  fields hashed and compared by value where the field type supports it), and
  they are assignable to `Hashable` without an explicit clause. A case class
  that declares both itself is `Hashable` through its own pair. One that
  inherits `operator ==` or `hashCode()` from its base generates neither, and
  is `Hashable` only if its base is (see [Case Classes](#case-classes)).

In addition, the following types satisfy a `Hashable` constraint (though they
are not assignable to `Hashable` as values, since that would require boxing):

- **Numeric primitives** (`i32`, `u32`, `i64`, `u64`, `f32`, `f64`) and
  **`boolean`**, which hash by value.
- **Enums** and **distinct types**, judged by their underlying type.

### The `Equatable` Interface

`Equatable`, also in `zena:core`, is the interface for a type that declares its
own equality:

```zena
export interface Equatable {
  operator ==(other: this): boolean;
}
```

Every class has an equality, so `==` compiles without this bound. A bound
`<T extends Equatable>` says that `T` declared an `operator ==` rather than
relying on reference equality. Every `Hashable` type is `Equatable`, and the
interface is satisfied the same way: by classes that implement it, by case
classes that generate their equality, and by primitives, enums and distinct
types over them.

The parameter's type is `this`, so `==` is a binary method: both operands are
the same `T`. Two values that are each some `Equatable` may be different
classes, and cannot be compared through the interface.

### The `Sendable` Interface

`Sendable`, from `zena:worker`, is the bound for a type whose values can be
copied to a worker. It has no members:

```zena
import {Sendable} from 'zena:worker';

function send<T extends Sendable>(value: T): void {
  // ...
}

class Point implements Sendable {
  x: i32;
  y: i32;
  new(this.x, this.y);
}

class Cursor {
  x: i32;
  y: i32;
  new(this.x, this.y);
}

send(new Point(1, 2)); // OK
send(new Cursor(1, 2)); // Error: class 'Cursor' does not declare
                        // 'implements Sendable'
send(() => 1); // Error: '() => i32' is a function
```

A worker is another instance of the program with its own heap, so a value
reaches it as a copy. The receiver gets an object of the same class with
equal fields, made without running a constructor, and what it changes in
the copy does not change the original. A class is Sendable when its author
says that such a copy works as the object does, by declaring `Sendable`.
That holds for a `final` class too. A class that says nothing is not
Sendable, even when all of its fields are.

A class declares it in its `implements` clause, by extending a class that
declares it, or by implementing an interface that extends `Sendable`:

```zena
class Shape implements Sendable {
  name: String;
  new(this.name);
}

interface Named extends Sendable {
  name(): String;
}
```

The compiler then checks the fields of the class, and of every class that
extends it or implements the interface. Private fields and the fields of
its superclasses count:

```zena
class Button extends Shape {
  onClick: () => void; // Error: Class 'Button' is declared 'Sendable', but
                       // its field 'onClick' cannot be sent to a worker:
                       // '() => void' is a function whose type is not
                       // 'sendable'.
  new(name: String, this.onClick) : super(name);
}
```

These types satisfy the bound by what they are made of, without declaring
it:

- Primitives, `boolean`, enums, `String`, and distinct and opaque types over
  these (a `FunctionId<F>` is one).
- Records, tuples, arrays and unions whose parts are Sendable.
- A case class whose fields are all Sendable and none of whose fields is a
  `var`, its superclasses' fields included: `class Point(x: i32, y: i32)`.
  `==` compares two of them by their fields, so a copy is the same value. A
  case class with a `var` field declares `Sendable` as any class does:
  `class Counter(name: String, var count: i32) implements Sendable`.
- A sealed class each of whose variants is Sendable.
- A function of a [`sendable` type](#sendable-function-types), such as
  `sendable () => i32`. Its code is in every instance of the program, so
  what is copied is the values it captured.
- `Error`, and a class under it whose fields are all Sendable, whether or
  not other classes can extend it. A value of the type `Error` can be an
  instance of a class with a field that is not Sendable, such as a
  function. The receiver gets it as the nearest class above its own whose
  fields are Sendable, which is a plain `Error` at the least. An abstract
  class under `Error` declares `Sendable`, as any other class does.
- An owned end of a channel of `zena:worker`: `Own<Sender<T>>`,
  `Own<Receiver<T>>`, `Own<ByteSender>` and `Own<ByteReceiver>`. The end
  is not copied. It moves to whoever receives the value. A type parameter
  that takes such a type is declared `scoped`, as for any owner:
  `function send<scoped T extends Sendable>(value: T)`.

A generic class declares it for the type arguments it holds for, in a
`when` block. `HashMap`, `GrowableArray`, `Box` and `MapEntry` do, so
`HashSet<String>` is Sendable and `GrowableArray<() => void>` is not:

```zena
class Box<T> {
  value: T;
  new(this.value);

  when (T extends Sendable) implements Sendable {}
}
```

A subclass of such a class has its own fields checked with no bounds in
force, so a subclass with a field of its own type parameter's type writes a
`when` block of its own.

A class can lead back to itself through such a class. Here a scope holds a
map of its names, and each name points at its scope. Both can declare
`Sendable`, because none of their other fields stands against it:

```zena
class Scope implements Sendable {
  names: HashMap<String, Name> = new HashMap<String, Name>();
}

class Name implements Sendable {
  text: String;
  var scope: Scope | null;
  new(this.text, this.scope);
}
```

A class of the standard library is Sendable when it declares it, as the
collections, `Box`, `BigInt`, `Decimal` and the date and time classes of
`zena:time` without a time zone do.

These types never satisfy the bound: a function of a type that is not
`sendable`, `Borrow<T>`, an `Own<T>` of
any resource class other than a channel's ends, a resource class itself,
`anyref`, `eqref`, `externref` and a symbol.

Whether a value is Sendable is decided from its type when the program is
compiled. `value is Sendable`, `value as Sendable` and `case Sendable` are
errors unless the value's type already says so, because a case class, an
error or a record that is Sendable by its fields does not implement the
interface, and a test when the program runs would answer no for it.

### Write-only fields and the `@pure` decorator

At `-O1` and above, a class field that nothing in the compiled program
reads is removed: it takes no space in its objects, and writes to it
are not emitted. The value written is still computed, so a call in a
field initializer still runs. A property whose setter only stores into
a field nothing else reads goes the same way, setter calls included.

```zena
class Message {
  timestamp: i32;      // written, never read: removed
  content: i32;        // read in getContent: kept
  var #backing: i32 = 0;
  metadata: i32 {      // only ever set: the setter and #backing go
    get { return this.#backing; }
    set(v) { this.#backing = v; }
  }

  new(this.content) : timestamp = 1000;

  getContent(): i32 {
    return this.content;
  }
}
```

A field counts as read wherever a function the program reaches reads
it, including through a base class. A field read only to compute its
own next value (`this.count = this.count + 1`) counts as read. Record
fields are not removed.

`@pure` is accepted on a property and has no effect yet. It is reserved
for marking a setter whose other effects may be dropped when the
property is never read.

## 10. Standard Library

Zena includes a standard library of utility classes and collection types.

### Iterables & Iterators

Array traversal is defined by `Iterator<T>`, `Iterable<T>` and the `IterableUtils<T>` mixin, all in `zena:core`.

#### Iterator\<T\>

An `Iterator<T>` yields elements sequentially using inline tuples for zero-allocation iteration:

```zena
export type Step<T> =
    inline (0, _, _)            // Done
  | inline (1, inline? T, _);   // Ready

export interface Iterator<T> extends AsyncIterator<T> {
  next(): Step<T>;
}
```

Calls to `next()` return `(1, value, _)` for each element until the
iterator is exhausted, returning `(0, _, _)`. When the element is a tuple,
its elements are part of the step (`inline? T`), so an iterator of pairs, such
as `zip`'s, allocates nothing per element. The third position is
always empty: it is there so that a `Step<T>` is also an
`AsyncStep<T>`, and every `Iterator<T>` an `AsyncIterator<T>`.

#### AsyncIterator\<T\> and AsyncIterable\<T\>

`zena:async` declares the asynchronous counterparts. An
`AsyncIterator<T>`'s `next()` may also answer `(2, _, future)`: the
value, or the end, is still coming, and the future settles with
`(true, value)` or `(false, _)`:

```zena
export type AsyncStep<V> =
    inline (0, _, _)                    // Done
  | inline (1, inline? V, _)            // Ready
  | inline (2, _, Future<Option<V>>);   // Pending

export interface AsyncIterator<T> {
  next(): AsyncStep<T>;
}

export interface AsyncIterable<T> {
  static symbol asyncIterator;
  [AsyncIterable.asyncIterator](): AsyncIterator<T>;
}
```

`for await` consumes either kind of iterator; a plain `for` consumes
only the synchronous kind, or an asynchronous one wrapped in
`requireSync`/`requireSyncIterator`, which throw `AsyncInSyncIteration`
on a pending step. See the For-In Statement section.

#### Iterable\<T\>

`Iterable<T>` is the base interface implemented by all iterable collections:

```zena
export interface Iterable<T> {
  static symbol iterator;

  /** Returns a fresh iterator starting from the beginning. */
  [Iterable.iterator](): Iterator<T>;

  /** Returns true if the collection contains the specified value. */
  contains(value: T): boolean;

  /** Returns true if all elements match the predicate. */
  all(predicate: (item: T) => boolean): boolean;

  /** Returns true if at least one element matches the predicate. */
  some(predicate: (item: T) => boolean): boolean;

  /** Reduces the collection to a single value by accumulating state. */
  fold<R>(initial: R, combine: (acc: R, item: T) => R): R;

  /** Finds the first element matching the predicate, or (false, _) if none. */
  find(predicate: (item: T) => boolean): inline (true, T) | inline (false, _);

  /** Returns a new iterable containing only the elements that match the predicate. */
  filter(predicate: (item: T) => boolean): Iterable<T>;
}
```

#### IterableUtils\<T\>

`IterableUtils<T>` is a mixin on `Iterable<T>` that provides standard implementations of `contains`, `all`, `some`, `fold`, `find`, and `filter` using `for (let item in this)` loops:

```zena
export mixin IterableUtils<T> on Iterable<T> {
  filter(predicate: (item: T) => boolean): Iterable<T> { ... }
  contains(value: T): boolean { ... }
  all(predicate: (item: T) => boolean): boolean { ... }
  some(predicate: (item: T) => boolean): boolean { ... }
  fold<R>(initial: R, combine: (acc: R, item: T) => R): R { ... }
  find(predicate: (item: T) => boolean): inline (true, T) | inline (false, _) { ... }
}
```

Collections like `FixedArray<T>`, `GrowableArray<T>`, `HashMap<K, V>`, `HashSet<T>`, `OrderedHashMap<K, V>`, and `OrderedHashSet<T>` implement `Iterable<T>` either directly or via `IterableUtils<T>`.

#### zip

`zip(a, b)`, from `zena:collections`, iterates two iterables in step, as pairs, and stops when either runs out. The result is a `ZippedIterable<A, B>`, which has the `IterableUtils` methods:

```zena
import {zip} from 'zena:collections';

for (let (x, y) in zip(xs, ys)) {
  dot += x * y;
}
```

### Arrays

#### FixedArray\<T\>

`FixedArray<T>` is a fixed-size array of mutable elements backed directly by a
WASM-GC array. The `[...]` literal syntax creates an `ImmutableArray<T>` by
default; a `FixedArray` contextual type makes the literal mutable, and the
`fixed(...)` helper supplies that context in expression position (it returns
its argument unchanged and inlines away):

```zena
let nums = [1, 2, 3];                 // ImmutableArray<i32>
let names: FixedArray<String> = ["Alice", "Bob"];  // mutable elements
let inline = fixed([1, 2, 3]);        // mutable, no annotation needed
let empty: FixedArray<i32> = [];      // empty (type annotation required)
```

Elements don't all need the same type:

```zena
let animals: Array<Animal> = [new Dog(), new Cat()];  // ImmutableArray<Animal>
let pets = [new Dog(), new Cat()];                    // ImmutableArray<Dog | Cat>
let zoo = [new Animal(), new Dog()];                  // ImmutableArray<Animal>
let flags = [true, false];                            // ImmutableArray<boolean>
```

When the context names an element type and every element is assignable to it,
the literal takes that element type. Otherwise the elements decide: if one
element's type can hold all the others, that is the element type, and if not,
the element type is the union of the elements' types. That union follows the
usual rules for unions, so `[1, "one"]` is an error because a union can't mix
`i32` with a reference type.

Elements are accessed by index and `.length` returns the array size; only a
`FixedArray`'s elements can be assigned:

```zena
let arr: FixedArray<i32> = [10, 20, 30];
let first = arr[0];       // 10
arr[1] = 99;              // mutate in place
let len = arr.length;     // 3
```

Indexing with a [range](#range-operators) gives a copy of those elements, on
any array and through the `Array<T>` interface. Bounds outside the array are
clamped to it:

```zena
let xs = [1, 2, 3, 4, 5];
let middle = xs[1..4];    // 2, 3, 4
let tail = xs[3..];       // 4, 5
let head = xs[..2];       // 1, 2
let all = xs[..];         // a copy of all five
```

A slice of a `GrowableArray` is a `GrowableArray`. A slice of a `FixedArray` or
an `ImmutableArray` is a `FixedArray`, because a WASM-GC immutable array cannot
be filled after it is created.

`sort(compare)` sorts a `FixedArray` or a `GrowableArray` in place.
`sorted(compare)` returns a sorted copy on any `Array` (`FixedArray` for
`ImmutableArray` and `FixedArray`; `GrowableArray` for `GrowableArray`),
leaving the original unchanged. In both methods, `compare(a, b)` is negative
when `a` goes first, positive when `b` does, and zero when either order will
do. Equal elements keep their order, so sorting by one key after another orders
by the last key and then the earlier ones:

```zena
let scores = fixed([88, 95, 70]);
scores.sort((a, b) => b - a);                       // 95, 88, 70
let names = ["Lin", "Ada", "Kay"].sorted((a, b) => a.compareTo(b)); // Ada, Kay, Lin
```

`filterMap(f)` maps each element with a function returning
`inline (true, U) | inline (false, _)` and collects the kept values into a
`GrowableArray<U>` in one pass:

```zena
let ids = input.split('\n').filterMap((line) => parseI64(line.trim()));
```

#### The builtin `array` type

`array<T>` is the builtin WASM-GC array type that `FixedArray<T>` and
`ImmutableArray<T>` extend. It reaches source only through `on` clauses
and intrinsic declarations. The element slot's mutability may be spelled
explicitly with `var`:

```zena
extension class Buffer on array<var u8> { ... }
```

`var` here is part of the grammar of the `array` type constructor — it
marks the element slot mutable, the same way `var` marks a mutable field
or binding — and is rejected on any other generic type. Bare `array<T>`
is the immutable-element array `(array T)`; `array<var T>` is the
mutable `(array (mut T))`. Wasm gives no subtyping between the two in
either direction, so they do not interchange. An immutable array is
covariant in its element along the class chain and up to `anyref`: an
`ImmutableArray<Cat>` is an `ImmutableArray<Animal>` and an
`ImmutableArray<anyref>`, with no copy. A tuple element widens the same
way, element by element along the class chain, so an
`ImmutableArray<(Cat, i32)>` is an `ImmutableArray<(Animal, i32)>`. A
mutable array is invariant.
See `docs/design/array-mutability.md`.

#### GrowableArray\<T\>

`GrowableArray<T>` is a growable array that automatically resizes its backing
storage. (`Array<T>` is the read-only interface every array implements.)
`growable([...])` builds one from a literal without copying — the literal
becomes the backing storage; `GrowableArray.from(items)`, `FixedArray.from(items)`,
and `new Array.from(items)` copy from any `Iterable` (and `fromIterator` drains
an `Iterator`), `iterable.toArray()` collects any `Iterable` into an array, and
`new Array<T>()` makes an empty one.

```zena
let grow = growable([1, 2, 3]);     // GrowableArray<i32>, no copy
grow.push(4);                       // [1, 2, 3, 4]

let empty = new Array<i32>();  // empty growable array
```

### Map<K, V>

A mutable hash map implementation.

#### Map Literal Syntax

Maps can be created using the literal syntax `{key => value, ...}`:

```zena
let scores = {"Alice" => 95, "Bob" => 87};     // Map<String, i32>
let lookup = {1 => "one", 2 => "two"};          // Map<i32, String>

// Multi-line with trailing comma
let config = {
  "host" => "localhost",
  "port" => 8080,
};
```

The `=>` separator distinguishes map literals from record literals (which use `:`).
Key and value types are inferred from the entries.

#### Explicit Construction

Maps can also be created explicitly:

```zena
let map = new Map<String, i32>();
map.set("one", 1);
map["two"] = 2;  // operator []= syntax
```

#### Accessing Values

`Map.get(key)` returns `inline (true, V) | inline (false, _)`: `true` and the
value when the key is present, `false` when it is not. Match it with
`if (let ...)`:

```zena
if (let (true, value) = map.get("one")) {
  console.log(value);
}
```

`getOr(key, default)` returns the value, or `default` when the key is absent.

`update(key, updater, ifAbsent)` updates the entry for `key` with `updater(value)`
when present, or inserts `ifAbsent()` when absent, returning the new value.

The index operator `map[key]` throws `KeyNotFoundError` if the key doesn't exist.

### Box<T>

A wrapper class for holding values. This is particularly useful for using
primitive types in contexts that require reference types, such as Union Types.

```zena
let b = new Box(42);
let val: Box<i32>? = b;
```

## 11. Exception Handling

Zena supports throwing exceptions using the `throw` keyword.

### Throw Expression

The `throw` expression interrupts execution and unwinds the stack. It evaluates
to the `never` type, meaning it can be used in any context where a value is
expected.

```zena
throw new Error("Something went wrong");

let x: i32 = throw new Error("Boom"); // Valid, x is never assigned
```

The expression thrown must be an instance of the `Error` class (or a subclass).

### Try Expression

`try` catches what its body throws. Like `if` and `match`, it is an
expression: its value is the value of the body's last expression, or of the
handler's when the body threw.

```zena
let n = try {
  parse(text)
} catch (e) {
  0
};
```

The two values join the way `if` and `match` arms do, so they must form a valid
type: `try { 1 } catch (e) { e.message }` is an error, because a primitive and a
reference type cannot share a union. A `try` used as a statement discards its
value, so its arms may end in expressions of any types.

### The `cancel` Clause

A `try` in an `async` function may carry a `cancel` clause — a
cancellation-specific sibling of `finally`, written between the try block and
any `catch`:

```zena
try {
  let rows = await db.query(q);
  return render(rows);
} cancel {
  metrics.increment('query-abandoned');
} catch (e) {
  return errorPage(e);
} finally {
  releaseBuffers();
}
```

The block runs when a cancellation unwinds the try, and the unwind then
continues unconditionally: `return`, `break`, and `continue` out of the block
are rejected, and `catch (e)` never observes a cancellation — cancellation
rides its own exception channel and cannot be swallowed. `finally` runs on all
three paths, after the cancel block. In sync code the clause is rejected,
because cancellation is delivered only at checkpoints (suspension points); see
[cancellation.md](design/cancellation.md).

### `shielded` Blocks

Cleanup that must await after cancellation has arrived needs a region where
checkpoints do not deliver:

```zena
shielded {
  await connection.sendGoodbye();
}
```

Inside `shielded`, the frame's checkpoints are masked and async work created
inside binds to the shield scope, which no cancellation reaches. At the
closing brace level-triggering resumes: the next checkpoint in a cancelled
scope raises. Like the `cancel` clause, `shielded` is legal only in async
functions.

### Error Class

The `Error` class is part of the standard library and is available globally.

```zena
class Error {
  message: String;
  new(message: String) : message = message;
}
```

## 12. Resource Management

### `using`

`using` releases a value when it leaves the enclosing block. It takes any
`Disposable` — a class carrying the symbol-keyed `[Disposable.dispose]()` member declared
by `Disposable` in `zena:core`:

```zena
import { Disposable } from 'zena:core';

class Lock implements Disposable {
  [Disposable.dispose](): void { release(this.handle); }
}

let update = (): void => {
  using guard = acquire(lock);
  // … use guard …
};   // guard.[Disposable.dispose]() runs here
```

Release runs on **every** path leaving the block — an early `return`, a
`break` or `continue` out of an enclosing loop, and exception unwind — and
multiple `using` bindings in one block release in reverse declaration order:

```zena
using a = open('a');
using b = open('b');   // b is released first
```

A returned value is computed before anything is released, so `return
guard.read()` still reads a live resource.

A binding is optional:

```zena
using acquire(lock);        // scope-bound, nothing to name
using file = open(path);    // bound
```

`using` is an immutable declaration: it declares the binding itself, and both
`using let x = …` and `using var x = …` are rejected.

Two obligations on `dispose` implementations, neither checked by the compiler:
it must be **idempotent**, since a value may be disposed more than once, and it
must **not throw**, since it runs on unwind paths where a second exception
would displace the one being propagated.

`using` takes any `Disposable`, resource or not. A resource — a value holding
something the garbage collector cannot reclaim — carries `[Disposable.dispose]()` like
anything else, so `using` releases it normally rather than rejecting it or
skipping it.

A nullable operand — `Disposable | null`, `Own<R> | null` — is accepted:
the release is skipped when the value is null at scope exit, so a
fallible acquire needs no unwrapping to be scope-bound:

```zena
using f = maybeOpen(path);   // f: Own<File> | null
if (f != null) { read(f); }
// disposed at block exit — unless f is null, in which case nothing runs
```

Same-handle unions are one owner: `Own<A> | Own<B>` normalizes to
`Own<A | B>` (the spelling `Own<A | B>` is also legal directly), and
`using` or implicit drop releases it by dispatching on the value's
dynamic class. A union of plain `Disposable` classes releases the same
way. What stays rejected: a union mixing different handles (`Own<A> |
Borrow<B>` has no single release path), and an initializer that is
statically `null` — a `using` that can never release anything is
reported as a mistake.

A `Borrow<R>` is rejected, nullable or not. A borrow is temporary access
to something another party owns, and never releases what it points at.

`using` earns its keep on ordinary disposables — a lock guard, a tracing span,
a transaction. See [docs/design/ownership.md](design/ownership.md).

### Implicit drop

An owned resource is released when its binding's block exits, without a
`using`:

```zena
let f = open(path);   // f: Own<File>
read(f);              // a borrow: f stays live
                      // f.[Disposable.dispose]() runs here
```

The release runs on every path out of the block — falling off the end,
`return`, `break`/`continue`, and exception unwind — after a returned value
is computed, and in reverse declaration order when several bindings release
at one exit. A `using` on a resource is therefore redundant rather than
wrong: disposal is idempotent, so the second release does nothing.

A loop over a resource that is an `Iterable<T>`, an `Iterator<T>` or one
of their asynchronous forms is a borrow too. The loop reads the
resource's elements, and the binding stays live and is released where
its block exits:

```zena
let lines = openLines(path);   // lines: Own<Lines>, an AsyncIterable<String>
for await (let line in lines) {
  console.log(line);
}
                               // lines.[Disposable.dispose]() runs here
```

An `Own<R> | null` binding releases the same way, skipping the dispose
when the value is null — except a `let` initialized to literal `null`,
which can never hold anything to release.

A `var` owner binding releases too, and a store into it releases the
value it holds before the new one lands. A store into a binding a move
has emptied releases nothing and makes the binding live again:

```zena
var a = open('a');
a = open('b');          // releases 'a', then stores 'b'
consume(a);             // moves 'b' out: a is dead
a = open('c');          // releases nothing; a holds 'c' again
                        // 'c' is released here
```

That is how a method that replaces an owner field is used: it takes
`this: Own<this>` and returns `Own<this>`, and the caller writes
`h = h.replace(x)`. A `var f: Own<File> | null = null` qualifies as
well, filled by a later store. On unwind, the binding releases what it
holds at that point; while a value is moved out and not yet replaced,
whoever took it releases it.

An owned **parameter** releases at function exit under the same rule:
the function received ownership, so the function releases unless its
body moves the value onward. Passing a resource to `Own<R>` parameter
is therefore a complete handoff — the caller's binding dies at the
call, and the callee disposes what it was handed (or moves it further).
A consuming method (one declaring `this: Own<this>`) owns its receiver
the same way: unless the body moves `this` on — returns it, passes it to
an `Own<R>` parameter, or calls another consuming method on it — the
method releases it at exit, and once it has moved `this`, a later use of
`this` is a use-after-move error. `[Disposable.dispose]` is the
exception, since its exit is the release.
Constructors and async expression bodies are not yet covered. In an
`async` or `gen` body the release also runs on cancellation and on
generator disposal — a consumer that stops iterating cancels the frame
at its suspended yield, and the releases unwind with it.

### Owner fields

A field may hold an owner — but only in a `resource class`, because the
field's release obligation becomes the object's:

```zena
resource class Dir {
  entry: Own<File>;
  new(this.entry);
}   // disposing a Dir releases entry — no written dispose needed
```

A class whose only release action is its fields needs no written
dispose at all: the compiler synthesizes one that releases them.
Write your own when you have cleanup of your own — it runs first, and
the fields still release after it:

```zena
resource class LoggedDir {
  entry: Own<File>;
  new(this.entry);
  [Disposable.dispose](this: Own<this>): void { log('closing'); }
}   // dispose runs, then entry releases
```

The rules: the class must be a `resource class`; reading the field
yields a `Borrow` — `d.entry` is a `Borrow<File>`, never a second owner
— and a nullable owner field (`Own<File> | null`) reads as a nullable
borrow and is skipped by the release when null. Owner fields release in
reverse declaration order after the dispose body, so disposal is
transitive through whole ownership trees without forwarding code.

A `var` owner field takes a store as a move: `this.entry = next` moves
`next` into the field (a `Borrow` cannot be stored, and `next` is dead
afterwards) and first releases the value the field held, so the field
holds one live owner at a time. Storing `null` into a nullable owner
field releases the old value too. The receiver of the store must be an
owner — an `Own<Dir>` binding, or `this` in a method declaring
`this: Own<this>` — because through a borrow of the holder the value
being released could still be borrowed elsewhere. `??=` on an owner
field is not supported; write the conditional store as an `if`.

Inside a consuming method (one declaring `this: Own<this>` —
`[Disposable.dispose]`
above all) `this.entry` keeps its owner type, so the field can be
**moved out**: handed to a function taking `Own<File>`, moved into a
local, or returned to the caller. What the move leaves behind depends on
the field:

- A nullable `var` field (`var entry: Own<File> | null`) is **taken**: the
  move leaves `null` in it, which the release skips. A take may happen on
  any path, and a later store fills the field again. A nullable field that
  is not `var` cannot be moved out.
- A non-null field has nothing to leave behind, so only a dispose may
  move it out. The release glue skips it, and it is dead for the rest of
  the dispose: using it again is a use-after-move error, and so is a move
  on only some paths. A store into it after the move revives it, and the
  glue then releases what was stored.

```zena
resource class Slot {
  var entry: Own<File> | null;
  new(this.entry);
  take(this: Own<this>): Own<File> | null {
    return this.entry;   // a take: entry is null from here
  }                      // the Slot is released here, entry skipped
}
```

Moving fields into locals is also how a dispose takes
control of release order: the locals' scope-exit releases replace the
glue's. One case still
asks for ceremony: a subclass with owner fields under an _inherited_
dispose must declare an override (its body may be empty), because
how its releases compose with the superclass's cleanup is its decision
to write down.

A tuple may hold an owner, and a tuple that does is affine itself:

```zena
let t = (true, open('a.txt'));  // the owner moves into the tuple
take(t);                        // the tuple moves, like an Own<R>
let (_, file) = t;              // error: 't' may have been moved
```

Building the tuple moves the owner in. Passing, returning, rebinding or
storing the tuple moves it. Destructuring it, or matching it with a pattern
(`if (let (true, file) = t)`), moves the owners out to the new bindings and
the tuple with them. Reading an owner element by index (`t[1]`) borrows it,
as reading an owner field does. An unmoved tuple is released at scope exit,
each owner element in turn and the last first, and so is an owner bound by
destructuring; a union of tuples releases the owners of the member it holds.
An owner bound by an `if let`, `while let` or `match` pattern is released at
the end of its branch, one a `for`-`in` or `for await` loop binds at the end
of each iteration (and on the way out of a `break`, `continue` or `return`),
unless the body moves it, and a call, `new` or `await` whose result holds an
owner, used as a statement, has it released there. When an `if let` or
`while let` pattern does not match, the owners of the member the source does
hold are not released yet (#495).

Discarding an owner that way is a warning, which `zena build`, `run` and
`test` print, since the release is easy to miss:

```zena
await app.listen(8080);               // warning: released at once
let server = await app.listen(8080);  // runs for as long as `server` is held
```

A record may not hold an owner: a record converts by adaptation, which
copies, and a copy would duplicate the obligation.

The compiler releases a binding only where it still owns the value. A
`let` that something moves (a call taking `Own<R>`, `disown`, a
consuming method, rebinding) is released at the end of an arm that kept
it and at a `return`, `break` or `continue` taken before the move, as
below; an exception thrown before the move leaks it. A binding is left
alone when anything reassigns it,
captures it in a closure, or uses it in a position the compiler does not
recognize as a borrow. Left alone means what it always meant before
implicit drop: the value leaks unless something else releases it.

A move on one arm of an `if` or a `match` releases the binding at the
end of each arm that kept it, so it is uniformly dead after the merge —
and a use there is the use-after-move error either way:

```zena
let f = open(path);
if (handOff) {
  pool.give(f);   // moved
}                 // not handing off? released here
```

A `return`, `break` or `continue` that leaves the block before the move,
with the binding still live, releases it there:

```zena
let f = open(path);
if (!wanted) {
  return;         // released here
}
pool.give(f);     // moved
```

Release timing is observable when `dispose` has effects: a resource
declared in an inner block releases at that block's `}`, before the code
after it runs.

### Borrows and suspension

A `Borrow<R>` of a resource may not be live across a suspension point:
after an `await` or `yield` the owner's scope may have ended and
released the resource. An `async` function may use a borrow parameter
up to its first `await` — the body runs eagerly, inside the caller's
extent, until then — and a borrow derived after the last suspension is
fine. A generator may not take a restricted borrow parameter at all:
its body only runs once the caller holds the iterator. Declaring a
`Scoped` return lifts both rules — see "Scoped values" below.

```zena
let sizes = async (f: Borrow<File>): Future<i32> => {
  let n = f.size();          // before the first await: fine
  let x = await fetchLimit();
  return min(n, x);          // f itself may no longer be read here
};
```

`Borrow<T>` of an unrestricted type (`Borrow<i32>`, `Borrow<String>`)
has no owner to outlive, so neither rule applies.

### Scoped values

`Scoped<T>` from `zena:core` marks a value that may not be
duplicated and may not outlive the extent it derives from. A
first-class `Future<T>` is accepted where a `Scoped<Future<T>>` is
expected; there is no conversion back, and casts to or from `Scoped`
are rejected like the handle casts.

A second-class type (a scoped value, or a restricted `Borrow<R>`) may
not bind an ordinary generic type parameter: the generic body may
store, copy, or capture a `T`, and a second-class value may do none of
those, so `box(fut)` for `box = <T>(x: T) => …` is an error.

An owner (`Own<R>`, or a tuple holding one) may not bind an ordinary
type parameter either: the generic body may copy a `T`, and a copy of
an owner is a second owner of the same resource, released twice. So
`new Box<Own<File>>(f)` and `duplicate(file)` for
`duplicate = <T>(x: T): (T, T) => (x, x)` are errors. A generic over
resources spells the handle around its parameter instead, with `T` the
resource class: `hold = <T>(o: Own<T>): Own<T> => o`. An array or map
literal instantiates its collection as `new` does, so
`[open(a), open(b)]` and `{'a' => open(a)}` are errors too, except as
the argument of a `scoped T` parameter's `Array<T>` (below).

Declaring the parameter `scoped` admits such arguments:

```zena
let keep = <scoped T>(x: T): T => {
  return x;
};
```

`zena:core` exports `map`, `filter` and `take` for scoped
iterators: each consumes a `Scoped<Iterator<T>>` and derives a scoped
result, so a borrow-holding generator's elements can be transformed
before the loop that drives them.

`scoped` is contextual — a parameter named `scoped` still parses — and
composes with bounds (`<scoped T extends Disposable>`). The body of a
`scoped T` generic is checked at the strictest discipline any argument
could need: every `T` value is consumed exactly once per path (a move
to another `scoped` parameter, or a return, which counts the parameter
as its derivation source), and a `T` may not be stored in a field or
container or captured by a closure. An unrestricted instantiation —
`keep(42)` — is unaffected; the same body serves both. Storing `T`
values in containers inside such a body waits on the standard library
collections adopting the modifier themselves.

A class may declare `scoped T` too, and then its own fields may hold a
`T`: bare, as `WithDefault<T>`, or as the argument of another class's
`scoped` parameter. An instance carries its argument's restriction, so
a `Slot<Own<File>>` moves like the owner it holds and a
`Slot<Borrow<File>>` is second-class. Moving a `T` field's value out of
the object, by returning, binding or passing it, is a take: the field
must be a `var` that can be empty, and the move empties it. At a
first-class `T` the read is a copy and the field keeps its value. A
store into a `T` field that still holds a value replaces it: in a
`Slot<Own<File>>` the old owner is released, as a store into an owner
field releases one, while in a `Slot<Borrow<File>>` or a
`Slot<Unmanaged<File>>` it is only overwritten, since it was never the
object's. A scoped value must be consumed, so a store that would
replace one throws. A `Slot<Own<File>>` that nothing consumes is
released where it is dropped, as an owner is: the class's `[release]`,
synthesized when it declares none, releases what its `T` fields own. A
pattern that takes
such an instance apart (`let {value} = holder`) moves it, and the
owners go to the pattern's bindings. For `Option<Own<File>>` (the tuple
union `(true, Own<File>) | (false, _)`), the owner likewise moves out
with `if (let (true, value) = o)`, and an option nobody takes apart is
released where it is dropped.

```zena
class Slot<scoped T> {
  var #value: WithDefault<T> = defaultValue<T>();
  put(value: T): void {
    this.#value = value;   // consumes value; at Own<File>, releases the old one
  }
  take(): T {
    return this.#value as T;   // a take: at Own<File>, a second call fails
  }
}
```

Containers of scoped values exist in exactly two shapes. A signature
may say `Array<T>` under a `scoped T`, and a caller supplies it with
an array literal written directly in the argument position —
`Future.allSettled([read(a), read(b)])` — where a first-class future
coerces into the literal like anywhere else.

A combinator over scoped inputs has to await every one of them: a
result that settles early leaves the other inputs running with their
borrows, which is the abandonment the consumption rule prevents. So
`allSettled` is the combinator that serves scoped inputs (its loop
awaits each input inside a `try`), while `all`, `race` and `any`,
which settle on the first outcome, take only first-class futures.

Such a combinator's return type depends on its inputs, and the
`ScopedFrom<T, R>` type operator (declared in `zena:core`) says so:
it is `Scoped<R>` when `T` carries a scoped or restricted borrowed
type, and `R` otherwise. Inside the generic body the checker treats
it as `Scoped<R>`; at a first-class instantiation the caller sees a
plain `R`, so `Future.allSettled([tick(), tick()])` is an ordinary
future exactly as before. Binding such a literal
(`let arr = [fut1, fut2]`) or naming the container type in an
annotation is an error: the literal is consumed by the call it flows
into, which is what bounds its extent. `Awaited<T>` strips the
wrapper with the future — `Awaited<Scoped<Future<i32>>>` is `i32` —
so an all-style combinator's result array is ordinary first-class
data.

A scoped value follows the second-class storage rules — no fields,
container elements, record or tuple members, no closure capture — and
returning one requires a borrow parameter to derive from, exactly as
for a returned `Borrow`. On top of that it must be **consumed exactly
once on every path** out of its scope: a scoped future by `await` or by
a move (a return, or an argument to a `Scoped` parameter). Leaving one
unconsumed on any path is an error, and so is consuming it twice:

```zena
let fut: Scoped<Future<i32>> = fetch();
if (fast) {
  return await fut;
}
return 0;            // error: 'fut' must be consumed on every path
```

The annotation is what lifts the suspension rules, on function
expressions and methods alike (static methods included). An async
function that declares a `Scoped<Future<T>>` return (with one borrow
parameter to derive from) may hold its borrow across `await`: the frame's only
first-class escape is the returned scoped future, which cannot outlive
the borrow's extent. A generator may take restricted borrow parameters
when its return type is `Scoped<Iterator<T>>`; the caller consumes the
iterator with `for`/`in`, whose exit disposal runs on every path out of
the loop:

```zena
let read = async (f: Borrow<File>): Scoped<Future<i32>> => {
  let limit = await fetchLimit();  // f stays live across the await
  return min(f.size(), limit);
};

let fut = read(file);   // fut: Scoped<Future<i32>>
let n = await fut;      // consumed inside file's extent
```

### Futures of owners

A future whose value holds an owner, such as `Future<Own<File>>`, moves
like the owner it will deliver. `await f` consumes `f`: a second await
would deliver a second owner of the same resource, so awaiting `f`
again, or after passing it on or binding it to another name, is a
use-after-move error. `then` is rejected on such a future, because it
would hand the owner to a callback while the future still holds it. A
future of a first-class value may be awaited any number of times.

```zena
let f = load(path);   // f: Future<Own<File>>
let a = await f;
let b = await f;      // error: 'f' may have been moved
```

`Future` declares `scoped T` (see "Scoped values"), so this follows from
the class rules: reading a future's value takes it at a restricted `T`,
and the future refuses a second consumer, a waiter or a `tail return`
adopting it, by throwing. The checker sees the program's awaits; the
throw guards the callers it does not see.

A future of an owner that nothing consumes is released like the owner,
wherever an implicit drop runs: a binding at scope exit, a parameter
the body never awaits, a call used as a statement, a tuple element. A
future that has settled releases its value at once, and a pending one
releases it when it lands. The work producing the value keeps running,
since a future cannot cancel what is behind it.

```zena
async function cleanup(): Future<void> {
  let f = load(path);   // never awaited
}                       // the file is released once `f` settles
```

## 13. Compilation

### Dead Code Elimination

The Zena compiler performs aggressive dead code elimination (DCE) to produce
minimal WASM binaries. This tree-shaking operates at multiple levels:

- **Declaration-level**: Functions, classes, and interfaces that are not
  reachable from exported entry points are excluded from the output.
- **Type-level**: WASM types for intrinsic methods and fields are not generated
  if the intrinsic is not actually called.
- **VTable-level**: Classes with no virtual methods skip vtable generation
  entirely.

DCE ensures that standard library components (like `Map` or `Console`) are only
included in the output if they are actually used by the program. This is
critical for network delivery of WASM modules.

### Binary Size

Zena is designed to produce the smallest possible WASM binaries. Key
optimizations include:

- **Monomorphization**: Generic types are specialized at compile time, avoiding
  runtime type metadata.
- **Static dispatch**: Private and final methods use direct calls instead of
  vtable lookups.
- **Intrinsics**: Built-in operations compile to inline WASM instructions, not
  function calls.
- **No runtime**: Zena programs have no mandatory runtime overhead beyond
  WASM-GC's garbage collector.

A minimal Zena program can compile to as few as 41 bytes.

## 15. Grammar (Simplified)

```ebnf
Library ::= Declaration*

Declaration ::= ImportDeclaration | ExportStatement | VariableDeclaration | FunctionDeclaration | ClassDeclaration | InterfaceDeclaration | MixinDeclaration | DecoratorDeclaration | EnumDeclaration | TypeAliasDeclaration | SymbolDeclaration | DeclareFunction

// Statements appear in function bodies and blocks, never in a library body.
Statement ::= VariableDeclaration | UsingStatement | ExpressionStatement | BlockStatement | ReturnStatement | BreakStatement | ContinueStatement | IfStatement | WhileStatement | ForStatement

ExportStatement ::= "export" (VariableDeclaration | ClassDeclaration | InterfaceDeclaration | MixinDeclaration | DecoratorDeclaration | DeclareFunction)

DecoratorDeclaration ::= "decorator" Identifier TypeParameters? "(" ("var" | "let")? Identifier ":" Type ")" "{" ClassMember* "}"

Decorator ::= "@" Identifier ("." Identifier)* ("(" Arguments? ")")?

VariableDeclaration ::= ("let" | "var") Identifier "=" Expression ";"

UsingStatement ::= "using" ("let" Identifier (":" Type)? "=")? Expression ";"

ExpressionStatement ::= Expression ";"

BlockStatement ::= "{" Statement* "}"

ReturnStatement ::= "return" Expression? ";"

BreakStatement ::= "break" ";"

ContinueStatement ::= "continue" ";"

IfStatement ::= "if" "(" (Expression | LetPatternCondition) ")" Statement ("else" Statement)?

WhileStatement ::= "while" "(" (Expression | LetPatternCondition) ")" Statement

LetPatternCondition ::= "let" Pattern "=" Expression

ForStatement ::= "for" "(" ForInit? ";" Expression? ";" Expression? ")" Statement

ForInit ::= VariableDeclaration | Expression

Expression ::= ArrowFunction | AssignmentExpression | BinaryExpression | CallExpression | NewExpression | MemberExpression | ArrayLiteral | IndexExpression | TemplateLiteral | TaggedTemplateExpression | ThrowExpression | UnaryExpression

AssignmentExpression ::= (Identifier | MemberExpression | IndexExpression) ("=" | "+=" | "-=" | "*=" | "/=" | "%=") Expression

CallExpression ::= Expression "(" (Expression ("," Expression)*)? ")"

NewExpression ::= "new" Identifier "(" (Expression ("," Expression)*)? ")"

MemberExpression ::= Expression "." Identifier

ArrayLiteral ::= "[" (Expression ("," Expression)*)? "]"

IndexExpression ::= Expression "[" Expression "]"

TemplateLiteral ::= "`" TemplateSpan* "`"

TemplateSpan ::= TemplateChars | "${" Expression "}"

TaggedTemplateExpression ::= Expression TemplateLiteral

ThrowExpression ::= "throw" Expression

UnaryExpression ::= ("!" | "-") Expression

ArrowFunction ::= "(" ParameterList? ")" (":" TypeAnnotation)? "=>" Expression

ParameterList ::= Parameter ("," Parameter)*

Parameter ::= Identifier ":" TypeAnnotation

BinaryExpression ::= PrimaryExpression (Operator PrimaryExpression)*

PrimaryExpression ::= NumberLiteral | StringLiteral | Identifier | "(" Expression ")"

Operator ::= "+" | "-" | "*" | "/" | "%" | "&" | "|" | "&&" | "||"
```

### Destructuring

Zena supports destructuring for Records, Tuples, Arrays, and Classes.

#### Record Destructuring

```zena
let p = { x: 10, y: 20 };
let { x, y } = p;
let { x as a, y as b } = p; // Renaming
```

A trailing `...rest` binds a record of the fields the pattern does not
name, optional where they were optional. It works in `let`, in `match`
arms and in destructured parameters, and the value must be a record:

```zena
let { x, ...others } = { x: 1, y: 2, label: 'a' }; // others: {y: i32, label: String}

let total = ({ a, ...bc }: {a: i32, b: i32, c: i32}) => a + bc.b + bc.c;
```

A destructured parameter with a rest takes its type after the pattern
rather than on its fields, since field types would leave the rest
nothing. On a [row type](#row-generic-functions), the rest keeps the
row: in a function taking `p: {x: i32, ...R}`, `let {x, ...more} = p`
gives `more` the type `{...R}`.

#### Tuple Destructuring

```zena
let t = (10, 20);
let (a, b) = t;
let (first, , third) = (1, 2, 3); // Skipping elements
```

One `...rest` element, anywhere in the pattern, binds a tuple of the
elements the others do not take. The elements before it match the start
of the tuple and the ones after it the end:

```zena
let (head, ...tail) = (1, 'a', true);          // tail: (String, boolean)
let (first, ...middle, last) = (1, 2.5, 'x', true); // middle: (f64, String)
```

The rest is a name, in `match` arms too (`case (let a, ...rest)`). A
pattern naming more elements than the tuple has is an error. On a
[tuple row](#tuple-spreads-and-tuple-rows), the rest keeps the row, and
the pattern may not name an element at or after it.

#### Array Destructuring

Arrays (`FixedArray`, `GrowableArray`, and `Array` interface) can be destructured using bracket syntax `[...]`:

```zena
let [first, second] = [10, 20, 30];
let [a, , c] = [1, 2, 3]; // Skipping elements

// Rest patterns extract the remaining elements as a FixedArray
let [head, ...tail] = [1, 2, 3, 4];
let [...all] = [10, 20, 30];

// Destructuring in function parameters
let sumFirstTwo = ([x, y]: Array<i32>) => x + y;
```

#### Class Destructuring

Class instances can be destructured similar to records.

```zena
class Point {
  x: i32;
  y: i32;
}
let p = new Point(10, 20);
let {x, y} = p;
```
````
