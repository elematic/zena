## compiler

### Changed

- A class cannot implement an interface's method that has contract clauses with a method it inherits from a class that does not implement the interface: the inherited method does not take the clauses on. The class overrides it, and the override, which may just call `super`, takes them on. The same holds for a `readonly` method of an interface, unless the inherited method is declared `readonly` itself.
