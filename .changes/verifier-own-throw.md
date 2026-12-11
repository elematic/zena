## verifier

### Fixed

- A function that assigns a field or a module variable, throws, and
  catches what it threw was taken to write nothing, so a caller's
  false clause about that field could be proved.
