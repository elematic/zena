## compiler

### Added

- The standard library's collection interfaces say which members change nothing, with `readonly`: `Array`'s index read, its slice by a range and `contentEquals`; `Map`'s `[]`, `get`, `getOr`, `getOption` and `has`; `Set`'s `[]` and `has`. A class that implements one of these has to keep the promise, and a `static` condition or a `readonly` function may use them through the interface.

### Changed

- The check that a `static` condition or a `readonly` body changes nothing follows more of what a body does: `==` on values of a type parameter, an interface or a union; a member used on a value of a type parameter, through the parameter's bound; a method called on an array, such as `slice`; and a read of linear memory or of its size.
- The bootstrap is re-baselined, so that the standard library can use `readonly` and `mutating get`.
