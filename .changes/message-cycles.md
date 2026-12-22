## compiler

### Added

- `zena:worker`: class instances that point at each other in a cycle cross in a message, when the cycle goes through a `var` field that can be null or through an element of an array. Such fields and elements are written after every instance of the value, and the receiver assigns them once the instances exist. A cycle that goes only through fields that cannot be null is still an error where the message is written.
