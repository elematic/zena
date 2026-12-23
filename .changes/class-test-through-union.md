## compiler

### Fixed

- A test for a class sees an instance that is held as an interface in a
  value of a union type. For a `value` of the type `Marker | String`
  that holds a `Note` as a `Marker`, `value is Note` is now true,
  `value as Note` gives the `Note`, and `case Note {length}` matches.
  Before, `is` answered false, the pattern did not match, and the cast
  trapped.
