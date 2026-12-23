## compiler

### Changed

- A name in the name section of a `-g` build, and in WAT output, that
  had one of the compiler's ids in it has a number counted in that
  module instead: `String~2.length`, where it was
  `String_s304.length`.

### Fixed

- A `-g` build by a compiler that has compiled other programs, as in
  `zena -g build --batch`, is now the same module, byte for byte, as
  when it is compiled alone. Its names used to have ids that depend on
  what the compiler had compiled before.
