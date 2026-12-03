## compiler

### Added

- Conditional conformance on generic classes via class-body `when (T extends C, ...) [implements I, ...] { ... }` blocks, enabling per-specialization interface conformance and conditional instance methods/accessors.
- Primitives, enums, and distinct aliases over stringable types now satisfy `<T extends Stringable>` as a type-parameter constraint, matching `<T extends Equatable>` and `<T extends Hashable>`.
- Tagged-template primitive boxing (`BoxAdaptation`) now supports interface targets (such as `Stringable` and unions containing `Stringable`).

## formatter

### Added

- Formatting support for `when (...) [implements ...] { ... }` conditional conformance blocks inside generic classes.

## zenadoc

### Added

- Extraction of methods and accessors declared inside `when` conditional conformance blocks.

## language-service

### Added

- Document symbol outline support for members declared inside `when` conditional conformance blocks.
