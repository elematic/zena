## verifier

### Added

- A failure that happens whatever the verifier does not know is a fault. After finding values that break a clause, the verifier asks whether any values of the unknowns would avoid the failure with the same arguments, and when none would it reports the failure as real. A function that breaks a clause on an object it made itself is now a fault: `let counter = new Counter(9, 10); counter.increment(); counter.increment();` fails `increment`'s `requires (this.count < this.limit)` at the second call.

### Changed

- A real failure with no argument to name reads `It always fails.` instead of `It can fail.`
