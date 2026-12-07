## compiler

### Fixed

- Recovering parses keep `return`, `yield`, `break`, and `continue` statements when `;` is missing at a line break, before `}`, or at end of file, and keep member accesses after `.#`, `?.`, and `?.#` while typing (#1481).
