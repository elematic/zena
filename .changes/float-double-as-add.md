## compiler

### Changed

- A float multiplied by `2.0` is compiled as the float added to itself.
  The two give the same result for every value, and processors add
  faster than they multiply: the Mandelbrot benchmark of Are We Fast
  Yet, whose inner loop has `2.0 * zr * zi`, is 8% faster on Wasmtime
  and 6% faster on V8.
