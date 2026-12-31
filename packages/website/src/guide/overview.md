---
title: 'Language Overview'
description: 'The whole language in a few minutes: syntax, types, classes, pattern matching, and what Zena borrowed from where.'
---

Most of Zena in one page. If you write TypeScript, almost all of this will read
correctly on the first pass; the differences are called out where they matter.

For the exhaustive version, see the [quick reference](/reference/quick-reference/).

## Values and variables

```zena
let count = 42;        // immutable — `let` does not mean "block-scoped var"
var total = 0;         // mutable
total += 1;            // no ++ or --

let name: String = 'Zena';   // annotations optional where inference is obvious
```

Conditions take a `boolean`. There is no truthiness, and narrowing or mixing
signed and unsigned numbers requires an explicit `as` cast:

```zena
if (count) { }          // error: i32 is not assignable to boolean
if (count != 0) { }     // fine

let pi = 3.14;
let x: i32 = pi;         // error: narrowing requires an explicit cast
let y: i32 = pi as i32;  // explicit
```

## Functions

Top-level functions use `function` declarations; arrow functions are for
callbacks and closures.

```zena
function add(a: i32, b: i32): i32 {
  return a + b;
}

function greet(name: String, greeting: String = 'Hello'): String {
  return `${greeting}, ${name}!`;
}

greet('world');           // trailing arguments may be omitted
```

Parameter types are required on top-level functions; inside a body, inference
does the work. Closures get their parameter types from context:

```zena
let names = ['Alice', 'Bob'];
let upper = names.map((n) => n.toUpperCase());   // `n` is inferred
```

## Types

```zena
// Aliases name a shape. They are structural.
type Point = {x: f64, y: f64};
type Status = 'success' | 'failure';

// Distinct types are nominal — a new type, not an alias.
distinct type UserId = i32;
let id: UserId = 123 as UserId;
// let bad: UserId = 123;   // error

// Records and tuples are structural; classes and interfaces are nominal.
let origin: Point = {x: 0.0, y: 0.0};
let pair = (1, 'hello');
let {x, y} = origin;
```

Primitives are real machine types — `i32`, `i64`, `u32`, `u64`, `f32`, `f64`, and
`boolean` — while `String` and `BigInt` (`zena:bigint`) are immutable reference
types. References are non-nullable unless the type says otherwise.

## Classes

Fields are immutable by default. Constructors take `this.` parameters and an
optional initializer list, so there is no assignment boilerplate.

```zena
class Point {
  x: f64;                      // immutable (default)
  var label: String;           // mutable
  #id: i32;                    // private
  var(#hits) hits = 0;         // public getter, private setter

  new(this.x, this.label, this.#id);

  distanceTo(other: Point): f64 {
    return abs(this.x - other.x);
  }
}

class Pair<A, B>(first: A, second: B)   // case class: ==, hashCode generated
```

Interfaces are implemented explicitly, and mixins add behaviour:

```zena
interface Animal { speak(): void; }

mixin Friendly {
  greet(name: String): void { console.log(`Hello, ${name}!`); }
}

class Dog with Friendly implements Animal {
  speak(): void { console.log('Woof'); }
}
```

## Pattern matching

Sealed classes declare a closed set, so `match` can be checked for
exhaustiveness. Add a case and every incomplete `match` stops compiling.

```zena
sealed class Shape {
  case Circle(radius: f64)
  case Rect(width: f64, height: f64)
}

let area = (shape: Shape): f64 => match (shape) {
  case Circle {radius}: 3.14159 * radius * radius
  case Rect {width, height}: width * height
};

// Guards, and patterns in conditions and loops.
let describe = (shape: Shape): String => match (shape) {
  case Circle {radius} if radius > 10.0: 'a large circle'
  case Circle: 'a circle'
  case Rect {width, height} if width == height: 'a square'
  case _: 'a rectangle'
};

if (let (true, value) = maybe) { }
while (let (true, item) = iterator.next()) { }
```

## Collections

```zena
let frozen = [1, 2, 3];                   // immutable, a Wasm GC array
let buf = fixed([1, 2, 3]);               // fixed size, mutable elements
let list = growable([1, 2, 3]);           // growable
list.push(4);

let scores = {'Alice' => 95, 'Bob' => 87};

// Map.get returns an inline tuple of (found, value).
if (let (true, score) = scores.get('Alice')) { }

for (let item in list) { }
```

## Errors

`throw` and `try` are expressions, so they compose:

```zena
let value = try { parseJson(input) } catch (e) { defaultConfig };
let checked = if (ok) result else throw new Error('failed');
```

## Contracts and verification

Functions, methods, constructors, and loops can declare `requires`, `ensures`,
and `invariant` clauses (`unmarked`, `debug`, or `spec`), alongside `where`
refinement types and template literal types:

```zena
type Port = i32 where (self > 0 && self < 65536);

function withdraw(balance: i32, amount: i32): i32
  requires (amount > 0 && balance >= amount)
  ensures (result == balance - amount)
{
  return balance - amount;
}
```

Value Analysis verifies literals and guards on every check, and
`zena check --verify` / `zena build --verify` prove clauses with Zena's
integrated SMT verifier. See [Contracts](/guide/contracts/) and
[Formal Verification](/guide/verification/).

## Concurrency and workers

`async`/`await` with `TaskGroup` provides structured concurrency and
scoped cancellation on a single thread. For multi-core parallelism,
`zena:worker` provides `WorkerPool` and typed channels (`Sender<T>`,
`Receiver<T>`) across isolated instances of the same compiled program. See
[Concurrency Overview](/guide/concurrency/), [Async Programming](/guide/async/),
and [Workers](/guide/workers/).

## Libraries

ES-style imports. There are no globals in Zena, but every module has "prelude"
imports that are always available, such as `console`, `String`, `Array`, `Map`,
`FixedArray`, and `ContractError`.

```zena
import { min, max, sin, PI } from 'zena:math';
import { BigInt } from 'zena:bigint';

export let tau = 2.0 * PI;
```

## Borrowed from other languages

Zena is deliberately unoriginal. Nearly every feature is something that already
proved itself somewhere else:

| From               | What Zena took                                                                             |
| ------------------ | ------------------------------------------------------------------------------------------ |
| **TypeScript**     | Type annotation syntax, arrow functions, structural records, ES modules, template literals |
| **Dart**           | `this.` constructor parameters, initializer lists, mixins with `on` constraints            |
| **Scala**          | Sealed hierarchies, case classes, expression orientation, `match` as an expression         |
| **Swift**          | Immutability by default, `let`/`var`, no `++`/`--`, compound assignment only               |
| **Rust**           | Exhaustive matching, ranges, distinct newtypes, explicit numeric conversion                |
| **Kotlin**         | Non-nullable references by default, expression bodies, extension-style APIs                |
| **Eiffel / Dafny** | `requires`, `ensures`, `old()`, and loop `invariant` clauses                               |
| **Go**             | A small surface you can hold in your head; one obvious way to do things                    |

What Zena changed on purpose, rather than inherited:

- `let` means **immutable**, not "block-scoped mutable"
- Conditions take `boolean` — no truthiness
- No implicit numeric coercion
- No unchecked casts and no escape hatch from checking — there is no `any`,
  and primitives are never boxed implicitly
- Nothing is implicitly in scope, and types act only where they are named

The last one is the least familiar and has the widest consequences — it is what
lets the compiler check libraries in parallel and cache the results. See
[Why Zena?](/guide/why-zena/#compilation-fast-enough-to-stay-in-the-loop).

## Next

- [Your first program](/guide/first-program/) — build something end to end
- [Quick reference](/reference/quick-reference/) — every feature, with examples
- [Zena compared to TypeScript](/guide/comparisons/typescript/) — the differences in detail
