## compiler

### Fixed

- An imported WIT function with a `result` parameter, such as
  `wasi:cli/exit`'s `exit`, passes the result as its canonical
  discriminant and payload slots. It was passed as a byte list, so the
  generated library did not type-check and a component that called it did
  not build.
