## compiler

### Added

- `zena:signals`: `unowned(fn)` to run code without tracking reads and outside
  the enclosing effect's ownership scope.

## zenafx

### Added

- `TerminalBuffer`, `TerminalLine`, `TerminalSpan`, `CellStyle`,
  `TerminalLineEditor`, `encodeVtKey`, and `TerminalView` in `zenafx-ui` with
  scoped ANSI/VT parsing (16/256/24-bit SGR colors, bold/dim/italic/underline/inverse,
  cursor movement, `EL`/`ED` redraws, DECTCEM cursor visibility, VT100 deferred
  wrap, scrollback), monospace viewport `(columns, rows)` measurement via
  `watchSize`, raw-mode VT key encoding matching `zena-lang:terminal`'s
  `KeyDecoder`, cooked-mode line editing with history and paste, and an
  interactive `examples/zenafx/terminal/` demo.

### Fixed

- `zenafx-platform`: `watchProperty` and `queryResolvedProperty` now arm host
  attribute watch flags and resolve `StyleKeyHost` attributes (`width`, `height`,
  etc.).
- `zenafx-ui`: `SlotPart` mounts child views under `unowned(...)` so child
  views' reactive `@signal` effects are not disposed by enclosing slot effects.
