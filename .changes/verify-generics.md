## cli

### Changed

- `zena verify` verifies generic functions and the members of generic classes, in place of reporting their clauses as not verified. A type parameter with no bound, or bound by a class a client can extend, is replaced by a class that stands for any class a client could pass, so an operation on a value of the parameter is read as such a class could make it: `==`, a test against an interface, a method or field of the bound, and `hash` and string conversion through the bound's `hashCode` and `toString`. A generic whose body tests a value of its type parameter against a class, casts it to one, matches on it, or hashes or converts it to a string where the bound has no `hashCode` or `toString`, is still not verified, nor is one whose parameter is bound by an interface or a `final` class, nor a generic method.
