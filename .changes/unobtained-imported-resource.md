## compiler

### Fixed

- A component build of a program that releases an imported WIT resource
  without calling any function of its interface, such as a future whose
  payload holds a `wasi:http/types` `Fields`, imports the interface for
  the resource's type. It took the resource for one the program
  provides, and failed with "its wrapper exports no destructor" or "the
  encoder aliased no type".
