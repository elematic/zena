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

```sh
zena verify path/to/file.zena
```

```
src/numbers.zena:15:3: next: 'ensures (result > n)' is not proved. It fails for n = 2147483647, where result = -2147483648.
2 clauses in 1 file: 1 proved, 1 not proved
```

The command takes files and directories. It compiles each file as an
entry point and verifies the functions written in it that its program
reaches, which for a library are its exports and what they call. It
prints the `ensures` clauses that are not proved, with `--verbose` the
proved ones too, and exits with 1 if any is not proved.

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

A loop's `invariant` clause is proved by induction: it holds when the
loop is entered, and a turn that begins with it true ends with it true.

```zena
export function countExactly(limit: i32): i32
  requires (limit >= 0)
  ensures (result == limit)
{
  var i = 0;
  while (i < limit) invariant (i <= limit) {
    i += 1;
  }
  return i;
}
```

Both clauses are proved. With `i += 2` the invariant is not:

```
countByTwos: 'invariant (i <= limit)' is not proved. A turn of the loop that starts with i = 1 does not keep it, for limit = 2. The verifier does not know whether the loop gets there.
```

The turn it shows begins with the invariant true and nothing else known,
so the loop may never get there. When it cannot, the invariant is true
and says too little to be proved: it needs another condition.

## What it does not know

Each of these is a value the verifier treats as unknown, so a clause
that depends on one is reported as not proved even when it is true. The
report says when that may be the case.

- **What a loop leaves in its variables**, beyond its invariants. After
  a loop, a variable the loop changes can be anything its unmarked
  invariants and its own test allow: after `while (i < n)`, `i >= n`.
  An unmarked invariant is relied on whether or not it was proved,
  because the program checks it. A `debug` one is not relied on, even
  when it is proved.
- **Products taken apart.** An invariant like `q * b + rest == a` is
  kept by `q += 1; rest -= b;` because `(q + 1) * b` is `q * b + b`.
  The solver does not multiply that out, and gives up at its limit.
- **What a call returns.** A callee's clauses are not used yet.
- **Fields, array elements, strings, floats, references.**

And these are not looked at:

- **`static` clauses.** The compiler does not lower them yet, so the
  verifier never sees one.
- **`requires` at a call.** A caller is not checked against its callee's
  preconditions.
