## compiler

### Added

- A method that overrides another, or implements an interface's method, checks the clauses it takes on with its own: their `requires` clauses on entry and their `ensures` clauses where it returns. So an interface's method or an `abstract` one may have unmarked and `debug` clauses as well as `static` ones, and each implementation checks them. A `declare` method may still have only `static` clauses, since its body is the host's.
