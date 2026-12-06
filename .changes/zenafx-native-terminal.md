## zenafx

### Added

- Add `zenafx:host/pty@0.1.0` (`--allow-pty`) for spawning native OS pseudoterminals on macOS and Linux, and `zenafx:host/embed@0.1.0` + `zenafx:host/channel@0.1.0` (`--allow-embed`) for mounting zero-capability ZenaFX micro-apps into arbitrary scene viewports with SHA-256 content-addressed `.zenafx.cwasm` caching and bidirectional messaging.
- Extend `TerminalBuffer` and `TerminalView` (`packages/zenafx-ui`) with alternate screen (`?1049`), scroll regions (`DECSTBM`), `IL`/`DL`/`SU`/`SD`/`RI`/`ICH`/`DCH`/`ECH`/`VPA`/`DECSC`/`DECRC`, `DECCKM`, bracketed paste, `DSR`/`DA1` replies, APC/OSC hooks, configurable `implicitCrOnLf`, and inline micro-app blocks inside scrollback.
- Add `packages/zenafx-terminal` (`zfx --terminal`), the `ZFX;` APC wire protocol (`docs/design/zenafx-terminal.md`), an interactive inline micro-app demo (`quick-prompt`), and `zfx-inline.py` for launching inline or fullscreen micro-apps locally and over SSH.
