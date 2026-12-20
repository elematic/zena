# ZenaFX Native Terminal and Inline Micro-Apps

## Status

- **Status**: Proposed (Phase 1 implementation in progress).
- **Date**: 2026-12-07
- **Scope**: Turning ZenaFX's terminal widget (`packages/zenafx-ui/src/terminal.zena`)
  into a real desktop terminal emulator backed by an OS pseudoterminal (PTY),
  with a pure-Zena VT100/xterm emulator, a default-on iframe-like embedding API
  for zero-capability ZenaFX components, and a Kitty-style APC protocol for
  running ZenaFX micro-apps inline in terminal scrollback (locally and over
  SSH).
- **Related**:
  - [zenafx-ui.md](./zenafx-ui.md) — ZenaFX scene protocol, multi-component
    `SharedHost`, and capability-gated runtime linking.
  - [components/runtime-components.md](./components/runtime-components.md) — `zena:host/extensions`
    typed WIT dynamic component loading across stores.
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
scrollback stream as real UI trees. A micro-app renders native text, buttons,
inputs, and charts at arbitrary height inside the terminal's output flow,
scrolls with surrounding command output, and talks back to the CLI process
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
3. **Minimal host surface**: the Rust host only adds a thin OS PTY handle
   (`zenafx:host/pty`) on top of ZenaFX's general component embedding API.

### Two-half CLI ↔ UI architecture (enforced locally and over SSH)

Every micro-app CLI runs as two separate halves communicating over a
bidirectional pipe:

1. **CLI half** (runs wherever the shell runs — local machine, remote host
   over `ssh`, or container; can be written in Zena, Rust, Python, Go, or any
   other language): holds the user's normal OS permissions (files, git,
   network, credentials), owns command logic, streams state or updates over
   the pipe, and reacts to user actions returned from the UI.
2. **UI half** (a zero-capability ZenaFX `.wasm` component running in the
   client terminal window): renders into its assigned viewport `node`, reads
   and writes frames on the pipe, and signals a finite lifecycle event (`done`
   with an exit code and optional collapsed summary) when finished.

Local commands use the exact same two-half split and communication pipe as
remote SSH commands. The UI half never receives direct filesystem, network, or
process capabilities locally. Because the local path exercises the same byte
pipe and zero-capability sandbox as remote execution, any micro-app CLI that
works locally works over `ssh` without code changes. (A future local-only
transport optimization — such as negotiating a Unix domain socket inside the
CLI helper library for high-bandwidth streaming — can sit transparently
underneath the same pipe API without changing either half.)

### Two-layer ZenaFX component composition model

ZenaFX supports two complementary layers for composing multiple WebAssembly
components in one window, both using **one `wasmtime::Store` per component
instance** over the window's shared `PlatformRuntime` and `Listeners`:

- **Why one `Store` per component**: a `Store` holds a component's linear
  memory, GC heap, resource handles, memory/fuel limits, and trap state, and
  can only be entered by one thread at a time. Giving each embedded component
  its own `Store` provides fault isolation (a trap or OOM kills only the
  child, leaving the parent and terminal intact), clean memory reclamation
  when a component closes, and concurrency between components. Because a
  `zenafx:host/scene.node` handle is only a `u32` ID into the shared host
  scene tree, transferring a viewport node across stores is an integer lookup
  with no data copying.

#### Layer 1: General typed-WIT component nesting (future, orthogonal to terminal)

Arbitrary ZenaFX applications that compose trusted or semi-trusted child
components with domain-specific APIs should talk over typed WIT interfaces
using Zena's `zena:host/extensions` model
([components/runtime-components.md](./components/runtime-components.md)), extended with:

- `load-bytes` (loading components from in-memory bytes rather than only
  filesystem paths),
- pluggable host interface registration so `zfx` can expose
  `zenafx:host/{scene,events,style}` to child stores,
- transferring shared host resources (`zenafx:host/scene.node`) across stores
  in typed WIT calls, and
- a standing callback inbox on the parent's `Store::run_concurrent` loop so
  child UI event handlers can invoke parent-served typed WIT methods even
  after initial mount returns.

#### Layer 2: Narrow, iframe-like embedding API (`zenafx:host/embed` + `zenafx:host/channel`)

Independent of typed-WIT extensions, many UI use cases — terminal micro-apps,
sandboxed previews, document embeds, and remote widgets — want an iframe-like
boundary: the embedder hands a child component a viewport `node`, exchanges
opaque frames over a pipe, and receives a small, fixed set of lifecycle events
(`done` with an exit code and optional summary) with no arbitrary callbacks
into the embedder.

This layer is exposed as a general ZenaFX host API (`zenafx:host/embed` and
`zenafx:host/channel`) built in Phase 1:

- **Default-on for every ZenaFX component (no `--allow-embed` flag)**: a
  parent component's authority to draw is already bounded by the `scene.node`
  handles it holds. Mounting a child component from in-memory bytes into a
  `node` the parent already owns — with zero ambient host capabilities for the
  child — does not escalate authority. Every ZenaFX component (both root apps
  and embedded children, up to `MAX_EMBED_DEPTH = 8`) receives
  `zenafx:host/embed@0.1.0` by default, enabling arbitrary recursive nesting
  (`A → B → C`).
- **Bytes and content-addressed cache only (no host-path mounting)**:
  `zenafx:host/embed` exposes only `mount-bytes`, `has-cached`, and
  `mount-cached`. There is no `mount-path` escape hatch that bypasses
  `wasi:filesystem`; a parent with filesystem access reads `.wasm` bytes
  through its own preopened directories and passes them to `mount-bytes`.
- **Resource limits**: each embedded child runs in its own `Store` with a
  bounded memory limit (64 MiB default) and nesting depth cap so an untrusted
  child cannot exhaust host memory or recurse indefinitely.
- **Zero ambient capabilities**: embedded children receive only
  `zenafx:host/{scene,events,style}`, `zenafx:host/channel`,
  `zenafx:host/embed` (subject to the depth cap), and safe WASI
  clocks/random. They never receive `zenafx:host/pty`, `wasi:filesystem`,
  `zena:wasm`, `zenafx:host/browser`, or `zenafx:host/devtools`. Explicit
  capability delegation from parent to child is left to future capability work
  and is not needed for micro-apps.

### PTY capability scope

`zenafx:host/pty@0.1.0` is a privileged OS capability. Today it is bound only
to the root component explicitly launched with `--allow-pty` (the same model
as `--allow-wasm` and `--dir`). Embedded children never inherit
`zenafx:host/pty`. Longer term, PTY is not hardcoded as root-only; it is
simply an explicit host capability that would only reach a child if explicit
capability delegation is added later.

## Host WIT interfaces

Three interfaces are added to `zenafx:host@0.1.0` in
`packages/zenafx/wit/zenafx.wit`.

### `zenafx:host/pty@0.1.0`

Provides a real OS pseudoterminal backed by POSIX `openpty` + `setsid` +
`TIOCSCTTY` + `TIOCSWINSZ` (via `libc`, already in the workspace) on macOS and
Linux. Bound only when `--allow-pty` is granted.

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

Narrow iframe-like interface bound to components mounted via
`zenafx:host/embed`. Ordinary standalone ZenaFX components that do not import
`zenafx:host/channel` still mount cleanly as display-only or self-contained
widgets.

```wit
interface channel {
  /// Initial payload bytes passed in `embed.mount-options.init-data`.
  init-data: func() -> list<u8>;
  /// Stream of messages sent from the embedder (for example, from a local or
  /// remote CLI over PTY APC frames).
  incoming: func() -> stream<list<u8>>;
  /// Send a message back to the embedder (forwarded to the CLI over PTY stdin).
  send: async func(payload: list<u8>) -> bool;
  /// Emit the finite `done` lifecycle event with an exit code (`0` for
  /// success, non-zero for cancel or error) and optional summary text for
  /// collapsed display.
  done: func(exit-code: s32, summary: option<string>);
}
```

### `zenafx:host/embed@0.1.0`

Default-on multi-slot iframe embedding API available to every ZenaFX component
(root and embedded children up to `MAX_EMBED_DEPTH`), sharing the window's
`PlatformRuntime` and `SharedHost`.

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
    /// Exit code reported by `channel.done` (`0` for success; non-zero for
    /// cancel, host close, or trap).
    exit-code: s32,
    summary: option<string>,
    message: string,
  }

  resource embedded-app {
    /// Messages sent by the embedded component via `zenafx:host/channel.send`.
    messages: func() -> stream<list<u8>>;
    /// Deliver a message to the embedded component's `zenafx:host/channel.incoming` stream.
    send: async func(payload: list<u8>) -> bool;
    /// Wait until the embedded component calls `channel.done`, is closed, or traps.
    wait: async func() -> embed-exit;
    /// Stop the embedded component worker immediately.
    close: func();
  }

  /// Mount a zero-capability child component from raw `.wasm` bytes into
  /// `viewport`. Compiled artifacts are cached by SHA-256 content hash.
  mount-bytes: func(
    viewport: borrow<node>,
    wasm: list<u8>,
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

When `mount-bytes` receives a `.wasm` binary (for example, streamed over APC),
the host computes its SHA-256 digest and stores both `<sha256>.wasm` and its
precompiled `<sha256>.zenafx.cwasm` under the user's cache directory
(`$XDG_CACHE_HOME/zenafx/microapps/` or `~/Library/Caches/zenafx/microapps/`).
Subsequent runs of the same micro-app hit `has-cached(sha256)` and mount via
`mount-cached` in milliseconds without re-transferring bytes or running
Cranelift. `sha256` is strictly validated as 64 lowercase ASCII hex digits.

#### Shutdown and lock safety

`GuestScene` maintains an `Arc<Mutex<HashMap<u32, ComponentHandle>>>` of all
active embedded component workers (at any nesting depth). Dropping
`GuestScene` signals stop on the root component, `active_app`, and every
embedded worker before closing the input dispatcher channel, ensuring no
worker thread holds an unanswered listener reply during teardown.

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

| Action    | Direction      | Fields                                                                                                      | Meaning                                                                                    |
| :-------- | :------------- | :---------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------- |
| `a=probe` | CLI → Terminal | —                                                                                                           | Query whether the terminal supports ZFX micro-apps.                                        |
| `a=probe` | Terminal → CLI | `v=1,cap=inline+fullscreen+cache`                                                                           | Advertise protocol version and supported modes.                                            |
| `a=query` | CLI → Terminal | `h=<sha256>`                                                                                                | Ask whether the client cache already holds `<sha256>`.                                     |
| `a=query` | Terminal → CLI | `h=<sha256>,ok=0\|1`                                                                                        | Report cache hit (`1`) or miss (`0`).                                                      |
| `a=open`  | CLI → Terminal | `id=<id>,m=inline\|fullscreen[,h=<sha256>][,t=<b64-title>][,init=<b64>][,px=<height>][,c=0\|1][,noreply=1]` | Open a micro-app. Optional payload carries the `.wasm` bytes (or first chunk if `c=1`).    |
| `a=chunk` | CLI → Terminal | `id=<id>,c=0\|1` + `;base64`                                                                                | Subsequent chunk of `.wasm` bytes for a pending `a=open`. `c=0` finalizes and mounts.      |
| `a=open`  | Terminal → CLI | `id=<id>,ok=1` or `id=<id>,ok=0,err=<b64>`                                                                  | Confirm mount or report error (suppressed if `noreply=1`).                                 |
| `a=msg`   | Bidirectional  | `id=<id>` + `;base64`                                                                                       | Deliver one application message between the CLI and the micro-app's `zenafx:host/channel`. |
| `a=close` | CLI → Terminal | `id=<id>[,keep=0\|1][,summary=<b64>]`                                                                       | Close the micro-app from the CLI side.                                                     |
| `a=close` | Terminal → CLI | `id=<id>,kind=finished\|closed\|trapped,code=<exit-code>[,summary=<b64>]`                                   | Notify the CLI that the micro-app finished, was closed by the user, or trapped.            |

### Interactive vs. fire-and-forget lifecycle

1. **Fire-and-forget widget** (e.g. an interactive sparkline, table, or diff
   viewer): the CLI emits `a=open` with `noreply=1` (plus `a=chunk` if
   streaming bytes) and exits immediately. The micro-app stays live and
   interactive inside the terminal scrollback, and closing it does not send
   `a=msg` or `a=close` back to the cooked shell prompt.
2. **Interactive request/response micro-app** (e.g. a form, commit picker, or
   deployment approval card): the CLI puts `/dev/tty` into no-echo cbreak input
   mode (`ICANON | ECHO` cleared, keeping `OPOST | ONLCR` enabled so normal
   stdout/stderr lines written while the GUI is open render cleanly on lines
   below the inline block without stair-stepping), sends `a=open`, reads
   `a=msg` / `a=close` frames from `/dev/tty`, restores termios, writes
   messages to stdout, and exits with the `code=<exit-code>` reported by
   `a=close`. When the micro-app finishes, the terminal collapses the inline
   block to its `summary` line and automatically restores keyboard focus to
   the PTY.

### Native `zfx` launcher (`--inline`, `--fullscreen`, auto-detection)

`zfx` implements the APC client natively (`packages/zenafx/src/inline_cli.rs`):

- When `zfx <component.wasm>` runs inside a ZenaFX terminal
  (`TERM_PROGRAM=zenafx`), it auto-detects the terminal and mounts the
  component inline in scrollback without extra flags.
- `--inline` and `--fullscreen` force terminal embedding (for example, over
  `ssh` if `TERM_PROGRAM` was not forwarded), while `--window` forces a
  standalone desktop window even from inside a ZenaFX terminal.
- `--title`, `--init`, `--height`, and `--detach` configure the mount.
- APC frames travel over `/dev/tty` so `stdout` remains clean for command
  substitution (`choice=$(zfx quick-prompt.wasm)`) and shell pipelines.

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

### Phase 1: Native PTY terminal + iframe embedding API + inline micro-apps

1. **Host APIs**: implement `zenafx:host/pty@0.1.0` (gated behind
   `--allow-pty`) and default-on `zenafx:host/embed@0.1.0` +
   `zenafx:host/channel@0.1.0` (byte/cache-only, recursive nesting with depth
   and memory limits, `done(exit-code, summary)` lifecycle event, SHA-256
   `.zenafx.cwasm` cache) in `packages/zenafx`.
2. **VT emulator upgrades**: add `implicitCrOnLf`, APC/OSC/DCS parsing, alt
   screen (`?1049`), scroll regions (`DECSTBM`), `IL`/`DL`/`ICH`/`DCH`/`ECH`/
   `SU`/`SD`/`RI`/`VPA`, `DECSC`/`DECRC`, `DECCKM`, bracketed paste, and
   `DSR`/`DA1` replies to `packages/zenafx-ui/src/terminal_buffer.zena`, with
   unit tests covering every sequence.
3. **Inline blocks in `TerminalView`**: support inline embedded viewports and
   fullscreen takeover inside `packages/zenafx-ui/src/terminal.zena`.
4. **Native terminal app (`packages/zenafx-terminal`)**: a ZenaFX application
   component (`out/terminal-app.wasm`) wired to `zfx --terminal` (or
   `zfx --app out/terminal-app.wasm --allow-pty`) that spawns `$SHELL` on a
   real PTY, handles resize/title/shortcuts, and implements the `ZFX;` APC
   protocol.
5. **Inline micro-app demo + native `zfx` launcher**: a small interactive
   ZenaFX micro-app (input + buttons + Cancel exit code over
   `zenafx:host/channel`) and native `zfx` terminal embedding mode
   (`TERM_PROGRAM=zenafx` auto-detection, `--inline`, `--fullscreen`,
   `--window`) that enforces the same pipe locally and over SSH, detects
   ZenaFX via `a=probe`, transfers/caches the `.wasm` via APC, exchanges
   messages with the micro-app, and exits with the micro-app's exit code.
6. **End-to-end tests**: headless Rust integration tests in
   `packages/zenafx/tests/` exercising real PTY spawn + shell commands +
   inline micro-app mount + bidirectional APC messaging + exit code
   propagation + fullscreen takeover + default-on component embedding without
   privileged flags.

### Phase 2: Daily-driver polish and Layer 1 typed-WIT nesting

- Layer 1 general typed-WIT component nesting in ZenaFX (bridging
  `zena:host/extensions` with `load-bytes`, `zenafx:host/{scene,events,style}`,
  transferable `scene.node`, and standing callbacks).
- Unicode wide characters (`wcwidth`) and combining marks.
- Mouse reporting (`?1000`/`?1006`) and DEC line-drawing charset.
- Tabs, split panes, and multi-window support in `zfx`.
- macOS `.app` bundle, login-shell environment loading, and Retina scroll
  performance profiling.
