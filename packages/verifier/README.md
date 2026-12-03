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
2 clauses in 1 file: 1 proved, 1 fault
```

The command takes files and directories. It compiles the files
together, with no entry point, and verifies every function and class
member written in them, whether anything calls it or not.

With no paths it verifies the package it is run in:

```sh
cd packages/router && zena verify
```

That compile starts from the package's public API: the libraries its
manifest lists in `exports`, or every library when it lists none. The
report is about the package's own files. A function that nothing public
reaches is not compiled, and its clauses are no fault, since no client
can run it. The proofs are of the package compiled on its own: they do
not yet cover a subclass or a type argument that a client supplies
(`docs/design/library-proofs.md`), and the command's last line says so.

Some functions have no body in such a compile: a generic function, a
method of a mixin that nothing applies, and an interface's constructor.
The command reports their clauses as not verified. They are verified
where a program uses them.

What it calls a fault depends on the clause:

- **An unmarked or `debug` clause** does not have to be proved. An
  unmarked one is checked whenever the program runs, and a `debug` one
  in test and debug builds; where a `debug` clause is not checked,
  nothing relies on it unless it is proved. Either is a fault when the
  verifier shows that it fails: there are arguments, allowed by the
  function's `requires` clauses, with which the program stops at the
  check, or would in a build that runs it. The report gives them.
- **A `static` clause** is never checked, so it is a fault unless it is
  proved, also when the verifier fails to prove it only for want of
  knowing something. A `static requires` is the exception inside its
  own function: the body supposes it, and proving it is each caller's
  part, which the verifier does not do yet.

The command prints the faults and exits with 1 when there is one. An
unmarked or `debug` clause it could neither prove nor show to fail is
counted in
the last line and printed only with `--verbose`, as the proved ones
are. `ClauseResult.canFail`, `isObligation` and `isFault` are the same
distinctions for a caller of `Verifier`.

From Zena, `Verifier` is a sink for the compiler's
`compileForVerification`:

```zena
let verifier = new Verifier();
await session.compileForVerification('main.zena', verifier);
for (let result in verifier.results) {
  console.log(result.describe());
}
```

## What it proves today

An `ensures` clause, unmarked, `debug` or `static`, of a function whose
body works on `i32` and `i64` values: arithmetic, comparisons, bitwise
operations, shifts, conversions between the two widths, `if`, `&&` and
`||`, and early returns. The function's unmarked and `static`
`requires` clauses are assumed.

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
  because the program checks it. A `debug` or `static` one is relied on
  once it is proved, and not before.
- **What a call returns.** A callee's clauses are not used yet.
- **Fields, array elements, strings, floats, references.**

And these are not looked at:

- **`requires` at a call.** A caller is not checked against its callee's
  preconditions, a `static requires` included. Until it is, a function
  with a `static requires` is verified on the word of its callers.
