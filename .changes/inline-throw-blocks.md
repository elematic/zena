## compiler

### Changed

- At `-O2`, the inliner does not count a block that ends in `throw`
  towards a function's size, so a small function with a check that
  throws is inlined where it was over the limit for its error message.
  A function that always throws is counted as before. With closure
  dispatch, the Richards benchmark on Wasmtime is roughly 10% faster,
  and faster than the JavaScript version on V8. A module is about 1% larger.
