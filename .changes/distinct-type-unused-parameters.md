## compiler

### Fixed

- A type parameter that a `distinct` or `opaque` type's underlying type
  does not use tells two types apart. With `distinct type Id<T> = i32`,
  an `Id<User>` was assignable to an `Id<Order>`, and is now a type
  mismatch.
