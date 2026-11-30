## compiler

### Fixed

- Generic calls infer type arguments from a subclass's declared superclass.
  For example, passing a `Reference<String>` that extends `Service<never, String>`
  to a parameter of type `Service<I, S>` infers `never` and `String`.
