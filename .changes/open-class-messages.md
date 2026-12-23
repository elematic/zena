## compiler

### Added

- `zena:worker`: a message can hold a value of a sealed class, of a class that other classes extend, of an abstract class, and of an interface that a program declares. The value arrives as an instance of the class it had in the sender, so a `match` on a received sealed class takes the same arm. A case without fields arrives as the receiver's own instance of the case. An interface of the standard library, such as `Sendable` itself as the type of a field, is still an error.
