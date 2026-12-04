## compiler

### Changed

- A `static` condition, and the argument of `old`, may use a member through an interface where the interface promises the member changes nothing: a method or operator declared `readonly`, a getter that is not `mutating`, and a field. They may compare values of a type parameter with `==` and hash them, so a lookup in a `HashMap` is allowed. Each was an error before.
