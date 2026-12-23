## compiler

### Fixed

- A compile did not end when classes led to each other through several uses of a class whose `when` block declares `Sendable`, such as twelve classes that each hold a `Holder<…>` of every other one. Deciding whether one of them is Sendable started a new walk of the classes for each `when` block it reached. It now reads each class once.
