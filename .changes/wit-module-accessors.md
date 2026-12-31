## compiler

### Changed

- Interface-level and world-level WIT `get()`/`set()` accessors now synthesize
  as exported Zena module accessors (`export document: Own<Document> { get { ... } }`)
  rather than functions, matching resource property accessors.
- Reading a module accessor that returns `Own<T>` no longer records a flow
  move on the accessor identifier, so repeated reads of an owning getter (such
  as `document`) work without false use-after-move errors.
