## compiler

### Fixed

- An inline tuple whose element is a class, returned, passed or boxed
  where the element is an interface (`inline (Bird, i32)` as
  `inline (Named, i32)`), packs the element instead of failing with a
  cast failure when the program runs. This covers inline tuple unions
  such as `inline (true, Bird) | (false, _)` as well.
