## formatter

### Fixed

- Emit the `operator` keyword when formatting operator methods and interface
  operator signatures (`+`, `-`, `==`, `[]`, `[]=`, and so on).
- Emit the `declare` modifier on declared class fields and methods (including
  `declare operator` and `declare static`), placing `abstract`, `final`, and
  `declare` before `static` to match the parser grammar.
