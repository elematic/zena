//! Headless end-to-end tests for the interactive ZenaFX shell (`out/shell.wasm`).
//!
//! Exercises:
//! - Booting `shell.wasm` with `allow_wasm: true` and prebuilt first-party
//!   Wasm CLIs seeded into `/bin` inside `VirtualFilesystem`.
//! - Builtins, quoting, environment expansion, pipelines, and redirections
//!   driven through `TerminalView` keyboard input.
//! - First-party CLIs (`changes`, `zenadoc`) reading and writing the in-memory
//!   `VirtualFilesystem` with persistence across sequential commands.
//! - Interactive raw-mode TUI (`prompts.wasm`): raw-mode transitions, arrow
//!   keys, Enter submission, and `Ctrl+C` (`0x03`) cancellation returning to
//!   the cooked shell prompt.
//! - Compiling a `.zena` program inside the shell (`zena build hello.zena -o
//!   /bin/hello.wasm`) and executing the freshly built binary (`hello`).

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use zena_runtime::DirMapping;
use zenafx::loader::{Capabilities, GuestScene, engine};
use zenafx::ui::events::{KeyEvent, Modifiers, PointerInput};
use zenafx::ui::surface::Scene;
use zenafx::ui::text::TextEngine;
use zenafx::ui::types::{Command, FrameEvent};

const WIDTH: u32 = 960;
const HEIGHT: u32 = 640;

/// Serialize the tests that compile and run nested Wasm CLIs (`zena.wasm`,
/// `zenadoc.wasm`, `changes.wasm`, `prompts.wasm`). On cold caches these
/// binaries share Wasmtime's global Rayon compile pool, so starting all three
/// in parallel on a 4-vCPU CI runner starves the smaller binaries behind
/// `zena.wasm`. Builtin and UI shell tests remain fully parallel.
static CHILD_CLI_LOCK: Mutex<()> = Mutex::new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("packages/")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out")
}

fn shell_scene() -> GuestScene {
    let shell_wasm = out_dir().join("shell.wasm");
    assert!(
        shell_wasm.exists(),
        "{} is missing; build it with `./target/release/zena run ./packages/zenafx:build:shell`",
        shell_wasm.display()
    );
    let shell_bin = out_dir().join("shell-bin");
    assert!(
        shell_bin.join("prompts.wasm").exists(),
        "{} is missing; build it with `./target/release/zena run ./packages/zenafx:build:shell-bins`",
        shell_bin.display()
    );
    let cli_out = repo_root().join("packages/cli/out");
    assert!(
        cli_out.join("zena.wasm").exists(),
        "{} is missing; build it with `./target/release/zena run ./packages/cli:build`",
        cli_out.display()
    );
    let stdlib_dir = repo_root().join("packages/stdlib/zena");

    let eng = engine(false).expect("engine");
    let mut scene = GuestScene::load_with_capabilities(
        &eng,
        &shell_wasm,
        Capabilities {
            allow_wasm: true,
            dirs: vec![
                DirMapping {
                    host: shell_bin.to_string_lossy().into_owned(),
                    guest: "/host-bin".to_owned(),
                },
                DirMapping {
                    host: cli_out.to_string_lossy().into_owned(),
                    guest: "/host-cli".to_owned(),
                },
                DirMapping {
                    host: stdlib_dir.to_string_lossy().into_owned(),
                    guest: "/stdlib".to_owned(),
                },
            ],
            ..Capabilities::default()
        },
    )
    .expect("load shell.wasm");

    // Wait for async boot & VFS seeding to complete and focus the terminal.
    wait_for_text(&mut scene, |s| s == "[ready]", "shell [ready] status", 60);
    click(&mut scene, WIDTH as f32 * 0.5, HEIGHT as f32 * 0.5);
    scene
}

fn frame(scene: &mut GuestScene) -> Vec<Command> {
    frame_at(scene, WIDTH, HEIGHT)
}

fn frame_at(scene: &mut GuestScene, width: u32, height: u32) -> Vec<Command> {
    scene.frame(FrameEvent {
        time_ms: 0.0,
        width,
        height,
        scale: 1.0,
    })
}

fn with_frame<R>(
    scene: &mut GuestScene,
    f: impl FnOnce(&[Command], &TextEngine) -> R,
) -> R {
    with_frame_at(scene, WIDTH, HEIGHT, f)
}

fn with_frame_at<R>(
    scene: &mut GuestScene,
    width: u32,
    height: u32,
    f: impl FnOnce(&[Command], &TextEngine) -> R,
) -> R {
    scene.with_frame(
        FrameEvent {
            time_ms: 0.0,
            width,
            height,
            scale: 1.0,
        },
        f,
    )
}

fn settle(scene: &GuestScene) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while scene.undelivered() > 0 {
        assert!(Instant::now() < deadline, "an input was never delivered");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The text runs a frame draws. A run that is gone by the time the text is
/// read is left out, as the renderer draws nothing for it: see
/// `drawn_texts` in `native_terminal.rs`.
fn drawn_texts(scene: &mut GuestScene) -> Vec<String> {
    with_frame(scene, |commands, text| {
        commands
            .iter()
            .filter_map(|c| match c {
                Command::Glyphs(g) => text.get(g.run).map(|run| run.content().to_owned()),
                _ => None,
            })
            .collect()
    })
}

fn wait_for_text(
    scene: &mut GuestScene,
    predicate: impl Fn(&str) -> bool,
    desc: &str,
    timeout_secs: u64,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_writes: Option<u32> = None;
    let mut idle_polls = 0u32;
    let mut last_texts = Vec::new();
    loop {
        let writes = scene.writes();
        let should_draw = last_writes != Some(writes)
            || scene.wants_another_frame()
            || idle_polls >= 10
            || Instant::now() >= deadline;
        if should_draw {
            last_writes = Some(writes);
            idle_polls = 0;
            last_texts = drawn_texts(scene);
            if let Some(found) = last_texts.iter().find(|s| predicate(s)) {
                return found.clone();
            }
        } else {
            idle_polls += 1;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {desc}; last texts: {last_texts:?}"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn wait_for_joined(scene: &mut GuestScene, needle: &str, desc: &str, timeout_secs: u64) -> String {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut last_writes: Option<u32> = None;
    let mut idle_polls = 0u32;
    let mut last_texts = Vec::new();
    loop {
        let writes = scene.writes();
        let should_draw = last_writes != Some(writes)
            || scene.wants_another_frame()
            || idle_polls >= 10
            || Instant::now() >= deadline;
        if should_draw {
            last_writes = Some(writes);
            idle_polls = 0;
            last_texts = drawn_texts(scene);
            let joined = last_texts.join("\n");
            if joined.contains(needle) {
                return joined;
            }
        } else {
            idle_polls += 1;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {desc} ({needle:?}); last texts: {last_texts:?}"
        );
        std::thread::sleep(Duration::from_millis(15));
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

fn type_text(scene: &mut GuestScene, s: &str) {
    for ch in s.chars() {
        let one = ch.to_string();
        send_key(scene, &one, Some(&one), Modifiers::default());
    }
}

fn run_command(scene: &mut GuestScene, cmd: &str) {
    type_text(scene, cmd);
    send_key(scene, "Enter", None, Modifiers::default());
}

#[test]
fn shell_boots_and_runs_builtins_pipelines_and_redirects() {
    let mut scene = shell_scene();

    // Banner lists seeded /bin commands.
    let initial = drawn_texts(&mut scene).join(" ");
    assert!(
        initial.contains("ZenaFX Shell") && initial.contains("prompts") && initial.contains("zena"),
        "expected welcome banner with seeded commands, got: {initial}"
    );

    // Builtins, lazy env expansion across `&&`, output redirect, and input redirect.
    run_command(
        &mut scene,
        "export GREET=hello && echo \"$GREET vfs\" > /tmp/msg.txt && cat < /tmp/msg.txt",
    );
    wait_for_joined(&mut scene, "hello vfs", "redirected output", 10);
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after builtins", 10);

    // Directory navigation updates status bar cwd.
    run_command(&mut scene, "cd /tmp && ls");
    wait_for_joined(&mut scene, "msg.txt", "ls in /tmp", 10);
    wait_for_text(&mut scene, |s| s == "/tmp", "cwd status /tmp", 10);

    // Pipeline into `cat` builtin.
    run_command(&mut scene, "echo 'piped ok' | cat");
    wait_for_joined(&mut scene, "piped ok", "piped output", 10);
}

#[test]
fn shell_runs_first_party_changes_and_zenadoc_over_vfs() {
    let _child_cli = CHILD_CLI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = shell_scene();

    // `changes status` reads /work/.changes/config.json + demo.md from VFS.
    // Allow generous headroom on CI where multiple tests compile `.wasm` CLIs
    // in parallel on fewer cores.
    run_command(&mut scene, "changes status");
    wait_for_joined(&mut scene, "demo", "changes status output", 120);
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after changes", 60);

    // `zenadoc` reads hello.zena from VFS and writes JSON back into VFS,
    // which a subsequent `cat` command observes.
    run_command(
        &mut scene,
        "zenadoc hello.zena --stdlib-root /stdlib -o /tmp/api.json && cat /tmp/api.json",
    );
    wait_for_joined(&mut scene, "\"name\": \"main\"", "zenadoc json output", 120);
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after zenadoc", 60);
}

#[test]
fn shell_runs_interactive_prompts_in_raw_mode_and_handles_ctrl_c() {
    let _child_cli = CHILD_CLI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = shell_scene();

    // Launch `prompts` and complete the full interactive Clack wizard.
    run_command(&mut scene, "prompts");
    wait_for_text(&mut scene, |s| s == "[raw]", "raw mode active", 120);
    wait_for_joined(&mut scene, "What is the package called?", "text prompt", 60);

    // 1. Text prompt
    type_text(&mut scene, "demo-cli");
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_joined(
        &mut scene,
        "What kind of package is it?",
        "select prompt",
        30,
    );

    // 2. Select prompt: move down to `Command` and submit
    send_key(&mut scene, "ArrowDown", None, Modifiers::default());
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_joined(
        &mut scene,
        "Which targets does it build for?",
        "multiselect prompt",
        30,
    );

    // 3. Multiselect prompt: accept default `[0]`
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_joined(&mut scene, "Publish it now?", "confirm prompt", 30);

    // 4. Confirm prompt: accept default `false`
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_joined(
        &mut scene,
        "demo-cli: command, 1 targets, not published",
        "prompts summary",
        30,
    );
    wait_for_text(&mut scene, |s| s == "[ready]", "cooked mode restored", 30);

    // Launch `prompts` again and cancel with Ctrl+C (delivered as 0x03 in raw mode).
    run_command(&mut scene, "prompts");
    wait_for_text(&mut scene, |s| s == "[raw]", "second raw mode", 60);
    send_key(
        &mut scene,
        "c",
        None,
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    wait_for_joined(&mut scene, "Cancelled", "prompts cancelled", 30);
    wait_for_text(
        &mut scene,
        |s| s == "[ready]",
        "cooked mode after ctrl-c",
        30,
    );
}

#[test]
fn shell_compiles_and_executes_zena_program_inside_vfs() {
    let _child_cli = CHILD_CLI_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut scene = shell_scene();

    // `zena run hello.zena` executes a nested child with `inherit_stdio: true`;
    // its `console.log(...)` must stream back into the shell terminal.
    run_command(&mut scene, "zena run hello.zena");
    wait_for_joined(
        &mut scene,
        "Hello from ZenaFX Shell!",
        "zena run console.log output",
        120,
    );
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after zena run", 60);

    // Compile `/work/hello.zena` into `/bin/hello.wasm` inside the VFS, then
    // execute `hello` via PATH resolution (spawnModuleBytes).
    run_command(
        &mut scene,
        "zena build hello.zena -o /bin/hello.wasm --target zena-component && hello VFS",
    );
    wait_for_joined(&mut scene, "Hello from VFS!", "compiled hello output", 120);
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after zena build", 60);
}

#[test]
fn shell_supports_tab_completion_and_exit() {
    let mut scene = shell_scene();

    // Tab-complete a filename in cwd: `cat hel` -> `cat hello.zena`.
    type_text(&mut scene, "cat hel");
    send_key(&mut scene, "Tab", None, Modifiers::default());
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_joined(
        &mut scene,
        "Hello from ${who}!",
        "tab-completed hello.zena",
        10,
    );
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after tab", 10);

    // Tab-complete across relative parent paths: `cd ../` lists `bin/  tmp/  work/`,
    // then typing `b` + Tab completes `cd ../bin/`.
    type_text(&mut scene, "cd ../");
    send_key(&mut scene, "Tab", None, Modifiers::default());
    wait_for_joined(
        &mut scene,
        "bin/  tmp/  work/",
        "cd ../ tab candidates",
        10,
    );
    type_text(&mut scene, "b");
    send_key(&mut scene, "Tab", None, Modifiers::default());
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_text(&mut scene, |s| s == "/bin", "cwd after cd ../bin/", 10);

    // `ls -l` uses right-aligned space padding (no tabs) so columns line up.
    run_command(&mut scene, "ls -l");
    let joined = wait_for_joined(&mut scene, "zenadoc.wasm", "ls -l /bin", 10);
    assert!(
        !joined.contains('\t'),
        "ls -l output should not contain tabs: {joined}"
    );

    // `exit 0` ends the session cleanly and updates status bar.
    run_command(&mut scene, "exit 0");
    wait_for_text(&mut scene, |s| s == "[exited:0]", "exited status", 10);
    wait_for_joined(
        &mut scene,
        "[session exited with code 0]",
        "exit message",
        10,
    );
}

#[test]
fn shell_auto_scrolls_and_copies_multiline_lines_without_spurious_newlines() {
    let mut scene = shell_scene();

    // Emit more lines than fit in the 640px viewport so the buffer overflows.
    let mut cmd = String::new();
    for i in 1..=35 {
        if i > 1 {
            cmd.push_str(" && ");
        }
        cmd.push_str(&format!("echo 'row {i:02} alpha beta'"));
    }
    run_command(&mut scene, &cmd);
    wait_for_joined(
        &mut scene,
        "row 35 alpha beta",
        "auto-scrolled final row",
        15,
    );
    wait_for_text(
        &mut scene,
        |s| s == "[ready]",
        "ready after overflow output",
        15,
    );

    // Verify row 35 is painted within the visible viewport bounds (auto-scrolled)
    // and that the overflowing dark terminal paints a light scrollbar thumb.
    let (row35_y, has_light_thumb) = with_frame(&mut scene, |commands, text| {
        let row35_y = commands
            .iter()
            .find_map(|c| match c {
                Command::Glyphs(g) => {
                    let s = text.get(g.run).expect("live text run").content();
                    s.contains("row 35 alpha beta").then_some(g.y)
                }
                _ => None,
            })
            .expect("row 35 should be painted");
        let has_light_thumb = commands.iter().any(|c| match c {
            Command::Quad(q) => {
                q.bounds.width <= 8.0
                    && q.bounds.height > 12.0
                    && q.background
                        .is_some_and(|bg| bg.r > 0.8 && bg.g > 0.8 && bg.b > 0.8 && bg.a > 0.1)
            }
            _ => false,
        });
        (row35_y, has_light_thumb)
    });
    assert!(
        row35_y > 0.0 && row35_y < HEIGHT as f32,
        "row 35 should be scrolled into viewport [0, {HEIGHT}], got y={row35_y}"
    );
    assert!(
        has_light_thumb,
        "expected a light-colored scrollbar thumb on the dark overflowing terminal"
    );

    // Shrink the window vertically: the bottom line (row 35) must remain inside
    // the smaller viewport rather than scrolling off the bottom.
    let short_h: u32 = 300;
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut shrunk_y = None;
    while Instant::now() < deadline {
        let y = with_frame_at(&mut scene, WIDTH, short_h, |cmds, text| {
            cmds.iter().find_map(|c| match c {
                Command::Glyphs(g) => {
                    let s = text.get(g.run).expect("live text run").content();
                    s.contains("row 35 alpha beta").then_some(g.y)
                }
                _ => None,
            })
        });
        if let Some(y) = y
            && y > 0.0
            && y < short_h as f32
        {
            shrunk_y = Some(y);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        shrunk_y.is_some(),
        "row 35 should remain visible inside the shrunken 300px viewport"
    );

    // Restore window size before testing multi-line drag selection & copy.
    frame(&mut scene);
    std::thread::sleep(Duration::from_millis(20));
    frame(&mut scene);

    // Drag-select across `ls -l /bin` rows and copy: same-line spans (including
    // spaces and colored filenames) must stay on one line, with `\n` only
    // between rows.
    run_command(&mut scene, "clear && ls -l /bin");
    wait_for_joined(&mut scene, "zenadoc.wasm", "ls -l after clear", 10);
    wait_for_text(&mut scene, |s| s == "[ready]", "ready before copy", 10);

    let ((first_x, first_y), (last_x, last_y)) = with_frame(&mut scene, |commands, text| {
        let first = commands
            .iter()
            .find_map(|c| match c {
                Command::Glyphs(g) => {
                    let s = text.get(g.run).expect("live text run").content();
                    (s.starts_with('-') && g.y > 40.0).then_some((g.x, g.y))
                }
                _ => None,
            })
            .expect("first ls -l row");
        let last = commands
            .iter()
            .find_map(|c| match c {
                Command::Glyphs(g) => {
                    let run = text.get(g.run).expect("live text run");
                    let s = run.content();
                    s.contains("zenadoc.wasm")
                        .then_some((g.x + run.layout().width() + 4.0, g.y))
                }
                _ => None,
            })
            .expect("zenadoc.wasm row");
        (first, last)
    });

    scene.pointer(PointerInput::Button {
        x: first_x,
        y: first_y + 6.0,
        button: 0,
        down: true,
    });
    settle(&scene);
    scene.pointer(PointerInput::Moved {
        x: last_x,
        y: last_y + 6.0,
    });
    settle(&scene);
    scene.pointer(PointerInput::Button {
        x: last_x,
        y: last_y + 6.0,
        button: 0,
        down: false,
    });
    settle(&scene);
    frame(&mut scene);

    send_key(
        &mut scene,
        "c",
        None,
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    let copied = scene
        .clipboard()
        .read()
        .expect("Ctrl+C should copy multi-line terminal selection");
    let lines: Vec<&str> = copied.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("- ") && line.ends_with(" prompts.wasm")),
        "expected prompts.wasm ls -l entry on a single line with spaces intact, got:\n{copied}"
    );
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("- ") && line.ends_with(" zenadoc.wasm")),
        "expected zenadoc.wasm ls -l entry on a single line with spaces intact, got:\n{copied}"
    );
    assert_eq!(
        lines.len(),
        5,
        "expected 5 ls -l lines with no spurious newlines between spans, got:\n{copied}"
    );
}

#[test]
fn shell_copies_banner_and_help_preserving_whitespace() {
    let mut scene = shell_scene();

    run_command(&mut scene, "help");
    wait_for_joined(&mut scene, "Commands in /bin:", "help output", 10);
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after help", 10);

    // Drag-select from the top-left of the welcome banner (`┌`) down to
    // `Commands in /bin:` line.
    let ((start_x, start_y), (end_x, end_y)) = with_frame(&mut scene, |commands, text| {
        let start = commands
            .iter()
            .find_map(|c| match c {
                Command::Glyphs(g) => {
                    let s = text.get(g.run).expect("live text run").content();
                    s.starts_with("┌").then_some((g.x, g.y))
                }
                _ => None,
            })
            .expect("banner top-left glyph");
        let end = commands
            .iter()
            .find_map(|c| match c {
                Command::Glyphs(g) => {
                    let run = text.get(g.run).expect("live text run");
                    let s = run.content();
                    s.contains("zenadoc")
                        .then_some((g.x + run.layout().width() + 4.0, g.y))
                }
                _ => None,
            })
            .expect("banner/help bottom glyph");
        (start, end)
    });

    scene.pointer(PointerInput::Button {
        x: start_x,
        y: start_y + 6.0,
        button: 0,
        down: true,
    });
    settle(&scene);
    scene.pointer(PointerInput::Moved {
        x: end_x,
        y: end_y + 6.0,
    });
    settle(&scene);
    scene.pointer(PointerInput::Button {
        x: end_x,
        y: end_y + 6.0,
        button: 0,
        down: false,
    });
    settle(&scene);
    let sel_cmds = frame(&mut scene);

    send_key(
        &mut scene,
        "c",
        None,
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    let copied = scene
        .clipboard()
        .read()
        .expect("Ctrl+C should copy banner and help");

    let first_line = copied.lines().next().unwrap_or("");
    assert_eq!(
        first_line, "┌   ZenaFX Shell   VirtualFilesystem + WASI 0.3",
        "banner first line should preserve spaces without newlines:\n{copied}"
    );
    let second_line = copied.lines().nth(1).unwrap_or("");
    assert!(
        second_line.starts_with("│  /bin: "),
        "banner second line should keep `│  /bin: ` on one line:\n{copied}"
    );

    // Check that selection highlight quads on the first line cover the spaces
    // between `┌` and `ZenaFX Shell` (not 0-width).
    let line0_sel_width: f32 = sel_cmds
        .iter()
        .filter_map(|c| match c {
            Command::Quad(q)
                if (q.bounds.y - start_y).abs() < 6.0
                    && q.background
                        .is_some_and(|bg| bg.b > 0.8 && bg.r < 0.4 && bg.a < 0.4) =>
            {
                Some(q.bounds.width)
            }
            _ => None,
        })
        .sum();
    assert!(
        line0_sel_width > 300.0,
        "selection highlight on line 0 should cover text AND spaces, got total width {line0_sel_width}"
    );
}

#[test]
fn shell_mounts_host_local_directory_natively() {
    let temp = std::env::temp_dir().join(format!(
        "zenafx-shell-local-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp);
    std::fs::create_dir_all(&temp).expect("create temp dir");
    std::fs::write(temp.join("from_host.txt"), "hello-from-disk\n").expect("write host file");

    let shell_wasm = out_dir().join("shell.wasm");
    let shell_bin = out_dir().join("shell-bin");
    let eng = engine(false).expect("engine");
    let mut scene = GuestScene::load_with_capabilities(
        &eng,
        &shell_wasm,
        Capabilities {
            allow_wasm: true,
            dirs: vec![
                DirMapping {
                    host: shell_bin.to_string_lossy().into_owned(),
                    guest: "/host-bin".to_owned(),
                },
                DirMapping {
                    host: temp.to_string_lossy().into_owned(),
                    guest: "/local".to_owned(),
                },
            ],
            ..Capabilities::default()
        },
    )
    .expect("load shell.wasm with /local mount");

    wait_for_text(&mut scene, |s| s == "[ready]", "shell [ready] status", 60);
    click(&mut scene, WIDTH as f32 * 0.5, HEIGHT as f32 * 0.5);

    run_command(
        &mut scene,
        "cat /local/from_host.txt && echo written-from-shell > /local/out.txt",
    );
    wait_for_text(
        &mut scene,
        |s| s.contains("hello-from-disk"),
        "cat /local/from_host.txt output",
        30,
    );
    wait_for_text(&mut scene, |s| s == "[ready]", "ready after /local write", 30);

    let written = std::fs::read_to_string(temp.join("out.txt")).expect("read out.txt from host");
    assert_eq!(written, "written-from-shell\n");
    let _ = std::fs::remove_dir_all(&temp);
}

#[test]
fn shell_virtualizes_large_scrollback_and_retains_constant_nodes() {
    let mut scene = shell_scene();

    // Emit 120 numbered rows across two commands to build deep scrollback.
    for batch in 0..2 {
        let mut cmd = String::new();
        for i in 1..=60 {
            let idx = batch * 60 + i;
            if i > 1 {
                cmd.push_str(" && ");
            }
            cmd.push_str(&format!("echo 'vrow-{idx:03}'"));
        }
        run_command(&mut scene, &cmd);
        let target = format!("vrow-{:03}", (batch + 1) * 60);
        wait_for_joined(&mut scene, &target, &target, 15);
        wait_for_text(&mut scene, |s| s == "[ready]", "ready after batch", 15);
    }

    let commands = frame(&mut scene);
    let glyph_cmds = commands
        .iter()
        .filter(|c| matches!(c, Command::Glyphs(_)))
        .count();
    let total_nodes = scene.inspect_render_tree().len();
    assert!(
        glyph_cmds < 45,
        "expected viewport virtualization to bound glyph runs (< 45), got {glyph_cmds}"
    );
    assert!(
        total_nodes < 100,
        "expected retained render tree nodes to stay O(viewport) (< 100), got {total_nodes}"
    );

    // Scroll back up toward the top and verify an early row renders cleanly.
    for _ in 0..16 {
        scene.pointer(PointerInput::Wheel {
            x: WIDTH as f32 * 0.5,
            y: HEIGHT as f32 * 0.5,
            dx: 0.0,
            dy: -200.0,
        });
        frame(&mut scene);
        settle(&scene);
    }
    wait_for_joined(&mut scene, "vrow-001", "scrolled back up to early row", 10);
    let scrolled_nodes = scene.inspect_render_tree().len();
    assert!(
        scrolled_nodes < 105,
        "expected retained nodes after scroll-up to remain bounded (< 105), got {scrolled_nodes}"
    );
}
