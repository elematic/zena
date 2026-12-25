## compiler

### Fixed

- An `await` or `yield` in a `try` inside a loop compiles when only the
  `catch` goes on with the loop, as in
  `while (true) { try { return await f(); } catch (e) {} }`.
