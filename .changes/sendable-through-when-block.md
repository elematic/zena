## compiler

### Fixed

- A class that leads back to itself through a class whose `when` block declares `Sendable` was refused as not Sendable: a `Scope` with a `HashMap<String, Name>` field whose `Name`s point at their `Scope`, for example. The error said that `HashMap<String, Name>` was not one of the type arguments the `when` block names. Such a class is now Sendable when none of the other fields on the way stands against it, as a class that holds its own type directly already was.
