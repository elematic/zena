## compiler

### Fixed

- Type parameter defaults are now checked against their constraints at
  declaration time instead of waiting until a call site.
- Explicit generic function calls now check type-argument arity even when no
  type parameter is constrained or defaulted.
- Generic methods on generic classes now substitute the enclosing class's type
  arguments into the method's own type-parameter constraints and defaults.
- Passing a numeric literal to a generic parameter with a numeric default
  (such as `<T = i32>(x: T)`) now infers the literal's type instead of leaking
  `T`.
- Generic call inference and assignability now look through a constrained type
  parameter's upper bound when matching a generic class or interface parameter.
