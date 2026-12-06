# ZenaFX Native Terminal and Inline Micro-Apps

## Status

- **Status**: Proposed (Phase 1 implementation in progress).
- **Date**: 2026-12-06
- **Scope**: Turning ZenaFX's terminal widget (`packages/zenafx-ui/src/terminal.zena`)
  into a real desktop terminal emulator backed by an OS pseudoterminal (PTY),
  with a pure-Zena VT100/xterm emulator and a Kitty-style APC protocol for
  running sandboxed ZenaFX micro-apps inline in terminal scrollback (locally
  and over SSH).
- **Related**:
  - [zenafx-ui.md](./zenafx-ui.md) — ZenaFX scene protocol, multi-component
    `SharedHost`, and capability-gated runtime linking.
  - [zenafx-platform-core.md](./zenafx-platform-core.md) — `PlatformRuntime`
    and `RenderCore` architecture.

## Overview

ZenaFX already has the ingredients of a terminal emulator:

- `zfx` (`packages/zenafx`) runs native windows on macOS and Linux using
  `winit`, `taffy`, `parley`, `vello_cpu`, `softbuffer`, and `arboard`.
- `SharedHost` in `packages/zenafx/src/loader/mod.rs` hosts multiple isolated
  WebAssembly components in one window over a single `PlatformRuntime` and
  input dispatcher, mounting a child component's root onto a parent-supplied
  `zenafx:host/scene.node` (used today by `zenafx-chrome` via
  `zenafx:host/browser`).
- `packages/zenafx-ui/src/terminal_buffer.zena` and `terminal.zena` implement
  a streaming ANSI/VT screen buffer with SGR styling, soft-wrap reflow, and a
  virtualized `TerminalView` widget.

Because child ZenaFX components mount directly into host scene nodes, a
ZenaFX terminal can embed interactive GUI micro-apps directly inside its
scrollback stream as real UI trees. A micro-app can render native text,
buttons, inputs, and charts at arbitrary height inside the terminal's output
flow, scroll with surrounding command output, and talk back to the CLI process
that launched it over the same PTY — locally or over `ssh`, with no extra
server or authentication.

## Design choices

### Pure-Zena VT emulator in `terminal_buffer.zena`

All VT100/xterm state machine logic stays in Zena inside
`packages/zenafx-ui/src/terminal_buffer.zena` rather than wrapping a native
Rust VT library (`alacritty_terminal` or `vt100`):

1. **One implementation across desktop and browser**: the same terminal
   component runs in native `zfx` and in `zenafx-web` (for playground
   terminals and WebSocket/SSH sessions).
2. **Inline micro-apps live natively in the scrollback model**: a traditional
   cell-grid library assumes every row has uniform monospace cells. Owning the
   scrollback model in Zena lets variable-height embedded component blocks sit
   directly between text rows, survive resize reflows cleanly, and keep their
   own layout and focus state.
3. **Minimal host surface**: the Rust host only exposes a thin OS PTY handle
   (`zenafx:host/pty`) and a multi-slot component mounter (`zenafx:host/embed`).

### Capability isolation for micro-apps

A terminal emulator needs privileged OS access (spawning a login shell on a
PTY, mounting child components). Micro-apps launched from terminal output —
especially over `ssh` — must be treated as untrusted UI code:

- `zenafx:host/pty@0.1.0` is bound only when explicitly granted (`--allow-pty`).
- `zenafx:host/embed@0.1.0` is bound only when explicitly granted
  (`--allow-embed`).
- Components mounted through `zenafx:host/embed` run in isolated
  `wasmtime::Store` instances with `Capabilities::default()` (no filesystem,
  no network, no `zena:wasm`, no `pty`, no `embed`). Their only I/O is their
  assigned viewport `node` and an optional bidirectional message channel
  (`zenafx:host/channel@0.1.0`) back to the terminal that mounted them.

## Host WIT interfaces

Three interfaces are added to `zenafx:host@0.1.0` in
`packages/zenafx/wit/zenafx.wit`.

### `zenafx:host/pty@0.1.0`

Provides a real OS pseudoterminal backed by POSIX `openpty` + `setsid` +
`TIOCSCTTY` + `TIOCSWINSZ` (via `libc`, already in the workspace) on macOS and
Linux.

```wit
interface pty {
  record spawn-options {
    /// Program to execute; defaults to `$SHELL` (or `/bin/zsh` on macOS, `/bin/sh` elsewhere).
    program: option<string>,
    /// Arguments passed to the program (excluding argv[0]).
    args: list<string>,
    /// Initial working directory; defaults to the host process's current directory.
    cwd: option<string>,
    /// Extra environment variables merged over the inherited environment.
    env: list<tuple<string, string>>,
    /// Initial terminal width in columns.
    columns: u16,
    /// Initial terminal height in rows.
    rows: u16,
  }

  resource session {
    /// Raw byte stream read from the PTY master fd (merged child stdout/stderr).
    output: func() -> stream<u8>;
    /// Write bytes (keystrokes, paste, VT/APC replies) to the PTY master fd.
    write: async func(data: list<u8>) -> bool;
    /// Update the PTY window size (`TIOCSWINSZ`), delivering `SIGWINCH`.
    resize: func(columns: u16, rows: u16);
    /// Send a POSIX signal number (e.g. `SIGINT = 2`, `SIGTERM = 15`) to the
    /// foreground process group.
    signal: func(sig: u32);
    /// Wait for the child process to exit and return its exit status (or `-sig`
    /// if terminated by a signal).
    wait: async func() -> s32;
  }

  spawn: func(options: spawn-options) -> result<session, string>;
}
```

The host sets `TERM=xterm-256color`, `COLORTERM=truecolor`,
`TERM_PROGRAM=zenafx`, and `TERM_PROGRAM_VERSION=0.1.0` unless overridden in
`options.env`. Dropping a `session` closes the master fd and terminates the
child process group so no orphan shell processes survive window close.

### `zenafx:host/channel@0.1.0`

Bound only to components mounted via `zenafx:host/embed`. Ordinary standalone
ZenaFX components that do not import `zenafx:host/channel` still mount cleanly
as display-only or self-contained widgets.

```wit
interface channel {
  /// Initial payload bytes passed in `embed.mount-options.init-data`.
  init-data: func() -> list<u8>;
  /// Stream of messages sent from the embedder (for example, from a remote CLI
  /// over PTY APC frames).
  incoming: func() -> stream<list<u8>>;
  /// Send a message back to the embedder (forwarded to the CLI over PTY stdin).
  send: async func(payload: list<u8>) -> bool;
  /// Signal normal completion and optional summary text for collapsed scrollback.
  finish: func(summary: option<string>);
}
```

### `zenafx:host/embed@0.1.0`

Generalizes `zenafx:host/browser` to allow any number of concurrent embedded
child components inside one `GuestScene`, sharing the same `PlatformRuntime`
and `SharedHost`.

```wit
interface embed {
  use scene.{node};

  record mount-options {
    /// Initial payload bytes exposed via `zenafx:host/channel.init-data`.
    init-data: list<u8>,
    /// Optional human-readable title for logs and frame headers.
    title: option<string>,
  }

  enum exit-kind {
    finished,
    closed,
    trapped,
  }

  record embed-exit {
    kind: exit-kind,
    summary: option<string>,
    message: string,
  }

  resource embedded-app {
    /// Messages sent by the micro-app via `zenafx:host/channel.send`.
    messages: func() -> stream<list<u8>>;
    /// Deliver a message to the micro-app's `zenafx:host/channel.incoming` stream.
    send: async func(payload: list<u8>) -> bool;
    /// Wait until the micro-app calls `channel.finish`, is closed, or traps.
    wait: async func() -> embed-exit;
    /// Stop the micro-app worker immediately.
    close: func();
  }

  /// Mount a zero-capability micro-app component from raw `.wasm` bytes into
  /// `viewport`. Compiled artifacts are cached by SHA-256 content hash.
  mount-bytes: func(
    viewport: borrow<node>,
    wasm: list<u8>,
    options: mount-options,
  ) -> result<embedded-app, string>;

  /// Mount a zero-capability micro-app component from a local `.wasm` file path
  /// into `viewport`.
  mount-path: func(
    viewport: borrow<node>,
    path: string,
    options: mount-options,
  ) -> result<embedded-app, string>;

  /// Return whether a `.wasm` component with the given lowercase hex SHA-256
  /// digest is already cached on the host.
  has-cached: func(sha256: string) -> bool;

  /// Mount a previously cached component by its lowercase hex SHA-256 digest.
  mount-cached: func(
    viewport: borrow<node>,
    sha256: string,
    options: mount-options,
  ) -> result<embedded-app, string>;
}
```

#### Component caching for transferred micro-apps

When `mount-bytes` receives a `.wasm` binary over APC (for example over SSH),
the host computes its SHA-256 digest and stores both `<sha256>.wasm` and its
precompiled `<sha256>.zenafx.cwasm` under the user's cache directory
(`$XDG_CACHE_HOME/zenafx/microapps/` or `~/Library/Caches/zenafx/microapps/`).
Subsequent runs of the same micro-app hit `has-cached(sha256)` and mount via
`mount-cached` in milliseconds without re-transferring bytes or running
Cranelift.

#### Shutdown and lock safety

`GuestScene` maintains an `Arc<Mutex<HashMap<u32, ComponentHandle>>>` of all
active embedded component workers. Dropping `GuestScene` signals stop on the
root component, `active_app`, and every embedded worker before closing the
input dispatcher channel, ensuring no worker thread holds an unanswered
listener reply during teardown.

## Wire protocol (APC over PTY)

Programs running inside the terminal — local binaries, shell scripts, or
remote programs over `ssh` — communicate with the ZenaFX terminal using
standard ECMA-48 Application Program Command (APC) sequences:

```text
ESC _ ZFX;<header>[;<base64-payload>] ESC \
```

where `ESC _` is `0x1B 0x5F` and `ESC \` (ST) is `0x1B 0x5C`. Standard
terminals ignore unknown APC sequences cleanly, and `tmux` forwards them when
`allow-passthrough` is enabled.

### Header format

`<header>` is a comma-separated list of `key=value` ASCII fields. Values that
may contain arbitrary UTF-8 or commas (such as titles or summaries) are
base64-encoded.

### Actions (`a=...`)

| Action    | Direction      | Fields                                                                                                                 | Meaning                                                                                    |
| :-------- | :------------- | :--------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- |
| `a=probe` | CLI → Terminal | —                                                                                                                      | Query whether the terminal supports ZFX micro-apps.                                        |
| `a=probe` | Terminal → CLI | `v=1,cap=inline+fullscreen+cache`                                                                                      | Advertise protocol version and supported modes.                                            |
| `a=query` | CLI → Terminal | `h=<sha256>`                                                                                                           | Ask whether the client cache already holds `<sha256>`.                                     |
| `a=query` | Terminal → CLI | `h=<sha256>,ok=0\|1`                                                                                                   | Report cache hit (`1`) or miss (`0`).                                                      |
| `a=open`  | CLI → Terminal | `id=<id>,m=inline\|fullscreen[,h=<sha256>][,p=<path>][,t=<b64-title>][,init=<b64>][,px=<height>][,c=0\|1][,noreply=1]` | Open a micro-app. Optional payload carries the `.wasm` bytes (or first chunk if `c=1`).    |
| `a=chunk` | CLI → Terminal | `id=<id>,c=0\|1` + `;base64`                                                                                           | Subsequent chunk of `.wasm` bytes for a pending `a=open`. `c=0` finalizes and mounts.      |
| `a=open`  | Terminal → CLI | `id=<id>,ok=1` or `id=<id>,ok=0,err=<b64>`                                                                             | Confirm mount or report error (suppressed if `noreply=1`).                                 |
| `a=msg`   | Bidirectional  | `id=<id>` + `;base64`                                                                                                  | Deliver one application message between the CLI and the micro-app's `zenafx:host/channel`. |
| `a=close` | CLI → Terminal | `id=<id>[,keep=0\|1][,summary=<b64>]`                                                                                  | Close the micro-app from the CLI side.                                                     |
| `a=close` | Terminal → CLI | `id=<id>,kind=finished\|closed\|trapped[,summary=<b64>]`                                                               | Notify the CLI that the micro-app finished, was closed by the user, or trapped.            |

### Interactive vs. fire-and-forget lifecycle

1. **Fire-and-forget widget** (e.g. an interactive sparkline, table, or diff
   viewer): the CLI emits `a=open` with `noreply=1` (plus `a=chunk` if
   streaming bytes) and exits immediately. The micro-app stays live and
   interactive inside the terminal scrollback.
2. **Interactive request/response micro-app** (e.g. a form, commit picker, or
   deployment approval card): the CLI puts its stdin into raw mode (disabling
   local echo so APC replies do not print to the screen), sends `a=open`,
   reads `a=msg` / `a=close` frames from stdin, restores cooked mode, and
   prints or acts on the result. When the micro-app finishes, the terminal
   can collapse the inline block to its `summary` line or leave it visible in
   scrollback, and automatically restores keyboard focus to the PTY.

### Trust boundary for local paths (`p=<path>`)

Local path mounting (`p=<path>`) skips base64 encoding for fast local
iteration. Because an untrusted remote host over `ssh` could emit `p=/...`
pointing at a local file, the terminal gates `p=<path>` behind a local-trust
check (disabled by default in strict/SSH mode, where `a=query` + `a=open` with
content-addressed bytes works universally).

## Pure-Zena VT emulator upgrades (`terminal_buffer.zena`)

To run `zsh`, `bash`, `git`, `less`, `htop`, `tmux`, and `ssh` comfortably,
`packages/zenafx-ui/src/terminal_buffer.zena` needs the following additions:

### Phase 1 (Core PTY & TUI compatibility)

- **Configurable LF behavior (`implicitCrOnLf: boolean`)**: defaults to `true`
  for existing WASI stream callers (`zenafx-shell`), set to `false` for real
  PTY sessions where the kernel line discipline handles `ONLCR` and raw-mode
  TUIs rely on bare `0x0A` preserving the current column.
- **APC and OSC hooks**:
  - Parse `ESC _ ... ST` (`PARSE_APC` / `PARSE_APC_ESC`) and invoke an
    `onApc(payload: String)` callback without touching terminal cells.
  - Capture `OSC` payloads (`ESC ] ... BEL/ST`) and invoke
    `onOsc(code: i32, payload: String)` for window titles (`OSC 0` / `OSC 2`)
    and working directory (`OSC 7`).
  - Skip `DCS` (`ESC P ... ST`), `SOS` (`ESC X ... ST`), and `PM`
    (`ESC ^ ... ST`) strings cleanly so unrecognized escape strings never leak
    onto the screen.
- **Alternate screen buffer**: `CSI ? 1049 h/l` (plus `?47 h/l` and
  `?1047 h/l`) switching between the primary scrollback buffer and a
  fixed-viewport alternate buffer while saving/restoring primary cursor state.
- **Scroll regions and line/char editing**:
  - `DECSTBM` (`CSI top;bottom r`) top/bottom scroll margins.
  - `IL` (`CSI n L`), `DL` (`CSI n M`), `SU` (`CSI n S`), `SD` (`CSI n T`),
    Reverse Index (`ESC M`).
  - `ICH` (`CSI n @`), `DCH` (`CSI n P`), `ECH` (`CSI n X`), `VPA` (`CSI n d`),
    `CNL` (`E`), `CPL` (`F`), `DECSC`/`DECRC` (`ESC 7`, `ESC 8`, `CSI s`,
    `CSI u`).
- **Terminal queries and input modes**:
  - `onReply(data: String)` callback for `DSR` (`CSI 6 n` cursor position
    report, `CSI 5 n` device status) and `DA1` (`CSI c` / `CSI 0 c`).
  - `DECCKM` (`CSI ? 1 h/l`) application cursor keys (`ESC O A/B/C/D`).
  - Bracketed paste mode (`CSI ? 2004 h/l`), wrapping pasted text in
    `ESC [ 200 ~ ... ESC [ 201 ~`.

### Phase 2 (Daily-driver completeness)

- East Asian wide characters, combining marks, and emoji display width
  (`wcwidth` + wide-cell trailing spacers).
- Mouse reporting (`?1000`, `?1002`, `?1003`, `?1006` SGR mouse).
- DEC Special Graphics line-drawing charset (`ESC ( 0` / `ESC ( B`).
- Tabs and multiple windows (`winit` multi-window support), macOS `.app`
  bundle, and `Cmd+C`/`V`/`K`/`T`/`W` keybindings.

## Inline micro-app layout and focus in `TerminalView`

In `TerminalView` (`packages/zenafx-ui/src/terminal.zena`), scrollback is a
sequence of rows rendered inside a virtualized scrollable container. Inline
micro-apps fit into this list as dedicated block rows:

- A `TerminalLine` can optionally reference an `inlineBlockId: i32` (anchored
  at the cursor's current line when `a=open` with `m=inline` arrives, followed
  by a line feed so subsequent shell output continues cleanly below it).
- `TerminalView` renders normal lines via `TerminalRowView` and inline block
  rows via an inline frame containing a compact header (title, running/done
  pill, close button) and `hostNode(block.viewport)` where the embedded
  component draws.
- **Virtualization safety**: live embedded blocks keep their host `Node` and
  worker alive when scrolled out of the visible window so background channels
  and state persist.
- **Focus routing**:
  - Clicking inside an inline micro-app focuses the micro-app's own focusable
    widgets without `TerminalView`'s outer `onPointerDown` stealing focus back.
  - Clicking terminal text (or pressing the host escape shortcut) returns
    focus to `TerminalView` so keystrokes go back to the PTY.
  - Fullscreen takeover (`m=fullscreen`) overlays the terminal viewport with a
    host-owned header bar (`title` + `Return to terminal` button / `Cmd+Escape`)
    so the user always has an unforgeable exit path.

## Milestones

### Phase 1: Native PTY terminal + inline micro-app MVP

1. **Host capabilities**: implement `zenafx:host/pty@0.1.0`,
   `zenafx:host/embed@0.1.0`, and `zenafx:host/channel@0.1.0` in
   `packages/zenafx` (gated behind `--allow-pty` and `--allow-embed`), with
   SHA-256 `.zenafx.cwasm` caching for `mount-bytes` / `mount-cached`.
2. **VT emulator upgrades**: add `implicitCrOnLf`, APC/OSC/DCS parsing, alt
   screen (`?1049`), scroll regions (`DECSTBM`), `IL`/`DL`/`ICH`/`DCH`/`ECH`/
   `SU`/`SD`/`RI`/`VPA`, `DECSC`/`DECRC`, `DECCKM`, bracketed paste, and
   `DSR`/`DA1` replies to `packages/zenafx-ui/src/terminal_buffer.zena`, with
   unit tests covering every sequence.
3. **Inline blocks in `TerminalView`**: support inline embedded viewports and
   fullscreen takeover inside `packages/zenafx-ui/src/terminal.zena`.
4. **Native terminal app (`packages/zenafx-terminal`)**: a ZenaFX application
   component (`out/terminal-app.wasm`) wired to `zfx --terminal` (or
   `zfx --app out/terminal-app.wasm --allow-pty --allow-embed`) that spawns
   `$SHELL` on a real PTY, handles resize/title/shortcuts, and implements the
   `ZFX;` APC protocol.
5. **Inline micro-app demo + CLI helper**: a small interactive ZenaFX
   micro-app (input + buttons + live response over `zenafx:host/channel`) and
   a CLI launcher that detects ZenaFX via `a=probe`, transfers/caches the
   `.wasm` via APC, exchanges messages with the micro-app, and prints the
   user's selection back to the shell.
6. **End-to-end tests**: headless Rust integration tests in
   `packages/zenafx/tests/` exercising real PTY spawn + shell commands +
   inline micro-app mount + bidirectional APC messaging + fullscreen takeover.

### Phase 2: Daily-driver macOS polish

- Unicode wide characters (`wcwidth`) and combining marks.
- Mouse reporting (`?1000`/`?1006`) and DEC line-drawing charset.
- Tabs, split panes, and multi-window support in `zfx`.
- macOS `.app` bundle, login-shell environment loading, and Retina scroll
  performance profiling.
