## formatter

### Fixed

- Preserve destructuring patterns (records, tuples, and arrays) in function,
  method, and closure parameters instead of printing the parser's synthetic
  `$$destruct_N` placeholder name.
