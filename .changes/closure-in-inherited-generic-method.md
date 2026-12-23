## compiler

### Fixed

- A closure in a method of a generic class no longer fails to compile
  (`zir unsupported: identifier type shift`) when the method runs on a
  subclass that fixes the type argument, as `fill` does on
  `class Names extends Bag<String>`, and the closure captures a variable
  whose type names the type parameter.
