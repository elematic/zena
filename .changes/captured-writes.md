## compiler

### Changed

- **Breaking:** A closure that crosses to a worker may no longer write
  to an object it reached from a variable it captured: an arrow of a
  `sendable` function type, such as one passed to `pool.run`. The
  worker has a copy of each captured value, so the write changed the
  copy and was lost.

  ```zena
  let totals = new GrowableArray<i32>();
  await pool.run(() => {
    totals.push(1); // Error
  });
  ```

  The error names the captured variable and the calls that lead to the
  write. The compiler follows an object through fields, array elements
  and the functions the closure calls. A write it cannot follow, such
  as one through the parameter of a callback, still compiles. Return
  the new values from the closure, and write them where the result
  arrives.
