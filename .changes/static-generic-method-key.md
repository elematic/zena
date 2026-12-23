## compiler

### Fixed

- A generic function that calls a static generic method of a generic
  class with its own type parameter as the type argument
  (`Holder.of<A>(value)` inside `hold<A>`) no longer fails to compile
  with "static method not found".
