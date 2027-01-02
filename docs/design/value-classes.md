# Value Classes and Column Arrays

Two features for data that should not cost an object per value:

- A **value class** is a class whose instances have no identity. The
  compiler can then pass one to a function as its fields and return one
  as several wasm results, without making an object.
- A **column array**, `ColumnArray<T>`, is a growable array of records,
  tuples, unions of them, or value classes that keeps each field in an
  array of its own, like Zig's `MultiArrayList`.

```zena
value class Complex(re: f64, im: f64) {
  operator +(other: Complex): Complex {
    return new Complex(this.re + other.re, this.im + other.im);
  }
}

type Particle = {x: f32, y: f32, mass: f32, alive: boolean};

let particles = new ColumnArray<Particle>();
particles.push({x: 0.0, y: 1.0, mass: 2.0, alive: true});

var total: f32 = 0.0;
for (let {mass} in particles) {
  total += mass; // reads the mass column and nothing else
}
```

Neither is built. This document proposes both, and the one compiler
feature they share: an array whose element type is an inline type
("Background" says what that is). The umbrella issue for value types
is #140. The library that motivates
value classes is #890 (`Complex`, `Vec2`, `Vec3`, `Vec4`), and
`zena:time` has eight classes written to become value classes
([time.md](time.md)).

## Background

Records and tuples already have value semantics
([records-and-tuples.md](records-and-tuples.md) §3.1). `===` on a
record is an error, so no program can tell whether two equal records
are one object or two, and the compiler may copy, split or rebuild a
record wherever it likes. A record held as a struct of its own on the
heap is **boxed**; a record held as its fields, in wasm locals,
parameters or results, is not. The compiler avoids boxing in two ways,
and `inline` turns the choice into a guarantee:

- **Argument explosion.** When the module does not export a function,
  the compiler passes each record parameter of the function as one
  wasm parameter per field ([argument-explosion.md](argument-explosion.md)).
  The function's record result, likewise, is returned as one wasm
  result per field.
- **Inline results.** A function declared to return `inline (A, B)`
  returns its tuple as two wasm results
  ([multi-return-values.md](multi-return-values.md)).
- **`inline T` on a parameter or a `let`** is never boxed. Storing
  such a binding in a field or an array element, capturing it in a
  closure, or passing it for a parameter that is not `inline` is a
  compile error ([inline-parameters.md](inline-parameters.md)). A
  call's inline result is different: the caller may store it, and the
  value is boxed at that store.

`inline` applies to tuples, closed records (record types with a fixed
set of fields, with no `...` for more) and unions of tuples or of
records. This document says such a type **has an inline form**, and
calls `inline T` an **inline type** and its values **inline values**.
The compiler holds an inline value as a list of **slots**, which are
wasm values. `InlineLayout` in `codegen/type-mapping.zena` computes the
slots of a type. A tuple or a record has one slot per field. In a union
of tuples, the tuples start with different literals, such as `true` and
`false`; that first element is the union's **discriminant**, and it
tells which tuple a value is. The union's tuples share slots: where
two tuples have elements of the same wasm type at one position, one
slot holds both. So `inline (true, i32) | (false, _)` has two slots, an
`i32` for the discriminant and an `i32` for the value, and the `_`
takes none.

A class instance has identity. `a === b` asks whether `a` and `b` are
one object. An `IdentityMap` uses the object as its key, and a
`WeakMap` holds a reference to its key object. So the compiler has to
keep each instance as one heap object for as long as it lives, even
for a `final class` whose fields are all `let`, and `Complex` written
as a class allocates on every `+`.

## Value classes

### Declaration

`value class` declares one, with a parameter list as a case class has
or with a body, and it may be generic. It cannot be abstract, and the
first version takes no mixins:

```zena
value class Complex(re: f64, im: f64);

value class Date implements Hashable {
  #bits: i32;

  new(year: i32, month: i32, day: i32)
    requires (month >= 1 && month <= 12)
    : #bits = (year << 9) | (month << 5) | day;

  year: i32 {
    get {
      return this.#bits >> 9;
    }
  }
}
```

A value class has methods, getters, operators, private fields,
constructors, contracts and invariants, as a class has. It differs in
what its instances cannot do:

- **No identity.** `===` and `!==` on a value class operand are errors,
  as on a record. Using a value class as the key type of an
  `IdentityMap` or a `WeakMap`, or as the type of a weak reference, is
  an error at that type argument.
- **No mutation.** Every field is a `let` field; a `var` field is an
  error. A method cannot assign to `this.x`. A field may hold a
  reference to a mutable object, such as a `GrowableArray`.
- **No subclasses.** A value class extends no class, and no class
  extends it.

`new Complex(1.0, 2.0)` makes a value. It allocates only where the
value is boxed (see "Representation" below). The `new` stays anyway,
so that constructing a value reads the same as constructing an object,
and a `final class` can become a value class
without changing its callers. A constructor runs and checks its
contracts and the class's invariants, as any constructor does. Since
the fields never change after it, an invariant is checked once, at the
end of the constructor.

### Equality and hashing

A value class gets `operator ==` and `hashCode()` from its fields, as a
case class does (language reference, "Case Classes"): `==` compares the
fields in declaration order with the `==` of each field's type (for a
field that holds a class without its own `operator ==`, that compares
identity), and `hashCode` combines the fields' hashes. A value class
may declare either one itself, as a case class may: a value class with
floating-point fields might decide how `NaN` compares.

### Representation

A value class is held one of two ways, as a record is:

- **Boxed**: a wasm GC struct with the fields, immutable, of a struct
  type that has no subtypes. A class's struct today has a reference to
  the class's method table (its vtable) in field 0. A value class's
  struct has none. Every method of a value class is called directly,
  since nothing overrides it, and a call through an interface goes
  through the interface table ("Interfaces" below). Wasmtime gives an
  object a 16-byte header and rounds its size up to a multiple of 16
  bytes, so a struct of two `f64` fields takes 32 bytes without a
  method table and 48 with one ([compiler-memory.md](compiler-memory.md)).
- **As fields**: the fields as separate wasm values, with no struct.

Two value classes with the same fields need two struct types, or `x is
Complex` could not tell a `Complex` from a `Point` in a union of the
two. In wasm GC, two struct types with the same fields, each in a
recursion group of its own, are the same type. The compiler already
handles this for classes: it puts such struct types together in one
recursion group, where each has its own position and so is a type of
its own (the rec group code in `wasm-module.zena`). A value class's
struct goes through the same code.

The compiler chooses between the two forms as it does for a closed
record. A value is boxed where the program stores it in a field, an
array element, a union, an interface value or a generic container, or
passes it to an exported function. Elsewhere the compiler may hold it
as fields: argument explosion passes a value class parameter as its
fields and returns a value class result as several wasm results, and a
`let` can hold the fields. Methods and getters take `this` as its
fields, so calling `c.re` or `a + b` on a value that is held as
fields boxes nothing. A caller that holds a boxed value reads the
fields out of the struct to make the call.

`inline Complex` is the guarantee, with the rules of
[inline-parameters.md](inline-parameters.md): a parameter or a `let`
of that type is never boxed, and storing one in a field is an error at
that use. A result of that type is returned as slots. The slots of a
value class are the slots of its fields, private ones included, in
declaration order.

### Interfaces

A value class may implement interfaces. A value of an interface type
is a fat pointer: a struct of two fields, the object and the table of
the class's functions for that interface (the interface table).
Converting a `Complex` to an interface type boxes it and allocates the
fat pointer, as it does for any class. A call through the interface
calls a function in the interface table, which reads the fields from
the struct and calls the method.

A test such as `shape is Drawable`, on a value whose class the compiler
does not know, reads the class's method table to find its interface
tables ([interface-type-tests.md](interface-type-tests.md)). A value
class has no method table. So the test starts with one `ref.test` for
each value class that implements the tested interface and that the
operand's static type admits, before it reads a method table. For a
struct type with no subtypes, Wasmtime compiles a `ref.test` to one
comparison of type indices ([struct-finality.md](struct-finality.md)).
A program has few value classes that implement any given interface, so
there are few of these tests. The other choice, a method table field
in every value class struct, costs every instance the 16 bytes above.

### Unions, null and type tests

A boxed value class is a reference, so `Complex | null`, `Complex?` and
`Complex | String` are allowed and hold the boxed form. `x is Complex`
and `case Complex {re, im}` test the struct type. A value of type
`inline Complex` is never null, and `inline Complex | null` is an
error.

### Generics

A generic value class is specialized for each type argument, as a
generic class is: `value class Pair<A, B>(first: A, second: B)`. A
value class as a type argument is its boxed form: `Array<Complex>`
holds references to `Complex` structs, one object each. The compact
array of value classes is a column array ("Arrays of an inline type"
below).

### Messages

A value class can be sent to a worker when it implements `Sendable`
and its fields' types are Sendable, the rule for a class. The message
encoder writes its fields, and the decoder makes a value from them
without running a constructor, as it does for a class. A value class
has no identity, so the encoder writes a value each time it meets one,
without the number that a class instance gets on its first appearance
in a message
([concurrency.md](concurrency.md), "How the encoder knows an
instance").

## Arrays of an inline type

`FixedArray<inline T>` is an array whose elements are values of the
inline type `inline T`. The compiler stores it as one wasm array per
slot of `T`'s `InlineLayout`:

```zena
type Point = {x: f32, y: f32};

let points = new FixedArray<inline Point>(1000, {x: 0.0, y: 0.0});
// one (array mut f32) for x, one for y

points[3] = {x: 1.0, y: 2.0};   // two array.set
let {x} = points[3];           // one array.get, from the x column
```

`T` is any type that has an inline form: a tuple, a closed record, a
union of tuples or of records, and, once they exist, a value class. A
union gets a column for each of its slots, the discriminant's
included. A
reference field gets a column of references. `Option<T>` in the
standard library is the union `(true, T) | (false, _)`, so
`FixedArray<inline Option<i32>>` is an `i32` column of discriminants
beside an `i32` column of values.

An element in the array is never boxed: storing one writes its slots
into the columns, and reading one reads the slots out. An element read,
`points[3]`, is an inline value in the way a call's inline result is.
It can be destructured, read field by field, passed to an `inline`
parameter or bound by `let p: inline Point = points[3]`, and none of
these makes a box. Where the program stores it in a field or an array
of boxed points, it is boxed at that store, as a call's inline result
is ("Background").

### Representation

A `FixedArray<inline T>` value is a reference to a struct holding the
length and one array reference per column. The length is in the struct
because a type with no slots, such as an empty record, has no column to
read it from.

For an element read, the compiler emits one comparison of the index
with the length in the struct, and then one `array.get` per column.
Wasm checks the bounds of each `array.get` too, but after the
comparison those checks cannot fail. The compiler's intermediate
representation, ZIR, would mark these reads as unable to trap, so that
its dead code elimination removes the read of a column whose value
nothing uses. ZIR has no such mark today: `dce.zena` keeps every
`array_get`, because one out of bounds traps. Without the mark,
`let {x} = points[3]` would still read the `y` column.

### Operations

The first version has what `ColumnArray` needs:

- `new FixedArray<inline T>(length, initial)`, which fills each column
  with the initial value's slot;
- `length`;
- `[i]` and `[i] = value`;
- a copy of a range from one array to another, one `array.copy` per
  column, for growing;
- an array of a given length with no initial value, for spare
  capacity. Each column is made by `array.new_default`, which fills it
  with zeros and nulls, as `GrowableArray` makes its buffer today
  (`__array_new_empty`). So a column of references is nullable in wasm.
  Like `__array_new_empty`, this is for the standard library only:
  `ColumnArray` writes an element before it reads it, and a program
  cannot reach the nulls.

`FixedArray<inline T>` is a different type from `FixedArray<T>`, and
neither is assignable to the other, since converting one means copying
every element. It implements no interfaces in the first version:
`Array<T>`'s methods return a boxed `T`.

## `ColumnArray<T>`

`ColumnArray<T>` is a growable column array, in `zena:collections`.
It is an ordinary class of the standard library, written on
`FixedArray<inline T>` as `GrowableArray<T>` is written on
`FixedArray<T>`:

```zena
export final class ColumnArray<inline T> {
  var #columns: FixedArray<inline T>;
  var #length: i32 = 0;

  push(value: inline T): void { … }
  pop(): inline T requires (this.length > 0) { … }
  operator [](index: i32): inline T { … }
  operator []=(index: i32, value: inline T): void { … }
  swapRemove(index: i32): inline T { … }
  length: i32 { get { return this.#length; } }
}
```

`class ColumnArray<inline T>` declares a type parameter whose argument
must have an inline form. The argument is written without `inline`:
`ColumnArray<Particle>` is allowed, and `ColumnArray<String>` is an
error at the type argument. Inside the class, `inline T` is the inline
form of the argument and `T` is its boxed form.
[multi-return-values.md](multi-return-values.md) already reserves this
spelling for the constraint. The nearest thing that exists today is
`inline? T`, written where a type parameter is used, in a generic
alias or signature: it makes a tuple argument inline and leaves any
other argument boxed.

The compiler recognizes a `for … in` loop over a `ColumnArray`, as it
recognizes one over a `GrowableArray`, and compiles it as a loop over
the indexes with the element bound as an inline value.
`for (let {mass} in particles)` therefore reads the mass column alone,
after dead code elimination. A loop through the `Iterator<T>` protocol
would box each element: `next()` returns
`inline (true, T) | (false, _)`, and `T` in that tuple is a type
argument, whose values are boxed.

### Name

`ColumnArray` names the layout with the word that column stores and
data frames use for it, and matches the names of the other arrays
(`FixedArray`, `GrowableArray`, `ByteArray`). "List" is not a word
Zena's collections use, which rules out `MultiArrayList`. Other names
considered: `StructArray` (Zena has no structs), `SoaArray` (an
abbreviation), `ParallelArray` (suggests parallel execution), `Columns`.

### Column views

Zig hands out a field's column as a slice, `items(.mass)`, which a loop
or a SIMD kernel can take as a plain array. Zena has no way to name a
field as a value, so the first version has no column views.
Destructuring in a loop reads one column, which covers a scan over one
field.

Writing one field of an element writes every column:
`particles[i] = {...particles[i], alive: false}` reads all four slots
and writes all four. Dead code elimination removes the read of
`alive`, whose old value is not used. The other three reads and all
four writes stay, since the compiler does not know that the `x`, `y`
and `mass` columns already hold the values written to them.

A later step could add a synthesized member with one view per field,
`particles.columns.mass`, whose type the compiler derives from the
record: `{x: Column<f32>, y: Column<f32>, mass: Column<f32>, alive:
Column<boolean>}`. Each view holds a column and the length, and gives
`[i]`, `[i] =` and `length`. Deriving a type from a record's fields is
new to the checker, and whether a value class's private fields would
get views needs deciding, so this is left out of the first version.

## What the compiler needs

For column arrays of records and tuples:

1. The `inline T` constraint on a type parameter, checked at each
   instantiation. When the class is specialized for an argument,
   `inline T` in its body becomes the argument's inline type and `T`
   the argument, by extending what `inlineOf` in `types.zena` does for
   `inline? T`.
2. `FixedArray<inline T>` as a type: the checker allows `inline` in
   that type argument, and nowhere else in a type argument.
3. Its representation and operations in code generation: a struct
   type for each element layout, element reads and writes that become
   one array operation per slot, the copy, and the two ways of making
   one (with an initial value, and with spare capacity).
4. Element reads that cannot trap, and their removal by `dce.zena`.
5. `ColumnArray` in `zena:collections`, and its `for … in` loop.

For value classes:

1. Parsing `value class`, and the checker's rules: no `var` field, no
   `extends` in either direction, `===` and identity-keyed containers
   rejected, derived `==` and `hashCode`.
2. The boxed struct without a method table, in its rec group.
3. The inline form: `InlineLayout` for a value class, `inline C` for a
   value class `C` in every position where `inline` is allowed, and
   argument explosion and multi-value results for value class
   parameters and results, with the code that does this for closed
   records.
4. `this` passed as fields to methods and getters, and constructors
   that produce fields.
5. Conversion to an interface type, and the `ref.test`s for interface
   tests.
6. Message encoding without instance numbers.

## Stages

1. `FixedArray<inline T>` for tuples, closed records and unions of
   them; the `inline T` constraint; removable element reads;
   `ColumnArray<T>`.
2. Value classes without interfaces: declaration, rules, the boxed and
   inline forms, equality, explosion, and value classes as elements of
   a column array.
3. Value classes that implement interfaces, `Sendable` included.
4. The `zena:time` classes and the #890 library as value classes.
5. Column views, if programs written against the first version need
   them.

Column arrays come first because they need no new kind of declaration:
a column array of records is useful on its own. A value class then
goes into a column array through the `InlineLayout` its fields give
it, with no more work in the array code. Each stage adds portable tests
under `tests/language/`, and the first two add an entry to the language
reference.

## Decisions

Not decided, each with the choice this document makes:

- **The keyword.** `value class`. It says what the class gives up
  (identity), and Kotlin and Java's Valhalla use the same words for the
  same idea. `zena:time`'s documentation already calls its classes
  future value classes.
- **The collection's name.** `ColumnArray`.
- **Whether `FixedArray<inline T>` is public.** Public. It is the
  fixed-length column array, for data whose size is known when it is
  made, such as a mesh's vertices, and a program can build its own
  growable variant on it as `ColumnArray` does.
- **Whether a value class may declare its own `==` and `hashCode`.**
  Yes, as a case class may.
- **Interface tests on value classes.** A `ref.test` per value class.

## Alternatives considered

**`struct` or `inline class` as the keyword.** `struct` suggests C's
layout guarantees, and Wasm GC already calls its heap objects structs.
`inline class` would give `inline` a second meaning: `inline T` is a
guarantee that one use of a type is never boxed. A value class is a
fact about the type, and its values are boxed where the program stores
them in a field or a generic container.

**Mutable fields with copy semantics, as Swift's structs have.** A
`var` field would make `a.x = 1` change a copy, and every assignment
and argument a copy, which programs can observe. Records are immutable,
and a value class follows them. A changed value is a new value:
`new Complex(c.re, 0.0)`.

**Inferring value classes from `final class` with immutable fields.**
Such a class still has identity, and a program may depend on it with
`===` or an `IdentityMap`. Taking identity away has to be something the
author declares.

**`GrowableArray<inline T>` instead of a new class.** `GrowableArray`
implements `Array<T>`, `MutableArray<T>` and `Iterable<T>`, and its
methods take and return `T` and functions over `T` (`map`, `filter`,
`sort`). Each of those would have to accept inline element types, which
is generic code over inline type arguments in general. `ColumnArray`
keeps inline type arguments inside one class written for them.

**A `ColumnArray` built into the compiler.** The compiler would produce
the class's layout and methods itself. With `FixedArray<inline T>` the
compiler provides the storage and the `for … in` loop, and growth,
`pop` and `swapRemove` are library code that can change without a
compiler change.

**Reading an element's columns only when a field is read.** Holding
`points[3]` as the array and the index, and reading a column at
`p.x`, would read the column after any write made in between. The
element would then not behave as a value: after
`let p: inline Point = points[3]; points[3] = q;`, `p.x` must still
read the old `x`. The reads happen
at `points[3]`, and the unused ones are removed.
