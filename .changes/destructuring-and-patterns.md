## compiler

### Fixed

- A bare class or interface name in an `if`/`while` `let`-condition
  (such as `if (let Ok = maybe)` or `if (let Ok as ok = maybe)`) now
  tests the type instead of binding a shadowing variable (#1659).
- Array destructuring and matching patterns (`let [a, b, ...rest] = xs`
  and `if (let [a, b] = xs)`) now drive the synchronous iteration
  protocol for `Iterable<T>` and `Iterator<T>` sources (#798).
