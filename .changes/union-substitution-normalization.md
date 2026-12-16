## compiler

### Fixed

- A generic function that accepts `Box<Reader | Rest>` can read a
  `Box<Reader>` when `Rest` is `never` or `Reader` without trapping on a
  Wasm cast. Constructors and supertypes now use the same simplified type.
