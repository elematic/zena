//! WASI 0.3 and `zena:wasm` capability linking and sandboxing in ZenaFX.
//!
//! Uses `packages/zenafx/fixtures/wasm-runner/` (`out/wasm-runner.wasm`), a
//! ZenaFX `@ui` component that mounts a `VirtualFilesystem`, launches
//! `out/wasm-child.wasm` via `zena:wasm`'s `spawnModule`, streams its stdout,
//! reads back the child's VFS mutation, and updates a reactive text node.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zena_runtime::DirMapping;
use zenafx::loader::{Capabilities, GuestScene, engine};
use zenafx::ui::events::PointerInput;
use zenafx::ui::surface::Scene;
use zenafx::ui::types::{Command, FrameEvent};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out")
}

fn out_wasm(name: &str) -> PathBuf {
    let path = out_dir().join(name);
    assert!(
        path.exists(),
        "{} is missing; build it with `zebra run ./packages/zenafx:build:examples`",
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

/// The text runs a frame draws, each with where it is drawn. A run that is
/// gone by the time the text is read is left out, as the renderer draws
/// nothing for it: see `drawn_texts` in `native_terminal.rs`.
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

fn wait_for_text(scene: &mut GuestScene, predicate: impl Fn(&str) -> bool, desc: &str) -> String {
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let texts = drawn_texts(scene);
        if let Some((found, ..)) = texts.iter().find(|(s, ..)| predicate(s)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {desc}; last texts: {texts:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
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

#[test]
fn default_load_rejects_wasm_capability() {
    let runner = out_wasm("wasm-runner.wasm");
    let eng = engine(false).expect("engine");
    let err = GuestScene::load(&eng, &runner)
        .err()
        .expect("GuestScene::load must not grant zena:wasm or wasi:filesystem by default");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("instantiate")
            || msg.contains("zena:wasm")
            || msg.contains("wasi:filesystem"),
        "unexpected error: {msg}"
    );
}

#[test]
fn dirs_without_allow_wasm_still_rejects_wasm_capability() {
    let runner = out_wasm("wasm-runner.wasm");
    let eng = engine(false).expect("engine");
    let caps = Capabilities {
        allow_wasm: false,
        dirs: vec![DirMapping {
            host: out_dir().display().to_string(),
            guest: "/bin".to_owned(),
        }],
        ..Capabilities::default()
    };
    let err = GuestScene::load_with_capabilities(&eng, &runner, caps)
        .err()
        .expect("dirs alone must not grant zena:wasm");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("instantiate") || msg.contains("zena:wasm"),
        "unexpected error: {msg}"
    );
}

#[test]
fn allow_wasm_without_dirs_instantiates_and_keeps_host_fs_empty() {
    let runner = out_wasm("wasm-runner.wasm");
    let _child = out_wasm("wasm-child.wasm");
    let eng = engine(false).expect("engine");
    let caps = Capabilities {
        allow_wasm: true,
        ..Capabilities::default()
    };
    let mut scene = GuestScene::load_with_capabilities(&eng, &runner, caps)
        .expect("allow_wasm without dirs should instantiate");

    // Without `--dir`, `/bin/wasm-child.wasm` is outside the sandboxed preopens,
    // so the child spawn fails cleanly rather than reading host disk.
    let status = wait_for_text(
        &mut scene,
        |s| s.starts_with("failed:"),
        "sandbox refusal status",
    );
    assert!(
        status.contains("failed:"),
        "expected clean failure without --dir, got {status:?}"
    );
}

#[test]
fn allow_wasm_runs_child_with_vfs_streams_output_and_keeps_ui_responsive() {
    let runner = out_wasm("wasm-runner.wasm");
    let _child = out_wasm("wasm-child.wasm");
    let eng = engine(false).expect("engine");
    let caps = Capabilities {
        allow_wasm: true,
        dirs: vec![DirMapping {
            host: out_dir().display().to_string(),
            guest: "/bin".to_owned(),
        }],
        ..Capabilities::default()
    };
    let mut scene = GuestScene::load_with_capabilities(&eng, &runner, caps)
        .expect("load wasm-runner with allow_wasm and /bin preopen");

    let expected = "done:0:hello:from-vfs:zenafx:from-vfs:zenafx";
    let status = wait_for_text(&mut scene, |s| s == expected, expected);
    assert_eq!(status, expected);

    // Interactive pointer input continues to work alongside child execution.
    let texts = drawn_texts(&mut scene);
    let (ping_x, ping_y) = texts
        .iter()
        .find(|(s, ..)| s == "Ping")
        .map(|(_, x, y)| (*x, *y))
        .expect("Ping button");
    click(&mut scene, ping_x + 8.0, ping_y + 6.0);
    let clicks = wait_for_text(&mut scene, |s| s == "clicks:1", "clicks:1");
    assert_eq!(clicks, "clicks:1");
}

#[test]
fn browser_chrome_sandboxes_apps_by_default_and_honors_granted_capabilities() {
    let runner = out_wasm("wasm-runner.wasm");
    let _child = out_wasm("wasm-child.wasm");
    let eng = engine(false).expect("engine");

    // Default browser chrome refuses untrusted apps importing zena:wasm.
    let mut sandboxed = GuestScene::load_browser_default(&eng, Some(&runner))
        .expect("load default browser chrome");
    let banner = wait_for_text(
        &mut sandboxed,
        |s| s.contains("instantiate") || s.contains("zena:wasm") || s.contains("wasi:filesystem"),
        "chrome sandbox error banner",
    );
    assert!(!banner.is_empty());

    // Passing explicit capabilities allows the framed app to launch its child.
    let caps = Capabilities {
        allow_wasm: true,
        dirs: vec![DirMapping {
            host: out_dir().display().to_string(),
            guest: "/bin".to_owned(),
        }],
        ..Capabilities::default()
    };
    let mut granted =
        GuestScene::load_browser_default_with_capabilities(&eng, Some(&runner), caps)
            .expect("load browser chrome with granted capabilities");

    let expected = "done:0:hello:from-vfs:zenafx:from-vfs:zenafx";
    wait_for_text(&mut granted, |s| s == expected, expected);
    let texts = drawn_texts(&mut granted);
    let (_, _, status_y) = texts
        .iter()
        .find(|(s, ..)| s == expected)
        .expect("framed app output");
    assert!(
        *status_y > 60.0,
        "framed app should render below chrome toolbar, got y={status_y}"
    );
}
