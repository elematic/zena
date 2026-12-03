## compiler

### Fixed

- A class pattern's property (`case Reading {raw}`) and an object
  pattern's property over a class value (`let {raw} = reading`) read
  the member as `reading.raw` does: an accessor compiles and is called,
  and a field that a subclass overrides with an accessor is read
  through the subclass's accessor.
