## compiler

### Added

- `OpenWorld.isOpenInterface` says whether a class a client writes could implement an interface of a compile of libraries: the public API names the interface or one that extends it, or a class a client can extend implements it.

### Fixed

- In a compile of libraries, a class the public API does not name is open when a class a client can extend extends it. With `class Base` kept private and `export class Derived extends Base`, a client's subclass of `Derived` is a `Base`, and lowering now records the accesses of `Base`'s members and the calls of its methods as a client's to change.

## verifier

### Fixed

- A clause about a member of an unexported class is no longer proved from the class's own accessors when an exported class that is not `final` extends it: `ensures (result == 5)` for `base.count = 5; return base.count;` is not proved for such a `Base`, since a client's subclass may give `count` accessors.
