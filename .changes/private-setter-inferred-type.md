## compiler

### Fixed

- A field with a public getter and a private setter whose type comes from its initializer, `var(#count) count = 0;`, has that type when it is read from outside the class. It read as the error type there, so `counter.count + 1` was a type mismatch, and in a package's library the first sign was a failure in lowering.
