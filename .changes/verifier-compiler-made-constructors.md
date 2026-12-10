## verifier

### Changed

- `zena verify` proves of the objects of a class that declares no constructor what the constructor the compiler makes gives every one of them: with `final class Preset { n: i32 = 4; }`, that `preset.n == 4`.
- A constructor's `static requires` is now supposed of every object of the class, also when the class is not `final`. Before, it was supposed for a `final` class only, because a subclass that declares no constructor gets one from the compiler, and nothing asked whether that constructor's call of the superclass's met the clause. That call is now asked about, and a call that does not meet the clause is reported at the subclass's declaration.
