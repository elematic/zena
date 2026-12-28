## compiler

### Fixed

- Fixed a program that ran the wrong function when two libraries each
  declared a generic function with the same name and both were called,
  or used as function values, with the same type arguments.
