## compiler

### Fixed

- A tuple whose element converts from a class to an interface, such as a
  `(Bird, i32)` passed as `(Named, i32)`, compiles: the element is wrapped
  as an interface value in a copy of the tuple.
