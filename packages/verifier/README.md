# zena-lang:verifier

The static verifier for Zena: it proves, without running a program, that
a clause a function states holds on every call. The design is
[docs/design/verifier.md](../../docs/design/verifier.md). This is its
first version, and it does a small part of that design.

```zena
export function next(n: i32): i32
  ensures (result > n)
{
  return n + 1;
}
```

```
next: 'ensures (result > n)' is not proved. It fails for n = 2147483647, where result = -2147483648.
```

```zena
export function midpoint(lo: i32, hi: i32): i32
  requires (0 <= lo && lo <= hi)
  ensures (lo <= result && result <= hi)
{
  return lo + ((hi - lo) >> 1);
}
```

```
midpoint: 'ensures (lo <= result && result <= hi)' is proved.
```

## Running it

There is no `zena verify` command yet. Until there is:

```sh
./target/release/zena run --dir . packages/verifier/dev/verify.zena path/to/file.zena
```

It prints a line for each `ensures` clause of the functions the file's
program reaches, and exits with 1 if any is not proved.

From Zena, `Verifier` is a sink for the compiler's
`lowerForVerification`:

```zena
let verifier = new Verifier();
await session.lowerForVerification('main.zena', verifier);
for (let result in verifier.results) {
  console.log(result.describe());
}
```

## What it proves today

An `ensures` clause, unmarked or `debug`, of a function whose body
works on `i32` and `i64` values: arithmetic, comparisons, bitwise
operations, shifts, conversions between the two widths, `if`, `&&` and
`||`, and early returns. The function's unmarked `requires` clauses are
assumed.

A clause is proved for every argument at once, with arithmetic that
wraps as the program's does. When it is not proved, the report gives
arguments that break it.

## What it does not know

Each of these is a value the verifier treats as unknown, so a clause
that depends on one is reported as not proved even when it is true. The
report says when that may be the case.

- **What a loop leaves in its variables.** After a loop, a variable the
  loop changes can be anything. What the loop's own test says on leaving
  is known: after `while (i < n)`, `i >= n`.
- **What a call returns.** A callee's clauses are not used yet.
- **Fields, array elements, strings, floats, references.**

And these are not looked at:

- **`static` clauses.** The compiler does not lower them yet, so the
  verifier never sees one.
- **`requires` at a call.** A caller is not checked against its callee's
  preconditions.
- **`invariant` clauses** are assumed where they are checked, and not
  proved.
