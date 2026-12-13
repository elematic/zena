## compiler

### Added

- A number, string or boolean literal is a value of a refinement type when the type's `where` condition is true for it: `let p: Positive = 5;` compiles, and `let p: Positive = 0;` is the error `0 is not of type 'Positive': Positive requires (self > 0).` The compiler evaluates the condition, which may use `self`, literals, top-level `let`s initialized with a literal, comparisons, `&&`, `||`, `!`, `+`, `-`, `*` and `%`. A condition with anything else (a call, a member, a floating-point number) is an error at the literal.
