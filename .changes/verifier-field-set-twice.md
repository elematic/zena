## verifier

### Fixed

- A field that a constructor's initializer list sets after a `this.` parameter did, as in `new(this.width, scale: i32) : width = width * scale`, is no longer supposed to hold the argument. `zena verify` proved a false clause about such a field.
