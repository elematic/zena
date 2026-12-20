## compiler

### Fixed

- Synthesized and substituted ownership handles (`new Resource()`, `this`
  in a resource method, reading an `Own<R>` field, `Own<this>` returns,
  and `Own<T>` in generic classes) now substitute their alias target so
  they widen directly to union handles such as `Own<A | B>` and
  `Borrow<A | B>`.
