## compiler

### Fixed

- A class's method with fewer parameters than an interface's method is no longer accepted as implementing it. The checker reported nothing and the compile failed with "trampoline shape". It now reports that the class incorrectly implements the interface, as it does for a method with more parameters.
