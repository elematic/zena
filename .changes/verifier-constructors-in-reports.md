## verifier

### Added

- The report of a proved clause lists the constructors the proof needs: "The proof needs the constructor of 'Table' (line 11)." A constructor is listed when the clause cannot be proved without what that constructor guarantees, so the list shows which proofs an edit to the constructor could undo. `ClauseResult.constructorsNeeded` holds the classes and where each constructor is declared.
- The report of a clause that is not proved lists the constructors the verifier had used when it found the failure: "The verifier used the constructor of 'Table' (line 11)." A failure that is certain lists none. Its report ends after the values, as in "It fails for n = -1." or "It always fails.": the verifier has shown that every call with those arguments fails, whatever the fields of the objects hold. `ClauseResult.constructorsUsed` holds the classes.
