## compiler

### Changed

- **Breaking:** a class is `Sendable` only when it declares it: in its
  `implements` clause, in a `when` block, or through a class or an
  interface above it. A `final` class whose fields are all Sendable was
  Sendable without saying so, and now needs `implements Sendable`. A
  case class with no `var` field, a sealed class whose variants are
  Sendable, and `Error` and the classes under it are still Sendable by
  their fields.
- The error for a generic class that is not Sendable for its type
  arguments, such as `GrowableArray<Plain>`, names the reason: here that
  `Plain` does not declare `implements Sendable`.

### Fixed

- A class that has `Sendable` from its superclass and applies a mixin,
  `class Fancy extends Counter with Clickable`, has the mixin's fields
  checked. A mixin's field that holds a function was accepted there.
- The error for a field that cannot be sent names a mixin's private
  field and a field that a symbol names as the program wrote them.
