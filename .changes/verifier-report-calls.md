## verifier

### Added

- A report on a callee's `requires` that fails at a call names the fields the clause read, as the caller writes them: for `slot.take()`, `It fails when the function is called with slot.#held = 0, slot.#lent = 1.` It used to list everything the verifier does not know.
