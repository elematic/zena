## compiler

### Added

- Exported template literal and refinement path string types from `zena:path`:
  `AbsolutePathString` (`` `/${String}` ``), `TrailingSlashPath`
  (`` `${String}/` ``), `RelativePathString`, and `NonEmptyPathSegment`.
- Added `ensureTrailingSlash(path)` returning `TrailingSlashPath` and
  `ensureAbsolute(path)` returning `AbsolutePathString`, plus statically typed
  factories (`AbsolutePath.fromAbsolute`, `RelativePath.fromRelative`,
  `PathSegment.fromSegment`) and conversions (`toAbsoluteString`,
  `toRelativeString`, `toSegmentString`).
- Added mutable `#`-private `spec invariant` declarations and verified
  contracts to `StringReader`, `StringBuilder`, and `StringTable`, plus
  `StringBuilder.isEmpty`.
- Added `readonly` modifiers and verified `spec ensures` contracts across
  `zena:path`, `zena:string`, `String`, `StringReader`, `StringTable`,
  `template-match`, `number-format`, and `number-parse`.

### Fixed

- Guarded `StringReader.skipBytes` against 32-bit overflow, `skipBytesWhile`
  against re-entrant cursor advancement past the end of the source, and
  `advance()` on WTF-16 inputs against stepping past the end of the string.
- Guarded `StringBuilder` chunk growth and `StringTable.roundUpPow2` against
  32-bit signed integer overflow.
- Guarded `isCanonicalIntSliceBounded` in `template-match.zena` against
  wrap-around when computing `end - start`.
- Gated class-invariant reachability on class emission evidence so unreached
  stdlib classes with declared invariants are not pulled into compilation or
  verification runs.

## verifier

### Added

- Added `packages/verifier/test/stdlib-strings-paths_test.zena` verifying
  `zena:path`, `zena:string`, `String`, `StringReader`, `StringBuilder`,
  `StringTable`, `template-match`, and template-typed path callers with zero
  faults.
