## compiler

### Fixed

- Unboxing a boxed tuple arm containing a `_` hole (such as `(false, _)`) or forwarding a held `inline (false, _)` value into a wider inline tuple union (`inline (true, T) | inline (false, _)`) now emits the target slot's default value when the destination slot does not accept `nullref`, and nested inline tuple unions alongside hole arms now preserve their inner discriminant.
