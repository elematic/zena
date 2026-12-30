## compiler

### Fixed

- A static member of a generic class can hold a closure. The compiler
  stopped with "ref_func target has no index" or "struct.new references
  unemitted struct".
