## compiler

### Changed

- At `-O2`, a call of a function value that two to four functions can
  reach is compiled as a test of which function the closure was made
  with and a direct call of each, which the optimizer and the engine can
  inline. The Richards benchmark is 42% faster on Wasmtime and 15%
  faster on V8. `ZENA_CLOSURE_DISPATCH=0` turns it off
  (`docs/design/closure-dispatch.md`).
- Type propagation tells the closures of two functions with the same
  signature apart, so more calls of function values become direct calls
  at `-O2`.
