## compiler

### Fixed

- A test for a refinement type no longer narrows an imported `export var`. The variable can be assigned by any call, so code after `if (limit is Positive)` could pass a value that fails the condition as a `Positive`.
