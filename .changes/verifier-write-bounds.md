## verifier

### Added

- `WriteBounds`: for each function of a compile, the fields a call of it may write, from the fields its body assigns and the bounds of the functions it calls. A call through a function value or an interface, and a call of a function with no body at hand, may write any field.
- `translate` takes the bounds. A call then forgets the fields in its callee's bound and keeps what was known of the others, and a loop forgets what the calls in it may write.

### Changed

- A call of a function that writes nothing no longer makes the verifier forget what the fields hold.
