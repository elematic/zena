## compiler

### Added

- A function or method declared `readonly` that changes something is an error, at what it does, with the calls that lead to it: `The 'readonly' function 'counted' cannot change anything: it assigns the module variable 'calls'.` The body may read anything, may fill objects it made, and may call what changes nothing.
- A method that implements a `readonly` method of an interface, or overrides a `readonly` method of a superclass at any distance, may not change anything either, whether or not it says `readonly`.
