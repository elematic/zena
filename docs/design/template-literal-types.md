# Template Literal Types

Status: **Implemented.**

A template literal type describes a set of `String` values by alternating
fixed text with typed holes:

```zena
type AbsolutePath = `/${String}`;
type ZenaFile = `${String}.zena`;
type HttpMethod = 'GET' | 'POST' | 'PUT' | 'DELETE';
type Route = `${HttpMethod} /${String}`;

function openAbsolute(path: AbsolutePath): void { ... }

let file = 'main.zena';
openAbsolute(`/${file}`);        // OK: matches `/${String}`
openAbsolute('/usr/' + file);    // OK: matches `/usr/${String}`, subtype of `/${String}`
openAbsolute('/etc/hosts');      // OK: string literal matches `/${String}`
openAbsolute('relative/path');   // Error: 'relative/path' is not assignable to `/${String}`
```

A value of type `` `/${String}` `` is a `String` at run time, with no wrapper
and no extra allocation. Its type guarantees that the string starts with `'/'`,
so `openAbsolute` checks nothing at entry and callers that build a path with
`` `/${file}` `` or `'/usr/' + file` pass the type checker with no cast.

Template literal types follow TypeScript's backtick syntax, while adding sound
run-time checks for `is` and `as`. This document specifies the syntax,
normalization, subtyping, expression inference, run-time matching, control-flow
narrowing, and verification facts for template literal types in Zena. It builds
on [refinement-types.md](./refinement-types.md) and
[value-analysis.md](./value-analysis.md) in the verification architecture
([checks-and-proofs.md](./checks-and-proofs.md)).

## Syntax and interpolable types

A template literal type uses backticks with `${...}` holes in any type position
— type aliases, parameters, return types, fields, generic arguments, unions,
`is`, `as`, and `match` patterns:

```zena
enum Direction { Up = 'UP', Down = 'DOWN' }
type NonEmpty = String where (!self.isEmpty);
type Port = i32 where (self > 0 && self < 65536);

type AbsolutePath = `/${String}`;
type ZenaFile = `${String}.zena`;
type Route = `${HttpMethod} /${String}`;
type SemVer = `${u32}.${u32}.${u32}`;
type Endpoint = `${String}:${u16}`;
type LocalPort = `localhost:${Port}`;

function serve(route: `${HttpMethod} /api/${String}`): void { ... }
```

Escape sequences in template literal types follow the same rules as template
literal expressions (`\\`, `\n`, `\r`, `\t`, `\'`, `\"`, `` \` ``, `\$`). A
template literal type with no `${...}` holes, such as `` `hello` ``, is
equivalent to the string literal type `'hello'`.

### Allowed hole types

A type may appear inside `${...}` when Zena formats its values to text in a
fixed, checkable grammar:

| Hole type                                                                        | String set matched                                                                       | Example                                         |
| :------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------- | :---------------------------------------------- |
| `String`                                                                         | Any valid Zena `String` (including `''`)                                                 | `` `/${String}` ``                              |
| String literal type (`'GET'`)                                                    | That exact string                                                                        | `` `${'GET'} /${String}` ``                     |
| `boolean`, `true`, `false`                                                       | `'true' \| 'false'`, `'true'`, `'false'`                                                 | `` `debug=${boolean}` ``                        |
| `null`                                                                           | `'null'`                                                                                 | `` `v=${'ok' \| null}` ``                       |
| Fixed-width integer types (`i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`) | Canonical base-10 integers within the type's range                                       | `` `v${u32}.${u32}` ``                          |
| Integer literal type (`200`, `-1`)                                               | Canonical decimal spelling of that integer                                               | `` `HTTP ${200 \| 404}` ``                      |
| `enum` (string-backed or integer-backed)                                         | Finite union of each member's backing string or decimal value                            | `` `${Direction}:${i32}` ``                     |
| Another template literal type                                                    | Flattened inline into the outer pattern                                                  | `` `${AbsolutePath}.zena` ``                    |
| Structural `where` refinement on `String` or an integer type                     | Strings matching the base hole whose sliced or parsed value passes the `where` predicate | `` `/${NonEmpty}` ``, `` `localhost:${Port}` `` |
| Union of allowed hole types                                                      | Distributes over the union (within the distribution limit)                               | `` `${'GET' \| 'POST'} /${String}` ``           |
| `never`                                                                          | Empty set; collapses the whole template literal type to `never`                          | `` `/${never}` `` → `never`                     |

Two rules keep static typing aligned with run-time formatting:

- **Canonical integer formatting.** Zena's integer formatters (`i32ToString`,
  `u32ToString`, `i64ToString`, `u64ToString`) emit `'0'` for zero, `[1-9][0-9]*`
  for positive integers, and `'-'[1-9][0-9]*` for negative signed integers, with
  no leading `'+'`, no leading zeros, and no `'-0'`. Integer holes match this
  exact canonical grammar within the type's bit width (`0..255` for `u8`,
  `-2147483648..2147483647` for `i32`, and so on). Every string produced by
  `` `v${n}` `` for `n: u32` satisfies `` `v${u32}` ``, while `'v+1'`, `'v007'`,
  and `'v9999999999'` fail the check.
- **Enum formatting alignment.** A string-backed enum such as
  `enum Method { Get = 'GET', Post = 'POST' }` expands to `'GET' | 'POST'`, and
  an integer-backed enum such as `enum Status { Ok = 200, NotFound = 404 }`
  expands to `'200' | '404'`. Template literal expression lowering formats enum
  values by their backing `String` or `i32` value so run-time output matches the
  hole's type.

### Disallowed hole types

The following types are compile errors inside `${...}`:

- **Classes, interfaces, records, tuples, arrays, functions, `anyref`, `v128`,
  `void`.** User-defined `[Stringable.toString]()` methods run arbitrary code
  with no checkable grammar, and non-`Stringable` types format to placeholders
  such as `<record>`.
- **Floating-point types (`f32`, `f64`) and `BigInt`.** Excluded from the
  initial design because float formatting includes `NaN`, `Infinity`, scientific
  notation, and shortest-round-trip decimal rules. See
  [Open questions](#open-questions).
- **`distinct` and `opaque` types (other than `enum`).** A
  `distinct type UserId = String` or `opaque type Token = String` carries a
  nominal domain barrier that cannot be verified from string characters.
  Allowing `` `Bearer ${Token}` `` would let
  `` s as `Bearer ${Token}` `` check or mint a `Token`-shaped string outside
  `Token`'s declaring library. To put a nominal barrier on a template pattern,
  apply `distinct` or `opaque` to the outer type alias
  ([Composition with `where`, `distinct`, and `opaque`](#composition-with-where-distinct-and-opaque)).
- **Unconstrained type parameters.** A type parameter `T` may appear inside
  `${T}` only when its bound is an interpolable type (for example,
  `T extends String` or `T extends 'GET' | 'POST'`). While `T` is open, the
  template literal type stays symbolic; substituting a concrete type argument
  normalizes the template immediately, following the rule for built-in type
  operators ([type-operators.md](./type-operators.md)).

## Normalization, subtyping, and union distribution

### Canonical form

After distribution, a single template literal type has a canonical form of
alternating literal text segments `t_0, t_1, ..., t_k` and non-literal holes
`H_0, ..., H_{k-1}` (with `k >= 1`):

```text
`t_0 ${H_0} t_1 ${H_1} ... ${H_{k-1}} t_k`
```

Each hole `H_i` is one of: `String`, a fixed-width integer type, a structural
`where` refinement over `String` or an integer type, or an open constrained type
parameter.

The checker normalizes every template literal type on construction and after
type-parameter substitution:

1. **Collapse `never`.** If any hole is `never`, the whole type becomes `never`.
2. **Expand finite types.** `boolean` becomes `'true' | 'false'`, `true` becomes
   `'true'`, `false` becomes `'false'`, `null` becomes `'null'`, integer
   literals become their canonical decimal strings, and enums become the union
   of their member backing strings.
3. **Distribute unions.** If a hole is a union `A | B`, distribute the union
   across the surrounding template (subject to the combinatorial limit below).
4. **Flatten nested templates.** `` `${`/${String}`}.zena` `` flattens to
   `` `/${String}.zena` ``.
5. **Merge adjacent literal text.** Empty segments between literals disappear
   and adjacent literals concatenate: `` `${'GET'} /${String}` `` becomes
   `` `GET /${String}` ``.
6. **Collapse zero holes to a string literal.** If no holes remain (`k == 0`),
   the type becomes `StringLiteralType(t_0)`.
7. **Collapse a bare `String` wildcard.** `` `${String}` `` (with `t_0 == ''`
   and `t_1 == ''`) collapses to `String`.
8. **Collapse adjacent plain `String` holes.** When `t_i == ''` and both
   `H_{i-1}` and `H_i` are plain `String`, merge them into one `String` hole.
   Adjacent integer or refinement holes are never merged: `` `${u8}${u8}` ``
   matches `'255255'`, which is outside `u8`, and `` `${NonEmpty}${NonEmpty}` ``
   requires at least two bytes.

### Union distribution and combinatorial limits

Finite unions inside holes distribute into unions of normalized string literals
and template literal types:

```zena
type Method = 'GET' | 'POST';
type Version = 'v1' | 'v2';
type ApiRoute = `${Method} /${Version}/${String}`;
// Normalizes to:
//   `GET /v1/${String}`
// | `GET /v2/${String}`
// | `POST /v1/${String}`
// | `POST /v2/${String}`
```

Distributing finite unions lets existing union rules handle `match`
exhaustiveness, literal subtyping, and branch narrowing with no separate
algebra.

Cartesian products of unions can grow exponentially:

```zena
type Hex = '0' | '1' | '2' | '3' | '4' | '5' | '6' | '7'
         | '8' | '9' | 'a' | 'b' | 'c' | 'd' | 'e' | 'f';
type Byte = `${Hex}${Hex}`;   // 256 members (allowed)
type Word = `${Byte}${Byte}`; // 65,536 members (error)
```

In Zena, a large distributed union affects both compile time and generated Wasm
code size for `is` and `as` checks. The compiler therefore enforces a **flat
distribution limit of 256 members** per template literal type expression,
checking the product size before allocating member types. When a Cartesian
product exceeds 256 members, the checker reports a compile error naming the
computed size and suggesting either keeping a hole as `String` or validating the
format with a `where` refinement.

In unions containing template literal types, subsumption folds redundant arms
during union creation (`createUnionType` in `checker/unions.zena`):

- `` String | `/${String}` `` folds to `String`.
- `` `/${String}` | `/${String}.zena` `` folds to `` `/${String}` ``.
- `` `/${String}` | '/usr/bin' `` folds to `` `/${String}` ``.
- `` `GET /${String}` | `POST /${String}` `` stays a two-arm union.

### Subtyping rules

Subtyping checks whether every string described by the source type `S` is also
described by the target type `T`.

1. **To `String` and `anyref`.** Every template literal type is a subtype of
   `String` and `anyref`. All `String` methods, views (`utf8`, `utf16`,
   `codePoints`, `graphemes`), and operators work directly on values of a
   template literal type.
2. **From a string literal type (`'lit' <: T`).** A string literal type `'lit'`
   is a subtype of `T` when `'lit'` matches `T` under the exact matching rules
   in [Run-time matching semantics](#run-time-matching-semantics), evaluated at
   compile time. For example, `'/a/b.zena'` is assignable to
   `` `/${String}.zena` `` and `` `/${String}` ``, while `'a/b.zena'` is
   assignable only to `` `${String}.zena` ``. If `T` contains a `where`
   refinement hole, the checker runs the compile-time literal evaluator
   ([refinement-types.md](./refinement-types.md), "The literal evaluator") on
   the matched slice; if the evaluator gives up, the literal does not statically
   match.
3. **Between hole types (`isHoleSubtype(A, B)`).**
   - Every hole type is a subtype of `String`.
   - Integer holes follow **formatted decimal inclusion**:
     - Unsigned: `u8 <: u16 <: u32 <: u64`.
     - Signed: `i8 <: i16 <: i32 <: i64`.
     - Unsigned into wider signed: `u8 <: i16 <: i32 <: i64`,
       `u16 <: i32 <: i64`, and `u32 <: i64`. Every canonical decimal string for
       a `u16` (`'0'` to `'65535'`) is also a canonical decimal string for
       `i32`, even though `u16` and `i32` do not implicitly convert in Zena
       arithmetic.
     - Signed types are never subtypes of unsigned types, and `u64` is not a
       subtype of `i64`.
   - A structural `where` refinement hole `R` is a subtype of its base hole
     (and transitively of any supertype of that base, such as `String`), and
     `R1 <: R2` holds whenever `R1` is structurally assignable to `R2` under the
     refinement subtyping rules ([refinement-types.md](./refinement-types.md)).
4. **Between two normalized template literal types (`S <: T`).**
   Let `S` be `` `s_0 ${A_0} ... ${A_{m-1}} s_m` `` and `T` be
   `` `t_0 ${B_0} ... ${B_{n-1}} t_n` ``, with `m >= 1` and `n >= 1`.
   - **Outer anchors.** Because no hole guarantees a fixed prefix or suffix
     after normalization, `t_0` must be a prefix of `s_0` and `t_n` must be a
     suffix of `s_m`. Strip `t_0` from the front of `s_0` and `t_n` from the
     back of `s_m`, leaving `s_0'` and `s_m'`.
   - **Single remaining hole in `T` (`n == 1`).**
     - If `B_0` is `String`, `S <: T` holds unconditionally.
     - Otherwise (`B_0` is an integer type or refinement), `S <: T` holds when
       the remaining text on both sides is empty (`s_0' == ''` and `s_m' == ''`),
       `m == 1`, and `isHoleSubtype(A_0, B_0)`.
   - **Multiple holes in `T` (`n > 1`).** Match the stripped token stream of `S`
     against `T`'s interior `${B_0} t_1 ${B_1} ... t_{n-1} ${B_{n-1}}` using
     memoized dynamic programming over `(segmentInS, byteOffsetInS, holeInT)`:
     - A `String` hole `B_j` consumes zero or more tokens of `S` up to any
       occurrence of `t_{j+1}` inside a literal segment of `S`.
     - A non-`String` hole `B_j` consumes a single hole `A_i` of `S` with
       `isHoleSubtype(A_i, B_j)` when the surrounding literal text matches `t_j`
       and `t_{j+1}` at the exact boundaries of `A_i`.

   Examples:

   - `` `/${String}.zena` <: `/${String}` `` (prefix `'/'` matches;
     `${String}.zena` feeds into `${String}`).
   - `` `/usr/bin/${String}` <: `/${String}` `` (`'/'` is a prefix of
     `'/usr/bin/'`).
   - `` `/${String}-v${u8}.zena` <: `/${String}-${String}` `` (`'-'` inside
     `'-v'` matches `T`'s `'-'`; `'v' + ${u8} + '.zena'` feeds into `T`'s second
     `${String}`).
   - `` `port=${u16}` <: `port=${i32}` `` (`u16 <: i32` in formatted decimal
     order).
   - `` `/${u32}` <: `/${String}` `` (`u32 <: String`).
   - `` `/${String}` </: `/${String}.zena` `` (`s_m = ''` does not end with
     `'.zena'`).

5. **Unions.** `S1 | S2 <: T` holds when `S1 <: T` and `S2 <: T`. A single
   template `S` is a subtype of `T1 | T2` when `S <: T1` or `S <: T2`. This rule
   is sound and fast; infinite partitions such as
   `` `${i32}` <: `-${String}` | `${u32}` `` are left unsplit.

## Expression typing and inference

### Template literal expressions and `+` concatenation

An untagged template literal expression synthesizes a template literal type
from its literal segments and interpolated expressions:

```zena
function makeRoute(method: HttpMethod, name: String): Route {
  return `${method} /${name}`; // typed as `GET /${String}` | `POST /${String}` | ...
}

function buildPath(dir: String, file: String): `/${String}/${String}` {
  return `/${dir}/${file}`;
}
```

Each interpolated expression `e` of type `E` contributes:

- `E` itself, if `E` is an interpolable type and distributing `E` keeps the
  result within the 256-member limit;
- `String`, if `E` is a non-interpolable type (such as a `Stringable` class,
  `f64`, or a `distinct type`), or if distributing `E` would exceed the
  256-member limit.

When a template literal expression has no interpolations (`` `/usr/lib` ``), or
every interpolation is a string literal type, normalization yields a
`StringLiteralType` when a contextual template or literal type expects one.

String concatenation with `+` follows the same synthesis rule. When either
operand of `a + b` is a `StringLiteral` AST node, a `StringLiteralType`, or a
`TemplateLiteralType`, the checker concatenates their normalized forms:

```zena
function usrPath(name: String): `/usr/${String}` {
  let p = '/usr/' + name; // type: `/usr/${String}`
  return p;
}

function withExt(base: AbsolutePath): `/${String}.zena` {
  return base + '.zena';  // type: `/${String}.zena`
}
```

When both operands of `+` are plain `String` with no literal or template
structure, the result is `String`.

Bare string literals without a contextual type (`let s = '/usr/';`) keep their
current Zena type of `String` so existing declarations, records, and fields do
not change type unexpectedly. When a literal appears directly inside `+`
(`'/usr/' + name`), a template literal (`` `/${name}` ``), or a contextually
typed position (`let p: AbsolutePath = '/usr/bin';`), the checker uses its
exact text. See [Open questions](#open-questions) on preserving string literal
types on immutable `let` bindings.

### `let` versus unannotated `var` widening

Binding inference mirrors the rule for structural `where` refinements
([refinement-types.md](./refinement-types.md), "Values and subtyping"):

```zena
function example(name: String, fallback: String): void {
  let p = '/usr/' + name;               // type: `/usr/${String}`
  openAbsolute(p);                      // OK: `/usr/${String}` <: `/${String}`

  var q = '/usr/' + name;               // assignable type: String (widened)
  openAbsolute(q);                      // OK: flow rules track initial `/usr/${String}`
  q = fallback;                         // OK: q is assignable from String
  openAbsolute(q);                      // Error: q is String after reassignment

  var locked: AbsolutePath = '/usr/' + name; // explicit annotation locks type
  locked = fallback;                    // Error: String is not assignable to `/${String}`
}
```

- **`let` bindings** keep the synthesized template literal type.
- **Unannotated `var` bindings** initialized from a structural template literal
  type (or a union of string literal and template literal types) widen their
  assignable type to `String`, while the specified flow rules track the initial
  template type until `var` is reassigned.
- **Explicitly annotated `var` bindings** (`var p: AbsolutePath = ...`) lock the
  assignable type to the annotation.
- **`distinct` and `opaque` template literal types**
  (`` distinct type AbsolutePath = `/${String}` ``) never widen on unannotated
  `var`.
- **Array literals** (`['/a', '/b']` or ``[`/${a}`, `/${b}`]``) widen
  template literal elements to `String` via `widenType` unless an expected
  array element type asks for a template literal type
  (`let paths: ImmutableArray<AbsolutePath> = ['/a', '/b'];`).

### Generic type inference

Generic classes in Zena are invariant in their type arguments
(`Box<AbsolutePath>` is not assignable to `Box<String>`). Template literal types
follow two rules in generic type inference so ordinary code keeps working
without explicit type arguments:

1. **Mixed arguments widen to a common supertype.** When a generic call supplies
   a template literal type and `String` for the same type parameter `T` — for
   example `equal('/usr/' + name, expected)` where `expected: String` — `T` is
   inferred as `String`. When two arguments have template literal types `A` and
   `B`, `T` is inferred as the wider one if `A <: B` or `B <: A`, and as
   `String` if `A` and `B` are incomparable (such as `` `/usr/${String}` `` and
   `` `/var/${String}` ``).
2. **Unconstrained single-argument inference widens anonymous templates.**
   Passing a freshly synthesized template literal expression to an unconstrained
   type parameter with no contextual type — such as
   ``new Box(`user:${name}`)`` or ``some(`/${file}`)`` — widens `T` to
   `String`, matching how Zena already widens `BoolLiteralType` to `boolean` for
   `new Cell(true)`. `T` keeps the template literal type when:
   - a contextual expected type supplies it
     (``let x: Option<AbsolutePath> = some(`/${file}`)``);
   - `T` has a constraint that is a template literal or string literal type
     (`function log<T extends AbsolutePath>(p: T)`); or
   - the argument has a `distinct` or `opaque` template literal type
     (`new Box(myDistinctPath)` infers `Box<MyDistinctPath>`).

## Run-time checks (`is` and `as`) and sound matching

Every template literal type is a checkable set of strings at run time.

### Semantics of `is`, `as`, and `match`

```zena
type AbsolutePath = `/${String}`;
type Route = `${'GET' | 'POST'} /${String}`;

function handle(raw: String): void {
  if (raw is Route) {
    // raw is narrowed to `GET /${String}` | `POST /${String}`
    dispatch(raw);
  }

  let path = raw as AbsolutePath; // throws ContractError if raw does not start with '/'
  openAbsolute(path);
}
```

- **`x is T`**:
  - When `x` has type `String` (or a subtype of `String`), runs the template
    matcher on `x` and returns `boolean`.
  - When `x` has type `String?`, `anyref`, or a reference union containing
    `String`, first tests that `x` is a non-null `String` (`ref.test $String`),
    returning `false` for `null` or other reference types, and otherwise runs
    the template matcher.
  - On the true branch, narrows `x` to `T` under the same mutability rules as
    refinement narrowing ([refinement-types.md](./refinement-types.md),
    "Narrowing a variable that can change"): `let` bindings, parameters,
    unmodified local `var`s not assigned by a closure, and immutable member
    paths narrow; `var`s in closures or at module scope do not.
  - On the false branch, if `x` is a union of string literal or template literal
    types (such as `Route`), removes every union arm that is a subtype of `T`.
- **`x as T`**:
  - Accepts an operand of type `String` (or a subtype of `String`, such as
    another template literal type or a `String` refinement). A value of a wider
    type such as `String?` or `anyref` is cast to `String` first:
    `(raw as String) as AbsolutePath`. This matches the rule for `where`
    refinement casts ([refinement-types.md](./refinement-types.md), "Checking")
    and keeps reference traps distinct from string-validation throws.
  - If the source type is already a subtype of `T` (for example
    `` `/${String}.zena` `` cast to `` `/${String}` ``), the cast is a no-op
    and `zena lint` reports it as unnecessary.
  - If the operand is a string literal, the matcher runs at compile time:
    `'/a' as AbsolutePath` compiles to no check, and `'a' as AbsolutePath` is a
    compile error.
  - Otherwise, runs the template matcher at run time and throws
    **`ContractError`** on failure via `$contractFailed`, with a message naming
    the expected type or pattern (for example
    ``AbsolutePath (`/${String}`) does not match``).
- **String-pattern unions in `is` and `as`.** A union whose members are all
  string literal types or template literal types — such as
  `type Method = 'GET' | 'POST'` or
  `` type Route = `${Method} /${String}` `` — is allowed as the target of `is`
  and `as`. Every arm shares the `String` representation, and the test succeeds
  when any arm matches. General class unions and arbitrary `where` refinement
  unions remain rejected as `as` targets.
- **`match` arms.** ``case `/${String}`:`` and
  ``case `/${String}` as path:`` run the same test as `is`. An arm whose
  pattern covers the scrutinee's remaining type makes later arms unreachable;
  otherwise `match` still requires a fallback arm for strings that fail the
  pattern.

### Choice of `ContractError` on failed `as`

Zena currently has two failure mechanisms for casts: Wasm `ref.cast` traps on
invalid reference downcasts (uncatchable, with no message), and `ContractError`
thrown via `$contractFailed` on failed `where` refinement casts. Zena does not
have a separate `CastError` class.

A failed `as` to a template literal type throws `ContractError`, matching
`where` refinements:

- `` type AbsolutePath = `/${String}` `` and
  `type AbsolutePath = String where (self.startsWith('/'))` express the same
  constraint. Switching between the two definitions keeps the same thrown error
  type and catchability for callers.
- The verifier and `--verify=strict` treat `as` casts to template literal types
  and `where` refinements uniformly as provable `IrClauseCheck` obligations.

If Zena later introduces a general `CastError` for reference downcasts,
template literal casts and `where` refinement casts should be considered
together.

### Run-time matching semantics

A string `s` matches a normalized template literal type
`` `t_0 ${H_0} t_1 ... ${H_{k-1}} t_k` `` **if and only if** there exist strings
`v_0, ..., v_{k-1}` such that each `v_i` belongs to hole `H_i` and
`s == t_0 + v_0 + t_1 + ... + v_{k-1} + t_k`.

This existential definition preserves round-trip soundness. Suppose
`host = '::1'` (`String`) and `port = 8080 as u16`; then `` `${host}:${port}` ``
produces `'::1:8080'`, which has static type `` `${String}:${u16}` ``. A greedy
matcher that splits at the first `':'` would reject `'::1:8080'` even though the
value has type `` `${String}:${u16}` ``. Existential matching finds the valid
split `'::1'` + `':'` + `'8080'` and returns `true`.

The compiler selects the cheapest exact matcher for the pattern's shape:

1. **Exact string literal (`k == 0`).** `s == t_0`.
2. **Single `String` hole with prefix, suffix, or both.**
   - `` `p${String}` `` → `s.startsWith(p)`.
   - `` `${String}q` `` → `s.endsWith(q)`.
   - `` `p${String}q` `` →
     `s.utf8.length >= p.utf8.length + q.utf8.length && s.startsWith(p) && s.endsWith(q)`.
     The length check prevents overlap: `'/'` passes `startsWith('/')` and
     `endsWith('/')` but fails `` `/${String}/` `` because `'/'` has UTF-8 byte
     length 1, less than `1 + 1 = 2`.
3. **Multiple plain `String` holes (`` `t_0${String}t_1${String}...t_k` ``).**
   Verify `s.utf8.length >= t_0.utf8.length + t_k.utf8.length`, `startsWith(t_0)`,
   and `endsWith(t_k)`. Then search for `t_1`, `t_2`, ..., `t_{k-1}` sequentially
   from left to right inside the remaining slice using `indexOf`, advancing past
   the end of each matched separator.
   - Leftmost non-overlapping search is **exact** when every hole is plain
     `String`. If any valid split places `t_1` at offset `p_1` and `t_2` at
     `p_2 >= p_1 + len(t_1)`, choosing the earliest match `p_1' <= p_1` still
     leaves `p_2 >= p_1' + len(t_1)` available for `t_2`, shifting the extra
     bytes into the `${String}` hole between `t_1` and `t_2`.
   - Complexity: `O(|s|)` time, zero heap allocation, no backtracking.
4. **Canonical integer holes (`i8..i64`, `u8..u64`).**
   Matched in place over a byte slice `(start, end)` with zero allocation by
   small standard library helpers (`isCanonicalI32Slice`, `isCanonicalU32Slice`,
   `isCanonicalI64Slice`, `isCanonicalU64Slice`, plus range-bounded variants for
   `i8`, `u8`, `i16`, and `u16`). Each helper checks:
   - non-empty slice within the type's maximum digit length (at most 20 bytes
     for `i64`/`u64`, 11 for `i32`, 10 for `u32`, 5 for `u16`, 3 for `u8`);
   - optional leading `'-'` for signed types only, never `'+'`;
   - no leading zeros unless the slice is `'0'` itself (and never `'-0'`);
   - ASCII digits `'0'..'9'` only, with overflow check against the exact
     `MIN`/`MAX` bounds.
5. **Ambiguous patterns with integer or refinement holes.**
   Examples: `` `${String}:${u16}` `` on `'::1:8080'`, `` `${String}-${i32}` ``
   on `'foo--42'`, `` `${u8}${u8}` `` on `'100'`, and
   `` `${NonEmpty}-${NonEmpty}` `` on `'-a-b'`.
   - For `` `${String}sep${Int}` `` (one trailing integer hole after a `String`
     hole), check only the last `maxDigits + len(sep)` bytes backward — `O(1)`
     work beyond matching the outer prefix and suffix.
   - In general, compile matching as **memoized dynamic programming** over
     `(holeIndex, bytePos)`:
     - For patterns mixing `String` holes, literal segments, and integer holes,
       each `String` hole needs only the earliest reachable start offset before
       that hole, and each integer hole tries at most 20 byte lengths. Total
       work is bounded by `O(k * |s|)` time with no exponential backtracking.
     - For `where` refinement holes over `String` (such as `${NonEmpty}` or
       `type CleanSegment = String where (!self.contains('/') && !self.isEmpty)`),
       each candidate slice `s[a..b]` is a zero-copy `String` slice evaluated
       against the hole's pure `where` predicate. Because every literal segment
       and canonical integer is valid UTF-8, literal-delimited splits always
       fall on valid Unicode scalar boundaries; if two `String` refinement holes
       are adjacent with no separator, split points advance along UTF-8 lead
       bytes (`codePoints` boundaries) so every candidate slice is a valid
       `String`.
6. **String-pattern unions (`A | B | ...`).**
   Test each arm in order, returning `true` on the first match. Arms sharing a
   common literal prefix (such as `` `GET /v1/${String}` `` and
   `` `GET /v2/${String}` ``) can factor the prefix test during IR lowering.

## Narrowing, verification, and composition

### Narrowing bridge from `String` methods

Standard `String` predicates narrow a `String` (or an existing template literal
type) in `checker/narrowing.zena` when the argument is a compile-time constant
string literal:

```zena
function loadZena(path: String): void {
  if (path.startsWith('/') && path.endsWith('.zena')) {
    // path is narrowed to `/${String}.zena`
    openAbsolute(path);
    compileZenaFile(path);
  }
}
```

The narrowing rules on the true branch are:

- `s.startsWith('p')` narrows `s` by intersecting its current type with
  `` `p${String}` ``.
- `s.endsWith('q')` narrows `s` by intersecting its current type with
  `` `${String}q` ``.
- `s.contains('m')` narrows `s` by intersecting its current type with
  `` `${String}m${String}` ``.
- `s == 'lit'` narrows `s` to `'lit'`; `s != 'lit'` subtracts `'lit'` from a
  string-literal union.

**Prefix and suffix intersection accounts for overlap.** When combining
`` `p${String}` `` and `` `${String}q` ``:

- If no non-empty suffix of `p` equals a prefix of `q` (for example `p = '/'`
  and `q = '.zena'`), the intersection is `` `p${String}q` ``.
- If `p` and `q` can overlap — for example `p = '/'` and `q = '/'`, which
  overlap on `'/'`, or `p = 'ab'` and `q = 'bc'`, which overlap on `'abc'` —
  the sound intersection includes every valid overlapped string:
  - `s.startsWith('/') && s.endsWith('/')` narrows `s` to
    `` '/' | `/${String}/` ``.
  - Adding `s.utf8.length >= 2` (or `s != '/'`) eliminates `'/'` and leaves
    `` `/${String}/` ``.
- Combining two prefixes `s.startsWith('a') && s.startsWith('ab')` keeps the
  more specific prefix `` `ab${String}` ``; incompatible prefixes such as
  `s.startsWith('a') && s.startsWith('b')` narrow to `never`.

On a union of template literal types such as
`` type Route = `GET /${String}` | `POST /${String}` ``,
`if (r.startsWith('GET '))` narrows `r` to `` `GET /${String}` `` on the true
branch and to `` `POST /${String}` `` on the false branch, because
`` `POST /${String}` `` is disjoint from `` `GET ${String}` ``.

All narrowing from `String` methods obeys the `#keepsRefinement` mutability rule
for `var` bindings ([refinement-types.md](./refinement-types.md), "Narrowing a
variable that can change").

Functions and methods with verified postconditions — such as `isAbsolute(path)`
in `zena:path`, which declares
`spec ensures (result == (path is AbsolutePathString))` — narrow callers into
template literal types on the true branch and subtract matched template arms on
the false branch under the same rules ([contracts.md](./contracts.md),
"Verified type guards").

### Length and content facts for value analysis and the verifier

A Zena `String` has no integer index (`s[0]` is an error) and `s.length` is
deprecated because `s.length` exposes the internal encoding. Programs measure
strings with `s.isEmpty`, `s.utf8.length`, `s.utf16.length`,
`s.codePoints.count()`, and `s.graphemes.count()`.

For a normalized template literal type `` `t_0 ${H_0} t_1 ... ${H_{k-1}} t_k` ``,
value analysis ([value-analysis.md](./value-analysis.md)) and the static
verifier ([verifier.md](./verifier.md)) derive sound facts automatically:

- **UTF-8 byte length lower bound.**
  `minUtf8 = sum(t_i.utf8.length) + sum(minUtf8(H_j))`, where
  `minUtf8(String) = 0`, `minUtf8(integer type) = 1` (at least one ASCII digit),
  and a `where` refinement hole contributes `1` if its predicate implies
  `!self.isEmpty` (or `c` if its predicate implies `self.utf8.length >= c`).
  - `` `/${String}` `` implies `s.utf8.length >= 1` and `!s.isEmpty`.
  - `` `/${String}.zena` `` implies `s.utf8.length >= 6` and `!s.isEmpty`.
  - `` `v${u32}.${u32}` `` implies `4 <= s.utf8.length <= 22` (an upper bound
    also holds whenever every hole has a bounded byte length).
- **UTF-16 code unit and code point lower bounds.** Because UTF-16 length and
  Unicode scalar count are additive across string concatenation,
  `s.utf16.length >= sum(t_i.utf16.length) + sum(minUtf16(H_j))` and
  `s.codePoints.count() >= sum(t_i.codePoints.count()) + sum(minCodePoints(H_j))`
  hold with the same formulas.
- **Grapheme clusters.** Grapheme counts are **not** additive across
  concatenation: appending a combining acute accent (U+0301) to `'e'` merges
  into one grapheme cluster (`'é'`). Value analysis therefore derives only
  `s.graphemes.count() >= 1` whenever `minUtf8 >= 1`, never a sum of segment
  grapheme counts.
- **Prefix, suffix, and substring facts.** A value of type
  `` `t_0 ${H_0} ... t_k` `` satisfies `s.startsWith(t_0)`, `s.endsWith(t_k)`,
  and `s.contains(t_i)` for every literal segment `t_i`.

These facts bridge template literal types to `where` refinements and contracts:
a value of type `` `/${String}` `` satisfies `NonEmpty` and
`requires (path.startsWith('/'))` under the specified flow rules with no cast,
and value analysis deletes redundant `startsWith`, `endsWith`, `isEmpty`, and
`utf8.length` checks in open ZIR.

### Composition with `where`, `distinct`, and `opaque`

Template literal types compose directly with `where` refinements and nominal
barriers:

```zena
// Template literal type refined by a `where` predicate (structural):
type CleanPath = `/${String}` where (!self.contains('..'));

// Nominal domain barriers over template literal types:
distinct type AbsolutePath = `/${String}`;
distinct type RoutePath = `/${String}`;

// Unforgeable validated path (only its declaring library may cast to it):
export opaque type SafePath = `/${String}` where (!self.contains('..') && !self.contains('//'));
```

- **`where` over a template literal type.** `CleanPath` is a structural
  refinement whose base type is `` `/${String}` ``. `CleanPath` is assignable to
  `` `/${String}` `` and to `String`. Casting `s as CleanPath` from `String`
  checks the template `` `/${String}` `` first and then `!self.contains('..')`;
  casting from `` `/${String}` `` checks only `!self.contains('..')`.
- **`distinct type` over a template literal type.** `AbsolutePath` and
  `RoutePath` are distinct nominal types: neither is assignable to the other,
  and `var p = myAbsPath` keeps type `AbsolutePath` without widening. Casting
  `s as AbsolutePath` from `` `/${String}` `` is a zero-cost nominal
  conversion; casting `s as AbsolutePath` from plain `String` runs the
  `` `/${String}` `` matcher and throws `ContractError` on failure so an
  invalid string cannot enter `AbsolutePath`. Testing `s is AbsolutePath` runs
  the `` `/${String}` `` matcher and narrows `s` to `AbsolutePath`. Casting
  `p as String` or `` p as `/${String}` `` is always zero-cost.
- **`opaque type` over a template literal type.** Follows the existing `opaque`
  rule: casts _to_ `SafePath` are allowed only in the library that declares
  `SafePath`, while casts _out_ to `` `/${String}` `` or `String` are allowed
  anywhere.

### Representation and host boundary

A template literal type — and any union of string literal or template literal
types — erases to `String` before WebAssembly emission:

- Same Wasm GC heap reference `(ref $String)`, zero wrapper allocation, zero
  tag fields.
- Generic specialization keys map template literal types to `String`, so
  `GrowableArray<AbsolutePath>` and `GrowableArray<String>` compile to one
  specialization.
- `==` and `hashCode` are `String`'s `==` and `hashCode`.
- **Host boundary (`--host-refinements`).** Because erasure hides the pattern
  from a JavaScript or WASI host, a template literal type in an entry-library
  export or `@external` signature follows the `--host-refinements` policy of
  [refinement-types.md](./refinement-types.md) ("The host"): `refuse` by
  default, `check` to run the template matcher on values arriving from the host,
  and `trust` to accept host strings unchecked.

## Alternatives considered

### String abstract domain in value analysis alone

Value analysis could track string prefixes, suffixes, and minimum lengths
internally without adding template literal types to the surface language
([value-analysis.md](./value-analysis.md), "Facts that are not about numbers").
That eliminates checks inside one function body, but facts cannot cross function
parameters, return types, record fields, or collection elements unless the
programmer declares a named `where` type for every shape. Template literal types
carry prefix, suffix, separator, and finite-union structure directly in
signatures and compose structurally across concatenations.

### Regular-expression types

Allowing arbitrary regular expressions in types (such as
`String matches /^\/[^/]+$/`) expresses character classes and repetition that
template literals cannot. Deciding subtyping between general regular expressions
is PSPACE-complete, expression typing across `+` and template interpolation
cannot easily synthesize compact regexes, and `where` refinements with
`zena:regex` already handle complex lexical validation. Template literal types
cover structured prefixes, suffixes, delimited keys, and integer fields with
polynomial subtyping and direct expression typing.

### Case-conversion type intrinsics (`Uppercase<S>`, `Lowercase<S>`, `Capitalize<S>`)

TypeScript provides case-mapping type intrinsics mainly for key remapping in
mapped object types (`on${Capitalize<K>}`). Zena has no mapped types, and full
Unicode case mapping is locale-sensitive. Leaving case-mapping intrinsics out of
this design keeps the type system compact; ASCII case operators can be added
later through `@intrinsic` type operators ([type-operators.md](./type-operators.md))
if a concrete use case emerges.

### Factored finite-set holes

A template literal type could keep finite literal sets inside each hole
(`` `${'a' | 'b'}${'c' | 'd'}` ``) without distributing into a flat union.
Factored holes avoid combinatorial blowup for fixed-width formats such as six
hexadecimal digits (`` `#${Hex}${Hex}${Hex}${Hex}${Hex}${Hex}` ``), checking
each hole against its own set in `O(sum(|S_i|))` total time. The cost is more
complex subtyping against hand-written unions and `match` exhaustiveness checks.
Eager distribution up to 256 members reuses Zena's existing union machinery
immediately, and factored holes remain a compatible future extension if large
fixed-width string formats are needed.

### Restricting patterns to syntactically unambiguous shapes

Rejecting patterns where a `${String}` hole precedes a constrained hole with a
separator (such as `` `${String}:${u16}` `` or `` `${String}-${i32}` ``) would
let run-time matching use a single greedy pass. That restriction would reject
common formats such as `host:port` (where IPv6 hosts contain `':'`) and
`name-offset`. Memoized dynamic programming handles every combination of
`String` and integer holes in `O(k * |s|)` time while preserving exact
existential matching.

## Open questions

- **Distribution cap.** Whether 256 is the right default union-expansion limit
  or whether 1,024 is preferable before requiring a `where` refinement or
  factored holes.
- **Bare string literals on `let`.** Whether `let prefix = '/usr/';` should keep
  type `String` (current Zena, relying on constant-binding flow tracking for
  `prefix + name`) or infer `StringLiteralType('/usr/')` (matching
  `let flag = true` and widening on `var`, arrays, records, and unconstrained
  generics). A repository-wide survey over existing Zena code should inform
  this choice before changing bare string literal inference.
- **`f32`, `f64`, and `BigInt` holes.** Whether `${BigInt}` (canonical decimal
  with unbounded digits) or `${f64}` (matching canonical shortest-round-trip
  decimals via `parseF64` plus `f64ToString` equality) should be added after
  fixed-width integers.
- **Multiple `where`-refined `String` holes in one pattern.** Whether
  `` `${R1}-${R2}` `` should allow memoized DP over separator positions (up to
  `O(k * |s|^2)` predicate evaluations) or restrict `where`-refined `String`
  holes to uniquely delimited spans so every run-time check stays linear.
- **Pattern destructuring in `match`.** Whether a future extension should bind
  matched hole substrings directly in `match` arms (such as
  ``case `/${dir}/${file}`:``) or leave extraction to `StringReader`, `split`,
  and `zena:regex`.

## Implementation steps

1. **Parser, AST, and formatter.** Add `TemplateLiteralTypeAnnotation` to
   `ast.zena`, parse backtick types with `${Type}` holes in `parser.zena`, and
   print them in `packages/formatter`.
2. **Type representation, normalization, and subtyping.** Add
   `TemplateLiteralType` to `types.zena`, implement canonical normalization and
   the 256-member distribution cap, implement `isTemplateSubtype` and union
   subsumption in `checker/relations.zena` and `checker/unions.zena`, and erase
   `TemplateLiteralType` to `String` in `codegen/type-mapping.zena` and
   `codegen/codegen-utils.zena`.
3. **Run-time checks (`is`, `as`, `match`) and host boundary.** Add canonical
   integer slice matchers to `zena:core`, emit fast-path and memoized-DP
   matchers in `codegen/ir/` throwing `ContractError` on failed `as`, allow
   string-pattern unions as `is`/`as` targets, and include template literal
   types in `analysis/host-boundary.zena` (`--host-refinements`).
4. **Expression typing and inference.** Format enums by their backing values in
   `codegen/ir/templates.zena`, synthesize `TemplateLiteralType` from template
   literal expressions and `String + String`, apply `let` versus unannotated
   `var` widening, and implement mixed and unconstrained generic inference
   widening.
5. **Narrowing bridge and composition.** Add `startsWith`, `endsWith`, and
   `contains` narrowing (with prefix/suffix overlap handling) and false-branch
   union subtraction in `checker/narrowing.zena`, enforce `#keepsRefinement` for
   `var` bindings, and wire `where`, `distinct`, and `opaque` composition.
6. **Value analysis and verifier integration.** Seed `utf8.length`,
   `utf16.length`, `codePoints.count()`, `!isEmpty`, and prefix/suffix facts
   from template literal types in open ZIR value analysis and `packages/verifier`
   so redundant guards and casts are eliminated.
7. **Documentation.** Update `docs/language-reference.md`, the website
   documentation, and `skills/zena/SKILL.md`.
