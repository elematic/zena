## compiler

### Fixed

- An array literal with 16-bit elements, such as `fixed<i16>([-1, 2])`, compiles. It failed with `zir unsupported: array literal element type`.
