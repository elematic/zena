## compiler

### Added

- A `static` clause on a method without a body (an interface's method, or an `abstract` or `declare` one) is checked: its condition names the method's parameters, `result` and `this`. An unmarked or `debug` clause there is still an error, since no body runs it yet.
- `SemanticModel.inheritedContractsOf(method)`: the declarations with contract clauses among those a method overrides or implements, the nearest first.

### Changed

- A method that overrides another, or implements an interface's method, cannot add a `requires` clause: `'scaled' implements a method of 'Shape', so it cannot add a 'requires' clause`. It takes on that method's clauses and may add `ensures` clauses. A caller that holds the wider type has met that type's preconditions and no others.
