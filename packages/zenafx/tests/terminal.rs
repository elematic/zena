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
    let (commands, runs) = scene.with_frame(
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
            painter.draw(commands, background, text);

            let find_word_rect = |needle: &str| {
                commands.iter().find_map(|c| match c {
                    Command::Glyphs(g) => {
                        let run = text.get(g.run).expect("live text run");
                        let start = run.content().find(needle)? as u32;
                        let end = start + needle.len() as u32;
                        let r = text.selection(g.run, start, end).into_iter().next()?;
                        Some((
                            g.run,
                            g.x + r.x,
                            g.y + r.y,
                            r.width,
                            r.height,
                            run.layout().lines().count(),
                            run.layout().height(),
                        ))
                    }
                    _ => None,
                })
            };

            let (_, corner_x, corner_y, ..) = find_word_rect("┌").expect("┌ span");
            let (_, title_x, title_y, _, _, title_lines, title_height) =
                find_word_rect("zenafx-terminal").expect("zenafx-terminal span");
            assert!(
                title_x > corner_x && (title_y - corner_y).abs() < 4.0,
                "banner pill should sit beside ┌ on row 0 without wrapping: corner=({corner_x}, {corner_y}), title=({title_x}, {title_y}), title_height={title_height}, lines={title_lines}"
            );
            assert_eq!(title_lines, 1, "banner pill text must stay on a single line");
            assert!(
                title_height < 24.0,
                "banner pill text must not wrap onto two lines, got height {title_height}"
            );

            // ` zenafx-terminal ` emits a `Command::Decoration` pill behind the title.
            let has_title_deco = commands.iter().any(|c| match c {
                Command::Decoration(d) => {
                    d.background.is_some()
                        && (d.bounds.y - title_y).abs() < 6.0
                        && d.bounds.width > 40.0
                }
                _ => false,
            });
            assert!(
                has_title_deco,
                "expected RangeDecoration background behind zenafx-terminal"
            );

            // 24-bit truecolor span (`rgb(120, 220, 180)`) paints green-dominant ink in its rect.
            let (_, tc_x, tc_y, tc_w, tc_h, ..) =
                find_word_rect("truecolor").expect("truecolor span");
            let w = painter.size().0 as usize;
            let h = painter.size().1 as usize;
            let pixels = painter.pixels();
            let has_truecolor_ink =
                ((tc_y.floor() as usize)..((tc_y + tc_h).ceil() as usize).min(h)).any(|py| {
                    ((tc_x.floor() as usize)..((tc_x + tc_w).ceil() as usize).min(w)).any(|px| {
                        let c = pixels[py * w + px];
                        c.g > 150 && c.b > 120 && c.g > c.r + 40
                    })
                });
            assert!(
                has_truecolor_ink,
                "expected truecolor green-teal glyph pixels inside `truecolor`"
            );

            // Dim span has lower luminance than Bold span on dark background.
            let max_luma = |rx: f32, ry: f32, rw: f32, rh: f32| -> u32 {
                let mut best = 0u32;
                for py in (ry.floor() as usize)..((ry + rh).ceil() as usize).min(h) {
                    for px in (rx.floor() as usize)..((rx + rw).ceil() as usize).min(w) {
                        let c = pixels[py * w + px];
                        best = best.max(c.r as u32 + c.g as u32 + c.b as u32);
                    }
                }
                best
            };
            let (_, dim_x, dim_y, dim_w, dim_h, ..) = find_word_rect("Dim").expect("Dim span");
            let (_, bold_x, bold_y, bold_w, bold_h, ..) =
                find_word_rect("Bold").expect("Bold span");
            assert!(
                max_luma(dim_x, dim_y, dim_w, dim_h) < max_luma(bold_x, bold_y, bold_w, bold_h),
                "Dim span should render dimmer than Bold span"
            );

            // `Underline` span paints a continuous horizontal underline bar near the bottom of its rect.
            let (_, ul_x, ul_y, ul_w, ul_h, ..) =
                find_word_rect("Underline").expect("Underline span");
            let x0 = (ul_x.floor() as usize + 2).min(w);
            let x1 = ((ul_x + ul_w).floor() as usize).saturating_sub(2).min(w);
            let y_start = (ul_y + ul_h * 0.65).floor() as usize;
            let y_end = ((ul_y + ul_h).ceil() as usize).min(h);
            let has_underline = (y_start..y_end).any(|py| {
                x1 > x0 + 8
                    && (x0..x1).all(|px| {
                        let c = pixels[py * w + px];
                        c.r > 60 || c.g > 60 || c.b > 60
                    })
            });
            assert!(
                has_underline,
                "expected continuous underline stroke under `Underline`"
            );

            (commands.to_vec(), runs)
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
        |s| s.trim() == "$ hello from-clip",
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
    let commands = frame_at(&mut scene, WIDTH, HEIGHT);
    let (x, y) = {
        let text = scene.text();
        let text = text.lock().unwrap();
        commands
            .iter()
            .find_map(|c| match c {
                Command::Glyphs(g) => {
                    let run = text.get(g.run).expect("live text run");
                    let start = run.content().find("truecolor")? as u32;
                    let end = start + "truecolor".len() as u32;
                    let r = text.selection(g.run, start, end).into_iter().next()?;
                    Some((g.x + r.x + r.width * 0.5, g.y + r.y + r.height * 0.5))
                }
                _ => None,
            })
            .expect("truecolor span rect")
    };

    // Double-click `truecolor` to select the word, then Ctrl+C to copy.
    for _ in 0..2 {
        scene.pointer(PointerInput::Button {
            x,
            y,
            button: 0,
            down: true,
        });
        settle(&scene);
        scene.pointer(PointerInput::Button {
            x,
            y,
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
