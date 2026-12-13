## compiler

### Added

- A cast to a refinement type checks the type's `where` condition when the program runs: `n as Positive` throws a `ContractError` with the message `Positive requires (self > 0) does not hold` when `n` is not positive. A cast to a refinement of a refinement checks each condition, the one nearest the type before `where` first. A literal that is cast is checked at compile time where the condition can be evaluated.
- `n is Positive` evaluates the condition, and narrows `n` to `Positive` where it is true, in `if`, `while`, `&&`, an `if` expression and `requires`. A `var` is narrowed to a refinement type only in the function that declares it, and not when a closure assigns it.
- A `where` condition that casts to a refinement type or tests for one is an error.

## verifier

### Added

- A cast to a refinement type is a clause of the function that has the cast. `zena verify --verbose` lists it as proved or not proved, and what follows the cast may rest on the condition. A cast that can fail is no fault.
