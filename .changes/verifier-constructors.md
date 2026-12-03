## verifier

### Added

- A new object's fields are known from its constructor's declaration: a parameter written `this.x`, or handed to a field by the initializer list (`: #x = x`), is that field of the object the call returns. An immutable field is known always, and a mutable one when the constructor has no body and the class no superclass.
