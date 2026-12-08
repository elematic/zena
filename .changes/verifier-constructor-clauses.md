## verifier

### Fixed

- A constructor's `ensures` is supposed of the object a call of the constructor returns. A clause such as `ensures (this.cells.length == rows * columns)` was proved in the constructor's body and then told a caller of `new` nothing.
