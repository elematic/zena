## compiler

### Fixed

- A contract clause on an overloaded method of an interface, or on an overloaded abstract method, no longer fails the compile with "untyped match binding". The clause is checked against its own signature, and a method takes on the clauses of the signature it implements or overrides.
- `readonly` on one signature of an overloaded method holds the methods that implement or override that signature, and no others. It was read from the first signature for every overload: an implementation of another signature was wrongly held to it, and a `readonly` on a later signature held nothing.

### Changed

- `FunctionDeclInfo.declaration`: a method's type remembers the `MethodDefinition` or `MethodSignature` that declares it. An interface's method types now carry a `FunctionDeclInfo`.

## verifier

### Changed

- A call through an interface of an overloaded member is read by the signature it names: that signature's `readonly`, and its clauses. It was read by the name's first signature.
