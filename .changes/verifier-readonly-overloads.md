## verifier

### Fixed

- A call through an interface of an overloaded member declared `readonly` leaves the fields alone, as a call of any other `readonly` member does. `values[0]` on an `Array<T>` is such a call, and forgot every field. The verifier reads the `readonly` of the name's first signature, which is the one the checker holds every overload's implementations to.

## compiler

### Fixed

- Lowering records a declaration at a call through an interface of an overloaded member (`IrInterfaceCallSite.declaration`): the first signature of the name. It recorded none.
