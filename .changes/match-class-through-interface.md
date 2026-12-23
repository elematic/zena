## compiler

### Fixed

- A pattern that names a class (`case Note:`, `case Note {text}`,
  `case Note as note`, `if (let Note {text} = value)`) matches a value
  whose type is an interface when the value is an instance of the
  class, as `value is Note` does. Before, such a pattern never matched,
  and a `match` fell through to its `case _` arm or trapped.
