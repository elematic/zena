//! Headless end-to-end tests for the native ZenaFX terminal emulator
//! (`out/terminal-app.wasm`), OS PTY host capability (`zenafx:host/pty`),
//! multi-slot zero-capability micro-app embedding (`zenafx:host/embed`), and
//! the `ZFX;` APC protocol (`quick-prompt.wasm`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zenafx::loader::{Capabilities, GuestScene, engine};
use zenafx::ui::events::{KeyEvent, Modifiers, PointerInput};
use zenafx::ui::scene::Cursor;
use zenafx::ui::surface::Scene;
use zenafx::ui::types::{Command, FrameEvent};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 640;

fn out_wasm(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("out")
        .join(name);
    assert!(
        path.exists(),
        "{} is missing; build it with `./target/release/zena run ./packages/zenafx:build:examples`",
        path.display()
    );
    path
}

fn frame(scene: &mut GuestScene) -> Vec<Command> {
    scene.frame(FrameEvent {
        time_ms: 0.0,
        width: WIDTH,
        height: HEIGHT,
        scale: 1.0,
    })
}

fn settle(scene: &GuestScene) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while scene.undelivered() > 0 {
        assert!(Instant::now() < deadline, "an input was never delivered");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The text runs a frame draws, each with where it is drawn.
///
/// A frame's commands can name a run that is gone by the time the text is
/// read: `GuestScene::with_frame_blits` draws the commands, releases the
/// scene, and only then locks the text, and the component keeps running in
/// between. The renderer draws nothing for such a run (`paint.rs`), so
/// this leaves it out too, and the caller's next frame shows what replaced
/// it.
fn drawn_texts(scene: &mut GuestScene) -> Vec<(String, f32, f32)> {
    scene.with_frame(
        FrameEvent {
            time_ms: 0.0,
            width: WIDTH,
            height: HEIGHT,
            scale: 1.0,
        },
        |commands, text| {
            commands
                .iter()
                .filter_map(|c| match c {
                    Command::Glyphs(g) => text
                        .get(g.run)
                        .map(|run| (run.content().to_owned(), g.x, g.y)),
                    _ => None,
                })
                .collect()
        },
    )
}

fn poll_texts<T>(
    scene: &mut GuestScene,
    desc: &str,
    expected: &str,
    timeout_secs: u64,
    mut check: impl FnMut(&[(String, f32, f32)]) -> Option<T>,
) -> T {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_writes: Option<u32> = None;
    let mut last_embedded_ready = false;
    let mut idle_polls = 0u32;
    let mut last = Vec::new();
    loop {
        let writes = scene.writes();
        let embedded_ready = scene.all_embedded_ready();
        if last_writes != Some(writes)
            || last_embedded_ready != embedded_ready
            || scene.wants_another_frame()
            || idle_polls >= 10
            || Instant::now() >= deadline
        {
            last_writes = Some(writes);
            last_embedded_ready = embedded_ready;
            idle_polls = 0;
            last = drawn_texts(scene);
            if embedded_ready
                && scene.all_embedded_ready()
                && let Some(found) = check(&last)
            {
                return found;
            }
        } else {
            idle_polls += 1;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {desc} ({expected}); embedded_ready={embedded_ready}; last texts: {:?}",
            last.iter().map(|(s, ..)| s).collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn wait_for_joined(scene: &mut GuestScene, needle: &str, desc: &str, timeout_secs: u64) -> String {
    poll_texts(scene, desc, &format!("{needle:?}"), timeout_secs, |texts| {
        let joined = texts
            .iter()
            .map(|(s, ..)| s.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        joined.contains(needle).then_some(joined)
    })
}

fn wait_for_text(scene: &mut GuestScene, exact: &str, desc: &str, timeout_secs: u64) -> (f32, f32) {
    poll_texts(
        scene,
        desc,
        &format!("exact {exact:?}"),
        timeout_secs,
        |texts| {
            texts
                .iter()
                .find(|(s, ..)| s.trim() == exact)
                .map(|(_, x, y)| (*x, *y))
        },
    )
}

fn click(scene: &mut GuestScene, x: f32, y: f32) {
    scene.pointer(PointerInput::Button {
        x,
        y,
        button: 0,
        down: true,
    });
    settle(scene);
    frame(scene);
    scene.pointer(PointerInput::Button {
        x,
        y,
        button: 0,
        down: false,
    });
    settle(scene);
    frame(scene);
}

fn send_key(scene: &mut GuestScene, key: &str, text: Option<&str>, modifiers: Modifiers) {
    scene.key(KeyEvent {
        down: true,
        key: key.to_owned(),
        code: key.to_owned(),
        modifiers,
        repeat: false,
        text: text.map(str::to_owned),
    });
    settle(scene);
    frame(scene);
}

fn type_line(scene: &mut GuestScene, line: &str) {
    for ch in line.chars() {
        let one = ch.to_string();
        send_key(scene, &one, Some(&one), Modifiers::default());
    }
    send_key(scene, "Enter", None, Modifiers::default());
}

#[test]
fn default_load_rejects_pty_capability() {
    let wasm = out_wasm("terminal-app.wasm");
    let eng = engine(false).expect("engine");
    let err = GuestScene::load(&eng, &wasm)
        .err()
        .expect("GuestScene::load must not grant zenafx:host/pty by default");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("instantiate") || msg.contains("zenafx:host/pty"),
        "unexpected error: {msg}"
    );
}

#[cfg(unix)]
#[test]
fn native_terminal_runs_pty_shell_and_inline_microapp_over_apc() {
    let terminal_wasm = out_wasm("terminal-app.wasm");
    let microapp_wasm = out_wasm("quick-prompt.wasm");
    let zfx_bin = PathBuf::from(env!("CARGO_BIN_EXE_zfx"));
    assert!(zfx_bin.exists(), "missing {}", zfx_bin.display());

    let eng = engine(false).expect("engine");
    let mut scene = GuestScene::load_with_capabilities(
        &eng,
        &terminal_wasm,
        Capabilities {
            allow_pty: true,
            args: vec![terminal_wasm.display().to_string(), "/bin/sh".to_owned()],
            ..Capabilities::default()
        },
    )
    .expect("load terminal-app.wasm");

    wait_for_joined(&mut scene, "[live]", "PTY live status", 15);
    wait_for_joined(&mut scene, "$", "shell prompt ready", 15);
    click(&mut scene, WIDTH as f32 * 0.5, HEIGHT as f32 * 0.5);

    // Verify real PTY I/O works with standard shell commands.
    type_line(&mut scene, "echo hello-from-real-pty");

    // Wait for the command's output row and verify terminal text rows show the
    // text beam cursor.
    let (tx, ty) = wait_for_text(&mut scene, "hello-from-real-pty", "PTY echo output", 15);
    scene.pointer(PointerInput::Moved {
        x: tx + 10.0,
        y: ty + 5.0,
    });
    settle(&mut scene);
    frame(&mut scene);
    assert_eq!(
        scene.cursor(),
        Cursor::Text,
        "terminal text rows should show Text cursor"
    );

    // Launch the zero-capability micro-app inline via `zfx` auto-detecting
    // `TERM_PROGRAM=zenafx` (zero flags needed; cold transfer -> cached by SHA-256).
    let cmd = format!(
        "ANS=$({} {} --title 'Deploy Check' --init 'Pick environment'); EC=$?; echo RESULT:$ANS:$EC",
        zfx_bin.display(),
        microapp_wasm.display()
    );
    type_line(&mut scene, &cmd);

    wait_for_text(&mut scene, "Deploy Check", "inline micro-app header", 30);
    let (bx, by) = wait_for_text(&mut scene, "Staging", "inline micro-app button", 15);
    let (px_bg, py_bg) = wait_for_text(
        &mut scene,
        "Pick environment",
        "inline micro-app prompt",
        15,
    );

    // Verify cursors inside the embedded inline micro-app: Default over card
    // background and Pointer over buttons (not inherited Text from terminal).
    scene.pointer(PointerInput::Moved {
        x: px_bg + 5.0,
        y: py_bg + 5.0,
    });
    settle(&mut scene);
    frame(&mut scene);
    assert_eq!(
        scene.cursor(),
        Cursor::Default,
        "micro-app background should show Default cursor, not terminal Text cursor"
    );
    scene.pointer(PointerInput::Moved {
        x: bx + 12.0,
        y: by + 6.0,
    });
    settle(&mut scene);
    frame(&mut scene);
    assert_eq!(
        scene.cursor(),
        Cursor::Pointer,
        "micro-app buttons should show Pointer cursor"
    );
    click(&mut scene, bx + 12.0, by + 6.0);

    // Micro-app sends `staging` over `zenafx:host/channel`, calls `done(0, ...)`,
    // collapses to a summary, and the shell command receives `RESULT:staging:0`.
    wait_for_joined(
        &mut scene,
        "RESULT:staging:0",
        "shell received micro-app reply and exit code 0",
        20,
    );
    wait_for_joined(
        &mut scene,
        "Deploy Check: staging",
        "collapsed inline summary",
        15,
    );

    // Run a second time to exercise the client SHA-256 cache hit path (`a=query` -> ok=1).
    let cmd2 = format!(
        "ANS=$({} {} --title 'Second Run' --init 'Pick again'); EC=$?; echo SECOND:$ANS:$EC",
        zfx_bin.display(),
        microapp_wasm.display()
    );
    type_line(&mut scene, &cmd2);
    wait_for_text(
        &mut scene,
        "Second Run",
        "cached inline micro-app header",
        20,
    );
    let (px, py) = wait_for_text(
        &mut scene,
        "Production",
        "cached inline micro-app button",
        15,
    );
    click(&mut scene, px + 12.0, py + 6.0);
    wait_for_joined(
        &mut scene,
        "SECOND:production:0",
        "second cached micro-app reply",
        20,
    );

    // Run a third time and click `Cancel` to verify non-zero exit code propagation (`done(1, ...)`).
    let cmd3 = format!(
        "{} {} --title 'Abort Check' --init 'Press abort'; echo CANCELLED:$?",
        zfx_bin.display(),
        microapp_wasm.display()
    );
    type_line(&mut scene, &cmd3);
    wait_for_text(&mut scene, "Abort Check", "abort micro-app header", 20);
    wait_for_text(&mut scene, "Press abort", "abort micro-app prompt", 15);
    let (cx, cy) = wait_for_text(&mut scene, "Cancel", "cancel micro-app button", 15);
    click(&mut scene, cx + 12.0, cy + 6.0);
    wait_for_joined(
        &mut scene,
        "CANCELLED:1",
        "non-zero exit code propagated from channel.done(1)",
        20,
    );

    // Fullscreen takeover mode + host-owned `Return to terminal` escape hatch.
    let fs_cmd = format!(
        "{} {} --fullscreen --detach --title 'Fullscreen Demo' --init 'Takeover view'",
        zfx_bin.display(),
        microapp_wasm.display()
    );
    type_line(&mut scene, &fs_cmd);
    let (rx, ry) = wait_for_text(
        &mut scene,
        "Return to terminal",
        "fullscreen host return button",
        20,
    );
    wait_for_text(
        &mut scene,
        "Takeover view",
        "fullscreen micro-app content",
        15,
    );
    click(&mut scene, rx + 20.0, ry + 6.0);

    // After closing fullscreen, typing in the terminal still reaches the live PTY.
    type_line(&mut scene, "echo back-in-shell");
    wait_for_text(&mut scene, "back-in-shell", "returned to live PTY", 15);
}
