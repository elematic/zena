## verifier

### Added

- `zena verify` knows what a class's constructors give every object of the class. An object a function was handed, `this` among them, was made by one of the class's constructors from arguments that met its `requires`, and each field without `var` holds what the constructor stored. So `ensures (result == this.rows * this.columns)` on a method that returns `this.#cells.length` is proved from the initializer `#cells = new FixedArray<i32>(rows * columns, 0)`, with no `ensures` on the constructor. It applies to the classes of the files being verified that are not generic; a class of another package is known by what it declares.
