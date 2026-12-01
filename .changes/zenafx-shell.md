## zenafx

### Added

- Added the interactive ZenaFX shell application (`packages/zenafx-shell`), backed by `VirtualFilesystem`, `TerminalView`, and `zena:wasm` interactive sessions, with shell builtins, pipelines, redirects, tab completion, raw-mode TUI forwarding, and prebuilt first-party Wasm CLIs (`prompts`, `changes`, `zenadoc`, `zebra`, and `zena`).
- Added `set-scroll` across `zenafx-render`, `zenafx-platform`, and `zenafx-ui`, enabling sticky auto-scroll in `TerminalView`.

### Fixed

- Swapped `SlotPart` children atomically before disposing previous nodes so reactive row updates do not flash while typing.
- Joined same-line selected text runs without inserting spurious newlines during multi-line clipboard copy.

## runtime-wasmtime

### Fixed

- Propagated interactive session stdio pipes and virtual terminal backends to nested `zena:wasm/run` children launched with `inherit_stdio`, so commands such as `zena run` stream output back to the enclosing session.
