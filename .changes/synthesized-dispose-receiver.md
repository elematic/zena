## compiler

### Fixed

- A generic resource class without a `dispose` of its own, made only inside a generic function and dropped by that function's caller, compiled to a module that does not validate (`type mismatch: expected (ref null $type), found structref`).
