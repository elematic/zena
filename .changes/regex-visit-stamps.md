## compiler

### Fixed

- A `Regex` no longer misses a match after an earlier match over an input
  longer than a thousand bytes. `new Regex('^a+b$')` matched 1,700 `a`s and a
  `b`, and then did not match 700 `a`s and a `b`.
