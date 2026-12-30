## compiler

### Fixed

- Allow bare `return;` in constructor bodies and reject returning a value from a constructor (#2107).
- Report an error when `this` is used inside a constructor initializer list or `super(...)` initializer (#1875).
- Report an error when a field is initialized more than once in a constructor initializer list (#1619).
