---
title: 'Type Declarations'
description: 'Declaring type aliases, structural types, generic aliases, distinct types, opaque types, and refinement types in Zena.'
---

In Zena, non-class types are declared using type declaration statements. Zena
distinguishes between **defining** new types and **aliasing** existing ones:

- **Type definitions** (`type`): Define compound structural types—records,
  tuples, function signatures, and unions—bound to a name (`type Point = {x:
f64, y: f64};`).
- **Type aliases** (`type`): Bind an alternative name or convenient synonym to
  an already-named type (`type Score = i32;`, `type StringList =
Array<String>;`).
- **Distinct types** (`distinct type`): Define new nominal types that share the
  underlying representation of an existing type with zero runtime overhead,
  preventing accidental substitution at compile time (`distinct type UserId =
i32;`).
- **Opaque types** (`opaque type`): Define encapsulated distinct types whose
  underlying representation is hidden outside their declaring file, preventing
  external code from forging values via casting.
- **Refinement types** (`type … where (…)`): Define a type with a condition
  that every value of it satisfies, checked where a value gets the type
  (`type Positive = i32 where (self > 0);`).

## Defining types with type

A `type` declaration binds an identifier to a type expression:

```zena
type Name = TargetType;
```

Depending on whether `TargetType` represents a compound structural shape or an
already-named type, the declaration serves as a **structural type definition**
or a **type alias**.

### Structural type definitions

When `TargetType` is an anonymous compound type, the declaration defines a new
reusable structural type:

#### Record types

Record types describe lightweight structured objects with named fields:

```zena
type Point = {
  x: f64,
  y: f64,
};

type UserProfile = {
  id: String,
  displayName: String,
  bio?: String, // Optional field
};

let origin: Point = { x: 0.0, y: 0.0 };
```

For more details on record types and optional properties, see
[Records](/reference/records/).

#### Tuple types

Tuple types represent fixed-length, ordered sequences of heterogeneously typed
values:

```zena
type GeoCoordinate = (f64, f64);
type KeyValuePair = (String, i32);

let pos: GeoCoordinate = (37.7749, -122.4194);
```

For details on heap-allocated and inline tuples, see
[Tuples](/reference/tuples/).

#### Function types

Function types describe the signature of arrow functions and callbacks:

```zena
type Predicate<T> = (item: T) => boolean;
type EventHandler = (eventName: String, payload: String) => void;

let isPositive: Predicate<i32> = (x) => x > 0;
```

#### Union types

A `type` declaration can define a union of states, variants, or scalar values:

```zena
type Status = 'pending' | 'running' | 'completed' | 'failed';
type HttpResponse = SuccessResponse | ErrorResponse;
```

For union mechanics, narrowing rules, and nullability, see
[Unions](/reference/unions/).

### Type aliases

When `TargetType` refers to an existing named type (such as a primitive, a
class, or a parameterized collection), the declaration creates a **type
alias**—a transparent synonym:

```zena
type Score = i32;
type NameList = Array<String>;

let points: Score = 100;
let total: i32 = points; // Valid: Score and i32 are completely interchangeable
```

Type aliases are transparent: the compiler treats the alias and its target type
as identical in every way. An alias can be used interchangeably anywhere the
underlying type is expected.

### Recursive type definitions

A type definition can reference itself within structural positions (such as
record fields or function parameters) where the self-reference is guarded behind
an indirection or nullability:

```zena
type LinkedList = {
  value: i32,
  next: LinkedList | null,
};

let list: LinkedList = {
  value: 1,
  next: {
    value: 2,
    next: null,
  },
};
```

Directly circular aliases without structural wrapping (such as `type A = A;` or
`type A = B; type B = A;`) are rejected by the compiler.

## Generic type definitions

Type declarations can declare type parameters, enabling reusable parameterized
definitions:

```zena
type Pair<T> = (T, T);
type Nullable<T> = T | null;
type Transform<T, U> = (input: T) => U;

let words: Pair<String> = ('hello', 'world');
let parseNumber: Transform<String, i32> = (s) => parseInt(s);
```

### Type parameter constraints

Type parameters on type definitions can specify subtyping constraints using the
`extends` clause:

```zena
type NamedContainer<T extends HasName> = {
  item: T,
  label: String,
};
```

### Inline tuple definitions for multi-value returns

A type definition can name a tuple union, and `inline` on the name returns it
unboxed, typically for zero-cost multi-value or result returns:

```zena
type Result<T, E> = (true, T) | (false, E);

export function checkedSubtract(a: i32, b: i32): inline Result<i32, String> {
  if (b > a) {
    return (false, 'underflow');
  }
  return (true, a - b);
}
```

An inline type is unboxed into several WebAssembly values, so it can only be a
function's result, a parameter, or a `let` in a function body. A struct field,
a `var` or a container's type argument holds a value in memory, and an inline
type there is rejected:

```zena
class Holder {
  // Compile error: an inline type can only be a function's result, a
  // parameter or a `let`
  last: inline Result<i32, String>;
}
```

To take an inline result apart, use pattern destructuring:

```zena
if (let (true, value) = checkedSubtract(10, 2)) {
  console.log(`Result: ${value}`);
}
```

## Distinct types with distinct type

A `distinct type` declaration creates a new nominal type that shares the exact
underlying representation of its target type, but is treated as a separate,
incompatible type by the compiler:

```zena
distinct type UserId = i32;
distinct type OrderId = i32;
distinct type Milliseconds = i64;
distinct type Meters = f64;
```

### Compile-time distinction without runtime cost

Distinct types provide domain safety by preventing accidental substitution:

```zena
let userId = 42 as UserId;
let orderId = 42 as OrderId;

function fetchUser(id: UserId) { ... }

fetchUser(userId);  // Valid
fetchUser(orderId); // Compile error: Type mismatch: 'OrderId' is not assignable to 'UserId'
fetchUser(42);      // Compile error: Type mismatch: 'i32' is not assignable to 'UserId'
```

At runtime, distinct types are completely erased to their underlying storage
types (`i32`, `i64`, `f64`, or reference pointers). There is no wrapper object,
no boxing allocation, and zero memory overhead.

### Nominal incompatibility between twin definitions

Even if two distinct types have identical underlying types, they are mutually
incompatible:

```zena
distinct type Width = f64;
distinct type Height = f64;

let w: Width = 100.0 as Width;
let h: Height = w; // Compile error: Type mismatch: 'Width' is not assignable to 'Height'
```

## Opaque types with opaque type

While `distinct type` prevents accidental assignment, anyone in the codebase can
convert a raw value into a distinct type by writing an explicit `as` cast:

```zena
distinct type PositiveInt = i32;

// Any file can bypass validation:
let invalid = -5 as PositiveInt;
```

An `opaque type` solves this by restricting conversions. An opaque type is a
distinct type that can only be cast **into** within the source file that
declares it:

```zena
// id.zena
export opaque type ValidId = String;

export function parseId(raw: String): ValidId {
  if (raw.length == 0) {
    throw new Error('ID cannot be empty');
  }
  // Legal: casting to ValidId inside id.zena
  return raw as ValidId;
}
```

### File-level boundary enforcement

Outside `id.zena`, explicit casts to `ValidId` are rejected at compile time:

```zena
// main.zena
import { ValidId, parseId } from './id.zena';

let valid = parseId('usr_123'); // Valid: produced by the declaring module's factory

// Compile error: Cannot cast to opaque type 'ValidId'
let forged = 'usr_fake' as ValidId;
```

This guarantees that every `ValidId` instance in the program was constructed by
`parseId` and satisfies its invariants. The declaring file serves as the single,
auditable authority for minting values.

### Allowed operations outside the declaring file

Opacity restricts _forging_ new values, not using existing ones. Outside the
declaring file, consumers may:

1. **Cast out to the underlying representation**:
   ```zena
   let rawStr: String = valid as String; // Valid
   ```
2. **Cast identical or overlapping types (redundant casts and narrowing)**:
   ```zena
   let unwrap = (id: ValidId | null): ValidId => id as ValidId; // Valid: null narrowing
   let same: ValidId = valid as ValidId;                        // Valid: redundant
   ```

Because `opaque` implies `distinct`, opaque types also enjoy zero runtime
overhead and erase directly to their backing representation.

## Refinement types with where

A refinement type is a type together with a condition that every value of it
satisfies. The condition follows `where`, in parentheses, with `self` standing
for the value:

```zena
let MAX_WIDTH = 64;

type Positive = i32 where (self > 0);
type Width = i32 where (self >= 1 && self <= MAX_WIDTH);
type NonEmpty = String where (self != '');
type Range = {lo: i32, hi: i32} where (self.lo <= self.hi);
type Ordered = (i32, i32) where (self[0] <= self[1]);
```

A function that takes a `Positive` does not check its argument: the type says
the check was already made. The check happens once, where a value gets the
type.

The type before `where` is a number, a boolean, a `String`, an enum, a record
type that names all its fields or a tuple that is not `inline`, or a distinct
type or a refinement type over one of those. A refinement type is
declared at the top level of a file. It is distinct already, so `distinct` and
`opaque` are not written on it, and it is erased at run time as a distinct
type is.

The condition is a boolean expression that changes nothing and reads nothing
that can change. It can read `self`, literals and `let`s declared at the top
level, and call functions that do the same.

Refinement types are in progress. A class or an array before `where` is not
built yet.

### Making a value

A value gets a refinement type in one of three ways.

**A literal** written where the type is expected is checked at compile time:

```zena
let p: Positive = 5;  // Valid
let w: Width = 64;    // Valid: the condition reads MAX_WIDTH
let z: Positive = 0;  // Compile error: 0 is not of type 'Positive': Positive requires (self > 0).
```

The compiler evaluates integer, string and boolean literals, top-level `let`s
initialized with a literal, comparisons, `&&`, `||`, `!`, `+`, `-`, `*` and
`%`. A literal for a type whose condition has anything else, such as a call,
is a compile error: cast it instead. A record or tuple literal is not checked
at compile time either, so it is cast: `{lo: 0, hi: 1} as Range`.

**A cast** checks the condition when the program runs, and throws a
`ContractError` when it is false:

```zena
function toPositive(n: i32): Positive {
  return n as Positive; // throws when n <= 0:
                        // Positive requires (self > 0) does not hold
}
```

**A test** with `is` evaluates the condition and gives a boolean. Where the
test is true, the value has the refinement type:

```zena
function halfOrZero(n: i32): i32 {
  if (n is Positive) {
    return half(n); // n is a Positive here
  }
  return 0;
}
```

A `match` arm that names the type is the same test. The matched variable has
the type in the arm, `as` binds the value with the type, and the pattern can
be inside a tuple or record pattern:

```zena
function halfOrZero(n: i32): i32 {
  return match (n) {
    case Positive: half(n) // n is a Positive here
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

Such an arm does not cover the type it tests, so a `match` over an `i32`
still needs an arm for the values that fail the condition.

Nothing else is assignable to a refinement type:

```zena
let n: i32 = 5;
let p: Positive = n; // Compile error: Type mismatch: 'i32' is not assignable to 'Positive'.
```

The value that is cast or tested has the type before `where`. A record with
more fields does not: a record type is closed, and a cast to a record type
with fewer fields makes a new record. So that cast is written first, and the
condition is checked on the new record:

```zena
function rangeOf(tagged: {lo: i32, hi: i32, tag: i32}): Range {
  return (tagged as {lo: i32, hi: i32}) as Range;
}
```

### Using a value

A value of a refinement type is a value of the type before `where`, with no
cast. It is assignable to that type, and operators, conditions, loops,
patterns, template literals and members read it as that type:

```zena
function half(p: Positive): i32 {
  return p >> 1;
}

function shout(name: NonEmpty): String {
  return name + '!';
}
```

A value of a refinement type over a record or a tuple is read as the record or
the tuple, with its fields, an index, a destructuring pattern and `==`:

```zena
function width(range: Range): i32 {
  let {lo, hi} = range;
  return hi - lo;
}
```

The result of an operator is the type before `where`, never the refinement
type. `p - 1` is an `i32`, since it can be zero:

```zena
function double(p: Positive): Positive {
  return p * 2; // Compile error: Type mismatch: 'i32' is not assignable to 'Positive'.
}
```

### Refining a refinement type

The type before `where` can itself be a refinement type. A value of the new
type satisfies both conditions:

```zena
type Even = Positive where (self % 2 == 0);
```

A cast of an `i32` to `Even` checks the condition of `Positive` and then the
condition of `Even`. A cast of a `Positive` checks the condition of `Even`
alone. An `Even` is assignable to `Positive` and to `i32`.

### Tests and variables that change

A class type narrowed by `is` is checked again where the value is read. A
refinement type is erased, so nothing checks its condition again. A test
therefore narrows only what cannot have changed since the test:

- a `let` or a parameter;
- a `var`, until it is assigned, in the function that declares it;
- a field declared without `var`, read through one of those.

A `var` is not narrowed to a refinement type inside a closure, when a closure
assigns it, or when it is declared at the top level of a file. Copy it to a
`let` and test the `let`:

```zena
var limit = 10;

function halfLimit(): i32 {
  let current = limit;
  if (current is Positive) {
    return half(current);
  }
  return 0;
}
```

### Exports and external functions

The host of a program, such as the JavaScript that calls its exports, sees
the type before `where` and is held to no condition. So by default a build
fails when a refinement type is in a signature the host sees: a parameter or
the result of an exported function of the file the build starts from, the
type of an exported variable there, or a parameter or the result of an
`@external` function.

```zena
export function half(n: Positive): i32 { // Error in `zena build`
  return n >> 1;
}
```

Take the type before `where` and cast, so that the program checks what the
host passed:

```zena
export function half(n: i32): i32 {
  return (n as Positive) >> 1;
}
```

A file that other files import can export a function that takes a
`Positive`: the rule is about the file a build starts from.
`--host-refinements` on `zena build` and `zena run` chooses what a build does
instead:

- `check` builds the first `half`, and the program checks each value the host
  hands it: an argument of an exported function, a value written to an
  exported variable, the result of an `@external` function. `half(-4)` from
  the host throws as the cast would. The type has to be the refinement type
  itself: a `FixedArray<Positive>` in such a signature is still an error.
- `trust` builds the program as written, and the program then relies on the
  host for the condition.

## Conversions and casting

Values are converted between distinct types and their underlying types using the
`as` operator.

### Primitive and scalar conversions

Converting to a distinct type requires an explicit `as` cast:

```zena
distinct type Celsius = f64;
distinct type Fahrenheit = f64;

let c = 100.0 as Celsius;
let raw = c as f64;
```

Arithmetic operations on distinct types require casting to the underlying scalar
or defining explicit operator overloads:

```zena
let nextTemp = ((c as f64) + 1.0) as Celsius;
```

### Container invariance and anti-forging

Because distinct and opaque types share their representation with their
underlying types, generic containers such as `Array<T>` have identical physical
layouts in memory for `Array<i32>` and `Array<UserId>`.

However, generic collections are statically invariant. You cannot assign an
`Array<i32>` to an `Array<UserId>`:

```zena
let numbers: Array<i32> = [1, 2, 3];
let userIds: Array<UserId> = numbers; // Compile error: Type mismatch
```

Furthermore, casting a container across an opaque type boundary is caught and
rejected by the compiler as an indirect forge:

```zena
// main.zena
import { Token } from './token.zena'; // opaque type Token = i32

let rawTokens = [1, 2, 3];

// Compile error: Cannot cast to opaque type 'Token'
let forged = rawTokens as Array<Token>;
```
