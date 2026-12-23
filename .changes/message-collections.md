## compiler

### Added

- A message to a worker can hold the standard library's collections: `GrowableArray`, `HashMap`, `OrderedHashMap`, `HashSet`, `OrderedHashSet` and `Box`. A collection that a message reaches twice arrives as one object, and a cycle through a collection crosses. A `GrowableArray` is written without the room it keeps for more elements. A map's entries arrive in the buckets they were in, so a key has to hash in the receiver as it does in the sender: numbers, strings, case classes and classes that compute `hashCode` from their own fields do.
- `GrowableArray`, `HashSet` and `OrderedHashSet` declare `Sendable` for the type arguments that are Sendable.
