## zenafx

### Added

- Add `zenafx:host/pty@0.1.0` (`--allow-pty`) for spawning native OS pseudoterminals on macOS and Linux, and default-on iframe-like `zenafx:host/embed@0.1.0` + `zenafx:host/channel@0.1.0` for mounting zero-capability child ZenaFX components from bytes into caller-owned viewports (with recursive nesting limits, per-store memory limits, SHA-256 `.zenafx.cwasm` caching, bidirectional messaging, and `done(exit-code, summary)` lifecycle events).
- Extend `TerminalBuffer` and `TerminalView` (`packages/zenafx-ui`) with alternate screen (`?1049`), scroll regions (`DECSTBM`), `IL`/`DL`/`SU`/`SD`/`RI`/`ICH`/`DCH`/`ECH`/`VPA`/`DECSC`/`DECRC`, `DECCKM`, bracketed paste, `DSR`/`DA1` replies, APC/OSC hooks, configurable `implicitCrOnLf`, and inline micro-app blocks inside scrollback.
- Add `packages/zenafx-terminal` (`zfx --terminal`), the `ZFX;` APC wire protocol (`docs/design/zenafx-terminal.md`), an interactive inline micro-app demo (`quick-prompt`), and native `zfx` inline/fullscreen terminal mode (auto-detected via `TERM_PROGRAM=zenafx`, with `--inline`, `--fullscreen`, and `--window` overrides).
