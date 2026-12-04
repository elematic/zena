## verifier

### Added

- A report shows the fields a failure read as they were when the function was called, written as the source writes them: `It fails when the function is called with this.count = 2147483647, where result = -2147483648.` `ClauseResult.atCall` holds them.
- A report says when a failure needs two parameters to be one object (`counter and other the same object`), and its example keeps parameters apart when the failure does not need that. `ClauseResult.sameObjects` holds the groups.
- `ClauseResult.restsOnCallState`: whether a failure rests on the state the function is called in and on nothing else the verifier does not know. The report then says so, where it used to list everything the verifier does not know.

### Changed

- A method's name in a report is `Class.method`, with the class as the source names it. It used to carry the compiler's suffix, as in `Counter_s7906.increment`.

## smt

### Added

- `Terms.isPartOf(part, whole)`: whether a term is another or one of the terms it is made of.
