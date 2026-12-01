## compiler

### Added

- `Iterable.toArray()` on `Iterable<T>` and its standard library
  implementations (`IterableUtils`, `GrowableArray`, `FilteredIterable`,
  `BoundedRange`, `FromRange`, and `String`), complementing the existing
  `toArray()` methods on `String` views.
- `new Array.from(items)` and `new Array.fromIterator(iter)` on `Array<T>`,
  widened `GrowableArray.from` and `FixedArray.from` to accept any
  `Iterable<T>` (retaining the pre-sized copy path for `Array<T>`), and added
  `GrowableArray.fromIterator` and `FixedArray.fromIterator` for `Iterator<T>`.
