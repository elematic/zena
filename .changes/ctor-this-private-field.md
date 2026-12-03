## compiler

### Added

- Support `this.#field` constructor parameter shorthand for initializing
  private fields (for example `new(this.rows, this.cols, this.#cells)`),
  matching `this.field` for public fields including defaults, explicit type
  annotations, named constructors, generics, and initializer lists.

### Fixed

- Report checker errors when a `this.` or `this.#` parameter appears outside a
  constructor, names a missing or non-field member, or has an incompatible
  explicit type annotation.

## formatter

### Added

- Add formatting and AST-preservation tests for `this.#field` constructor
  parameters.
