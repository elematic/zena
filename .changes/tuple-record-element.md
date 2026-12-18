## compiler

### Fixed

- A tuple whose record element has fields that the element of the tuple type it is used as does not name, as `({lo: i32, hi: i32, tag: i32}, i32)` used as `({lo: i32, hi: i32}, i32)`, compiles. The element is copied to the narrower record type.
- A record that can be null, used as a record type with fewer fields that can also be null, no longer traps when it is null.
