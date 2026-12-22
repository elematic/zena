## compiler

### Added

- `zena:worker`: a message can hold an instance of a `final` class that a program declares, generic classes and classes with a superclass included. `encode`, `decode`, `Sender<T>` and `Receiver<T>` take such a class, and a tuple, record or array that holds one. An instance that a message reaches twice arrives as one object. The receiver gets the instance with its fields as they were written, and no constructor runs. A class that other classes can extend, a class of the standard library other than `String`, and an instance that leads back to itself are errors for now.

### Changed

- In a program that imports `zena:worker`, a class has a hidden `i32` field for an instance's number in a message. At `-O1` and above the compiler removes it from every class that is in no message. At `-O0` it stays, so objects of such a program can be larger.
