## compiler

### Fixed

- A function value passed where the function type's parameter or result
  is a record of another shape, a function value of another type, or a
  tuple with a class element where the slot has an interface, converts
  the value on the way through instead of failing to compile.
