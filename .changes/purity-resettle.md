## compiler

### Fixed

- An incremental check no longer checks a library again because it holds a `static` condition or a `readonly` body. It judges those again where they stand. Checking such a library again by itself lost its result when the library was a member of an import cycle, and a compile that read the result failed with `Key not found`.
