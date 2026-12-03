//! Headless ZenaFX rendering, resize, cooked-mode line editing, raw-mode VT
//! key encoding, and clipboard tests for `TerminalView` (`out/terminal.wasm`).

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zenafx::loader::{GuestScene, engine};
use zenafx::ui::events::{KeyEvent, Modifiers, PointerInput};
use zenafx::ui::paint::Painter;
use zenafx::ui::surface::Scene;
use zenafx::ui::types::{Color, Command, FrameEvent};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

fn terminal_scene() -> GuestScene {
    let wasm = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out/terminal.wasm");
    assert!(
        wasm.exists(),
        "{} is missing; build it with `./target/release/zena run ./packages/zenafx:build:terminal`",
        wasm.display()
    );
    let eng = engine(false).expect("engine");
    GuestScene::load(&eng, &wasm).expect("load terminal.wasm")
}

fn frame_at(scene: &mut GuestScene, width: u32, height: u32) -> Vec<Command> {
    scene.frame(FrameEvent {
        time_ms: 0.0,
        width,
        height,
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

fn drawn_runs(scene: &mut GuestScene, width: u32, height: u32) -> Vec<(String, f32, f32, Color)> {
    scene.with_frame(
        FrameEvent {
            time_ms: 0.0,
            width,
            height,
            scale: 1.0,
        },
        |commands, text| {
            commands
                .iter()
                .filter_map(|c| match c {
                    Command::Glyphs(g) => {
                        let run = text.get(g.run).expect("live text run");
                        Some((run.content().to_owned(), g.x, g.y, run.color_of(0)))
                    }
                    _ => None,
                })
                .collect()
        },
    )
}

fn wait_for_text(
    scene: &mut GuestScene,
    width: u32,
    height: u32,
    predicate: impl Fn(&str) -> bool,
    desc: &str,
) -> String {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let runs = drawn_runs(scene, width, height);
        if let Some((found, ..)) = runs.iter().find(|(s, ..)| predicate(s)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {desc}; last runs: {:?}",
            runs.iter().map(|(s, ..)| s).collect::<Vec<_>>()
        );
        std::thread::sleep(Duration::from_millis(5));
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
    frame_at(scene, WIDTH, HEIGHT);
    scene.pointer(PointerInput::Button {
        x,
        y,
        button: 0,
        down: false,
    });
    settle(scene);
    frame_at(scene, WIDTH, HEIGHT);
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
    frame_at(scene, WIDTH, HEIGHT);
}

fn type_text(scene: &mut GuestScene, s: &str) {
    for ch in s.chars() {
        let one = ch.to_string();
        send_key(scene, &one, Some(&one), Modifiers::default());
    }
}

fn parse_size_label(status: &str) -> Option<(i32, i32)> {
    let rest = status.strip_prefix("size:")?;
    let dims = rest.split_whitespace().next()?;
    let (c, r) = dims.split_once('x')?;
    Some((c.parse().ok()?, r.parse().ok()?))
}

#[test]
fn renders_ansi_styled_banner_with_colors_underline_and_inverse() {
    let mut scene = terminal_scene();
    let background = scene.background();
    let mut painter = Painter::new(WIDTH as u16, HEIGHT as u16);
    let (commands, runs, (title_width, title_height, title_lines)) = scene.with_frame(
        FrameEvent {
            time_ms: 0.0,
            width: WIDTH,
            height: HEIGHT,
            scale: 1.0,
        },
        |commands, text| {
            let runs: Vec<_> = commands
                .iter()
                .filter_map(|c| match c {
                    Command::Glyphs(g) => {
                        let run = text.get(g.run).expect("live text run");
                        Some((run.content().to_owned(), g.x, g.y, run.color_of(0)))
                    }
                    _ => None,
                })
                .collect();
            let title_metrics = commands
                .iter()
                .filter_map(|c| match c {
                    Command::Glyphs(g) => Some(g.run),
                    _ => None,
                })
                .find_map(|id| {
                    let run = text.get(id).expect("live text run");
                    (run.content() == "zenafx-terminal").then(|| {
                        let l = run.layout();
                        (l.width(), l.height(), l.lines().count())
                    })
                })
                .expect("title glyph run id");
            painter.draw(commands, background, text);
            (commands.to_vec(), runs, title_metrics)
        },
    );

    for expected in [
        "┌",
        "zenafx-terminal",
        "Bold",
        "Dim",
        "Italic",
        "Underline",
        "Inverse",
        "256-color",
        "truecolor",
        "ready",
    ] {
        assert!(
            runs.iter().any(|(s, ..)| s.contains(expected)),
            "expected {expected:?} in runs: {:?}",
            runs.iter().map(|(s, ..)| s).collect::<Vec<_>>()
        );
    }

    // 24-bit truecolor span (`rgb(120, 220, 180)`) carries its RGB foreground.
    let (_, _, _, tc_color) = runs
        .iter()
        .find(|(s, ..)| s == "truecolor")
        .expect("truecolor span");
    assert!(
        (tc_color.r - 120.0 / 255.0).abs() < 0.02
            && (tc_color.g - 220.0 / 255.0).abs() < 0.02
            && (tc_color.b - 180.0 / 255.0).abs() < 0.02,
        "unexpected truecolor fg: {tc_color:?}"
    );

    // Dim span has reduced alpha relative to normal spans.
    let (_, _, _, dim_color) = runs.iter().find(|(s, ..)| s == "Dim").expect("Dim span");
    let (_, _, _, bold_color) = runs.iter().find(|(s, ..)| s == "Bold").expect("Bold span");
    assert!(
        dim_color.a < bold_color.a,
        "dim alpha {} should be less than bold alpha {}",
        dim_color.a,
        bold_color.a
    );

    // ` zenafx-terminal ` (with leading/trailing spaces inside a cyan pill)
    // must stay on a single line aligned with `┌` and not wrap or clip.
    let (_, corner_x, corner_y, _) = runs.iter().find(|(s, ..)| s == "┌").expect("┌ span");
    let (_, title_x, title_y, _) = runs
        .iter()
        .find(|(s, ..)| s == "zenafx-terminal")
        .expect("zenafx-terminal span");
    assert!(
        title_x > corner_x && (title_y - corner_y).abs() < 4.0,
        "banner pill should sit beside ┌ on row 0 without wrapping: corner=({corner_x}, {corner_y}), title=({title_x}, {title_y}), title_size=({title_width}x{title_height}, lines={title_lines})"
    );
    assert_eq!(title_lines, 1, "banner pill text must stay on a single line");
    assert!(
        title_height < 24.0,
        "banner pill text must not wrap onto two lines, got height {title_height}"
    );

    // `Underline` span renders a 1px underline quad directly beneath its text.
    let (_, ul_x, ul_y, _) = runs
        .iter()
        .find(|(s, ..)| s == "Underline")
        .expect("Underline span");
    let has_underline_bar = commands.iter().any(|c| match c {
        Command::Quad(q) => {
            (q.bounds.height - 1.0).abs() < 0.5
                && q.bounds.width > 20.0
                && (q.bounds.x - ul_x).abs() < 4.0
                && q.bounds.y > *ul_y
                && q.bounds.y < *ul_y + 24.0
        }
        _ => false,
    });
    assert!(has_underline_bar, "expected 1px underline bar under Underline");

    // Status bar `Toggle raw` sits cleanly above the bordered terminal frame.
    let (_, _, btn_y, _) = runs
        .iter()
        .find(|(s, ..)| s == "Toggle raw")
        .expect("Toggle raw button");
    let terminal_frame = commands
        .iter()
        .filter_map(|c| match c {
            Command::Quad(q) if q.border_color.is_some() && q.bounds.height > 200.0 => {
                Some(q.bounds)
            }
            _ => None,
        })
        .next()
        .expect("terminal frame quad");
    assert!(
        *btn_y + 16.0 < terminal_frame.y,
        "status bar should sit cleanly above terminal frame: btn_y={btn_y}, frame_y={}",
        terminal_frame.y
    );

    // Confirm the rasterized terminal rendered visible glyphs.
    let lit = painter
        .pixels()
        .iter()
        .filter(|px| px.r > 80 || px.g > 80 || px.b > 80)
        .count();
    assert!(lit > 100, "expected rendered terminal glyphs, got {lit} lit pixels");
}

#[test]
fn measures_viewport_and_updates_columns_and_rows_on_resize() {
    let mut scene = terminal_scene();
    // Wait for initial 800x600 viewport measurement to replace the 80x24 default.
    let wide_status = wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| parse_size_label(s).is_some_and(|(c, r)| c != 80 || r != 24),
        "measured 800x600 terminal size",
    );
    let (wide_cols, wide_rows) = parse_size_label(&wide_status).expect("wide size");
    assert!(
        wide_cols >= 40 && wide_rows >= 15,
        "unexpected 800x600 cell grid: {wide_cols}x{wide_rows}"
    );

    // Shrink the window and verify `onResize` reports a smaller grid.
    let narrow_status = wait_for_text(
        &mut scene,
        420,
        280,
        |s| parse_size_label(s).is_some_and(|(c, r)| c < wide_cols && r < wide_rows),
        "shrunk 420x280 terminal size",
    );
    let (narrow_cols, narrow_rows) = parse_size_label(&narrow_status).expect("narrow size");
    assert!(
        narrow_cols < wide_cols && narrow_rows < wide_rows,
        "expected smaller grid than {wide_cols}x{wide_rows}, got {narrow_cols}x{narrow_rows}"
    );
}

#[test]
fn cooked_mode_typing_paste_history_and_in_place_redraw() {
    let mut scene = terminal_scene();
    frame_at(&mut scene, WIDTH, HEIGHT);

    // Click inside the terminal body to focus it.
    click(&mut scene, 200.0, 200.0);

    // Type + paste from clipboard + submit.
    type_text(&mut scene, "hello ");
    scene.clipboard().write("from-clip");
    send_key(
        &mut scene,
        "v",
        None,
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    send_key(&mut scene, "Enter", None, Modifiers::default());

    wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| s.contains("echo:hello from-clip"),
        "echoed cooked-mode command",
    );

    // Run `redraw` which uses CUU + ED 0 to overwrite two lines with one.
    type_text(&mut scene, "redraw");
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| s.contains("redrawn cleanly"),
        "in-place redrawn line",
    );
    let runs = drawn_runs(&mut scene, WIDTH, HEIGHT);
    assert!(
        !runs.iter().any(|(s, ..)| s.contains("step one") || s.contains("step two")),
        "old redrawn lines should have been erased: {:?}",
        runs.iter().map(|(s, ..)| s).collect::<Vec<_>>()
    );

    // Press ArrowUp twice to recall `hello from-clip` from history.
    send_key(&mut scene, "ArrowUp", None, Modifiers::default());
    send_key(&mut scene, "ArrowUp", None, Modifiers::default());
    wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| s.trim() == "hello from-clip",
        "recalled history command in cooked editor",
    );
}

#[test]
fn raw_mode_encodes_vt_keys_and_exits_on_ctrl_c() {
    let mut scene = terminal_scene();
    frame_at(&mut scene, WIDTH, HEIGHT);
    click(&mut scene, 200.0, 200.0);

    // Enter raw mode via command.
    type_text(&mut scene, "raw");
    send_key(&mut scene, "Enter", None, Modifiers::default());
    wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| s.contains("mode:raw"),
        "raw mode indicator",
    );

    let cases: &[(&str, Option<&str>, Modifiers, &str)] = &[
        ("ArrowUp", None, Modifiers::default(), "raw:1b 5b 41"),
        ("ArrowDown", None, Modifiers::default(), "raw:1b 5b 42"),
        ("Home", None, Modifiers::default(), "raw:1b 5b 48"),
        ("End", None, Modifiers::default(), "raw:1b 5b 46"),
        ("Delete", None, Modifiers::default(), "raw:1b 5b 33 7e"),
        ("Backspace", None, Modifiers::default(), "raw:7f"),
        (
            "Tab",
            None,
            Modifiers {
                shift: true,
                ..Modifiers::default()
            },
            "raw:1b 5b 5a",
        ),
        ("Escape", None, Modifiers::default(), "raw:1b"),
        ("q", Some("q"), Modifiers::default(), "raw:71"),
    ];
    for (key_name, text, mods, expected) in cases {
        send_key(&mut scene, key_name, *text, *mods);
        wait_for_text(
            &mut scene,
            WIDTH,
            HEIGHT,
            |s| s.contains(expected),
            expected,
        );
    }

    // Ctrl+C sends 0x03 in raw mode and the demo exits back to cooked mode.
    send_key(
        &mut scene,
        "c",
        None,
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| s.contains("mode:cooked") && s.contains("raw:03"),
        "Ctrl+C exit from raw mode",
    );
    wait_for_text(
        &mut scene,
        WIDTH,
        HEIGHT,
        |s| s.contains("[raw 1b 5b 41]"),
        "raw-mode VT output line in terminal viewport",
    );
}

#[test]
fn text_selection_copies_terminal_output_to_clipboard() {
    let mut scene = terminal_scene();
    let runs = drawn_runs(&mut scene, WIDTH, HEIGHT);
    let (x, y) = runs
        .iter()
        .find(|(s, ..)| s == "truecolor")
        .map(|(_, x, y, _)| (*x, *y))
        .expect("truecolor run");

    // Double-click `truecolor` to select the word, then Ctrl+C to copy.
    for _ in 0..2 {
        scene.pointer(PointerInput::Button {
            x: x + 12.0,
            y: y + 6.0,
            button: 0,
            down: true,
        });
        settle(&scene);
        scene.pointer(PointerInput::Button {
            x: x + 12.0,
            y: y + 6.0,
            button: 0,
            down: false,
        });
        settle(&scene);
    }
    frame_at(&mut scene, WIDTH, HEIGHT);

    send_key(
        &mut scene,
        "c",
        None,
        Modifiers {
            control: true,
            ..Modifiers::default()
        },
    );
    assert_eq!(
        scene.clipboard().read().as_deref(),
        Some("truecolor"),
        "Ctrl+C should copy selected terminal word to clipboard"
    );
}
