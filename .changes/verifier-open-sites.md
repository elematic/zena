## verifier

### Changed

- In a compile of libraries, an access or a call that a client's subclass could change is read as that: a read of a member of an exported class that is not `final` gives a value nothing is known of, and a write of one or a call of one of its methods may write any field. What such a method ensures is not supposed after the call. Its `requires` is asked about at the call. A `#` member and a `final` class are read as before.
- `translate` and `WriteBounds` read `IrSources.members` and `IrSources.calls`.

## cli

### Changed

- `zena verify`, with paths or for a package, no longer proves a clause that holds only while no client extends a class of the package. A clause about a field of an exported class that is not `final` is then not proved, unless the field is a `#` field.
