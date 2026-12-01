## compiler

### Added

- `zena:fs` support on the `zena-js` target (`fs/js.zena`), backed by an
  in-memory `VirtualFilesystem` seeded from `zena:host:fs` imports.

## runtime-js

### Added

- `files?: Record<string, string>` option on `ZenaImports` to populate
  `zena:fs` for `zena-js` modules.

## playground

### Added

- Playground runs now expose project files (such as `input.txt`) to Zena
  programs through `zena:fs` (`await readFile('input.txt')`).
- Plain-text files (`.txt`) now render without Zena syntax highlighting and
  skip debounced LSP type-checks while editing.
