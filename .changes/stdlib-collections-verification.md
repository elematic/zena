## compiler

### Added

- Export `NonNegative = i32 where (self >= 0)` from `zena:core` and type
  `GrowableArray.length`, `ByteBuffer.length`, `HashMap.size`, `OrderedHashMap.size`,
  `HashSet.size`, and `OrderedHashSet.size` as `NonNegative`.
- Verified `spec invariant` and contract clauses on `GrowableArray`,
  `GrowableArrayIterator`, `FixedArray.slice`, `ImmutableArray.slice`,
  `ImmutableArrayIterator`, `ByteBuffer`, `ByteArray` utilities (`newByteArray`,
  `copyBytes`, `bytesEqual`), `HashMap`, `OrderedHashMap`, `HashSet`, and
  `OrderedHashSet`.
- Export `readonly function clampRangeBounds(range: Range<i32>, length: i32)`
  from `zena:core` with verified `[0, length]` clamping contracts, and mark
  `Range.bounds` and `Range.contains` `readonly`.

### Changed

- `GrowableArray.pop()` now requires `this.#length > 0`, throwing `ContractError`
  on an empty array instead of decrementing `#length` to `-1` and trapping.
- `ByteBuffer` constructor, `writeBytesSlice`, `writeBufferRange`, `getByte`, and
  `setByte` now enforce `requires` preconditions (`ContractError`), and chunk
  rotation checks against 32-bit length overflow.
- `HashMap` bucket capacity rounding and resizing guard against non-positive
  capacities and 32-bit capacity/size overflow.

### Fixed

- Reachability only registers declared class invariants for instantiated or
  reachably named classes (avoiding pulling unreached stdlib classes into
  minimal programs), and queues `String.#fromHandle` whenever JS-string
  targets queue `$stringCreate`.
- `ValueAnalysis` `getterRead` recognizes single-field getters whose classes
  declare invariants or return refinement types, and `entryGuards` follows
  `isFact` refinement checks on throwing guard blocks.

## verifier

### Fixed

- Skip standalone verification of concrete classes' phase-2 `<ctor-body>` helpers
  in `Verifier.receive`, since `<ctor-body>` receives `this` without `<ctor-init>`
  and the class's `<constructor>` already verifies the full construction end to end.
