## compiler

### Fixed

- A value of a refinement type in a template literal is converted to text as the type before `where` is. `` `${port}` `` with `port: Port` printed `<object>`.
- A literal index is checked against a refinement type, as a literal argument is: `names[80]` reads a `HashMap<Port, String>`. It was a type mismatch.
