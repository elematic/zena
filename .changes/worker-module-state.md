## compiler

### Changed

- **Breaking:** A function that is sent to a worker is an error when
  it, or anything it leads to, reads or assigns a library variable or a
  `static` field whose value can change and that is not declared
  `local`. Each instance of the program has its own copy of such a
  variable, so what a worker assigns never reaches the instance that
  sent the function. The error is reported where the closure or the
  function's name is written as the argument for a
  `SendableFunction<F>` or a `FunctionId<F>` parameter (`pool.run`,
  `pool.map`, `spawn`), and it names the calls that lead to the
  variable. A `let` of a number, a `String` or a record of them is a
  constant and stays usable everywhere. Declare a variable `local`
  when each instance is meant to have its own.
