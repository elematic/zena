## compiler

### Fixed

- At `-O2`, a call through an interface no longer runs the wrong class's
  method when one of the values it is made on was upcast from an
  interface that extends it.
- At `-O2`, a call on a class instance read from an existential record
  (`{item: Base, ...}`) no longer runs the wrong class's method when the
  instance is joined with an instance of another class.
