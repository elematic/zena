//! Browser chrome framing, live navigation, history, and capability isolation.
//!
//! Exercises the reusable `zenafx-ui` views (`Toolbar`, `Button`, `TextInput`)
//! inside `packages/zenafx-chrome` (`out/chrome.wasm`) hosting standard
//! application components (`button.wasm`, `cards.wasm`, `styles.wasm`) over
//! one shared `PlatformRuntime` / `RenderCore`.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use zenafx::loader::{GuestScene, engine};
use zenafx::ui::events::{KeyEvent, Modifiers, PointerInput};
use zenafx::ui::surface::Scene;
use zenafx::ui::types::{Command, FrameEvent, Rect};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

fn out_wasm(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("out")
        .join(name);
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

/// Every drawn text run along with its top-left `(x, y)` position. A run
/// that is gone by the time the text is read is left out, as the renderer
/// draws nothing for it: see `drawn_texts` in `native_terminal.rs`.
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

fn find_text(scene: &mut GuestScene, exact: &str) -> Option<(f32, f32)> {
    drawn_texts(scene)
        .into_iter()
        .find(|(s, ..)| s == exact)
        .map(|(_, x, y)| (x, y))
}

fn has_text_containing(scene: &mut GuestScene, needle: &str) -> bool {
    drawn_texts(scene)
        .iter()
        .any(|(s, ..)| s.contains(needle))
}

/// Find the location text field's box: the widest bordered quad inside the
/// top toolbar (`y < 40.0`).
fn location_field_bounds(scene: &mut GuestScene) -> Rect {
    let commands = frame(scene);
    commands
        .iter()
        .filter_map(|c| match c {
            Command::Quad(q) if q.border_color.is_some() && q.bounds.y < 40.0 => Some(q.bounds),
            _ => None,
        })
        .max_by(|a, b| a.width.total_cmp(&b.width))
        .expect("location field quad in toolbar")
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

fn key(scene: &mut GuestScene, name: &str, control: bool) {
    scene.key(KeyEvent {
        down: true,
        key: name.to_owned(),
        code: name.to_owned(),
        modifiers: Modifiers {
            control,
            ..Modifiers::default()
        },
        repeat: false,
        text: None,
    });
    settle(scene);
    frame(scene);
}

fn type_in(scene: &mut GuestScene, text: &str) {
    for ch in text.chars() {
        scene.key(KeyEvent {
            down: true,
            key: ch.to_string(),
            code: String::new(),
            modifiers: Modifiers::default(),
            repeat: false,
            text: Some(ch.to_string()),
        });
        settle(scene);
    }
    frame(scene);
}

/// Replace the location bar's text with `target` and press Enter.
fn navigate_via_location_bar(scene: &mut GuestScene, target: &str) {
    let field = location_field_bounds(scene);
    click(scene, field.x + 20.0, field.y + field.height / 2.0);
    key(scene, "a", true);
    type_in(scene, target);
    key(scene, "Enter", false);
}

#[test]
fn chrome_frames_initial_app_and_shows_location() {
    let button = out_wasm("button.wasm");
    let eng = engine(false).expect("engine");
    let mut browser =
        GuestScene::load_browser_default(&eng, Some(&button)).expect("load browser chrome");

    let texts = drawn_texts(&mut browser);
    // Toolbar controls sit near the top of the window.
    let (_, back_y) = texts
        .iter()
        .find(|(s, ..)| s == "←")
        .map(|(_, x, y)| (*x, *y))
        .expect("back button in toolbar");
    assert!(back_y < 50.0, "toolbar should sit at top, got y={back_y}");
    assert!(texts.iter().any(|(s, ..)| s == "→"), "forward button");
    assert!(texts.iter().any(|(s, ..)| s == "↻"), "reload button");

    let expected_loc = button.display().to_string();
    let (_, loc_y) = texts
        .iter()
        .find(|(s, ..)| s == &expected_loc)
        .map(|(_, x, y)| (*x, *y))
        .expect("location bar shows current root component path");
    assert!(loc_y < 50.0, "location bar sits in toolbar, got y={loc_y}");

    // Framed button.wasm renders below the toolbar.
    let (_, add_y) = texts
        .iter()
        .find(|(s, ..)| s == "Add one")
        .map(|(_, x, y)| (*x, *y))
        .expect("framed app renders its button");
    assert!(
        add_y > 60.0,
        "framed app should render below toolbar, got y={add_y}"
    );
    assert!(
        texts.iter().any(|(s, ..)| s == "0"),
        "framed app renders its initial count"
    );
}

#[test]
fn clicking_inside_framed_app_works_without_disturbing_chrome() {
    let button = out_wasm("button.wasm");
    let eng = engine(false).expect("engine");
    let mut browser =
        GuestScene::load_browser_default(&eng, Some(&button)).expect("load browser chrome");

    let (add_x, add_y) = find_text(&mut browser, "Add one").expect("Add one button");
    click(&mut browser, add_x + 10.0, add_y + 8.0);
    assert!(
        find_text(&mut browser, "1").is_some(),
        "first click increments framed app counter"
    );
    click(&mut browser, add_x + 10.0, add_y + 8.0);
    assert!(
        find_text(&mut browser, "2").is_some(),
        "second click increments framed app counter"
    );

    // Location bar still displays the active component path.
    assert!(
        find_text(&mut browser, &button.display().to_string()).is_some(),
        "chrome location bar remains intact"
    );
}

#[test]
fn location_bar_navigates_and_history_back_forward_reload_work() {
    let button = out_wasm("button.wasm");
    let _cards = out_wasm("cards.wasm");
    let eng = engine(false).expect("engine");
    let mut browser =
        GuestScene::load_browser_default(&eng, Some(&button)).expect("load browser chrome");

    // Increment button counter to confirm teardown/fresh reload later.
    let (add_x, add_y) = find_text(&mut browser, "Add one").expect("Add one");
    click(&mut browser, add_x + 10.0, add_y + 8.0);
    assert!(find_text(&mut browser, "1").is_some());

    // Navigate to a sibling component by relative filename in the location bar.
    navigate_via_location_bar(&mut browser, "cards.wasm");
    assert!(
        find_text(&mut browser, "First card").is_some(),
        "navigated app renders in viewport"
    );
    assert!(
        find_text(&mut browser, "Add one").is_none(),
        "previous app was torn down"
    );
    assert!(
        has_text_containing(&mut browser, "cards.wasm"),
        "location bar updated to cards.wasm"
    );

    // Back returns to button.wasm (freshly mounted at count 0).
    let (back_x, back_y) = find_text(&mut browser, "←").expect("Back button");
    click(&mut browser, back_x + 4.0, back_y + 6.0);
    assert!(
        find_text(&mut browser, "Add one").is_some(),
        "Back navigated back to button.wasm"
    );
    assert!(
        find_text(&mut browser, "0").is_some(),
        "button.wasm started fresh at 0"
    );
    assert!(find_text(&mut browser, "First card").is_none());

    // Forward returns to cards.wasm.
    let (fwd_x, fwd_y) = find_text(&mut browser, "→").expect("Forward button");
    click(&mut browser, fwd_x + 4.0, fwd_y + 6.0);
    assert!(
        find_text(&mut browser, "First card").is_some(),
        "Forward navigated forward to cards.wasm"
    );

    // Back to button.wasm, increment to 1, then Reload resets to 0.
    click(&mut browser, back_x + 4.0, back_y + 6.0);
    let (add_x, add_y) = find_text(&mut browser, "Add one").expect("Add one");
    click(&mut browser, add_x + 10.0, add_y + 8.0);
    assert!(find_text(&mut browser, "1").is_some());

    let (reload_x, reload_y) = find_text(&mut browser, "↻").expect("Reload button");
    click(&mut browser, reload_x + 4.0, reload_y + 6.0);
    assert!(
        find_text(&mut browser, "0").is_some(),
        "Reload mounted a fresh instance"
    );
}

#[test]
fn invalid_location_shows_error_and_preserves_current_app() {
    let button = out_wasm("button.wasm");
    let _styles = out_wasm("styles.wasm");
    let eng = engine(false).expect("engine");
    let mut browser =
        GuestScene::load_browser_default(&eng, Some(&button)).expect("load browser chrome");

    navigate_via_location_bar(&mut browser, "does-not-exist.wasm");
    assert!(
        has_text_containing(&mut browser, "Component not found"),
        "chrome displays error banner for missing component"
    );
    assert!(
        find_text(&mut browser, "Add one").is_some(),
        "current app stays alive after failed navigation"
    );

    // Navigating to a valid component clears the error banner.
    navigate_via_location_bar(&mut browser, "styles.wasm");
    assert!(
        !has_text_containing(&mut browser, "Component not found"),
        "error banner clears on successful navigation"
    );
    // `styles.wasm` flips its label from "Narrow" to "Wide" asynchronously via
    // `watch-condition` once the 800px viewport layout runs.
    let deadline = Instant::now() + Duration::from_secs(5);
    while find_text(&mut browser, "Wide").is_none() {
        assert!(
            Instant::now() < deadline,
            "styles.wasm never updated to Wide inside 800px viewport"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn empty_browser_chrome_opens_and_navigates_on_submit() {
    let button = out_wasm("button.wasm");
    let eng = engine(false).expect("engine");
    let mut browser =
        GuestScene::load_browser_default(&eng, None).expect("load empty browser chrome");

    assert!(
        find_text(&mut browser, "Path to .wasm component").is_some(),
        "empty location field shows placeholder"
    );

    navigate_via_location_bar(&mut browser, &button.display().to_string());
    assert!(
        find_text(&mut browser, "Add one").is_some(),
        "submitting path loads app into empty browser"
    );
}

#[test]
fn untrusted_app_loader_rejects_browser_capability() {
    let chrome = out_wasm("chrome.wasm");
    let eng = engine(false).expect("engine");
    let err = GuestScene::load(&eng, &chrome)
        .err()
        .expect("GuestScene::load must not grant zenafx:host/browser");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("zenafx:host/browser") || msg.contains("instantiate"),
        "unexpected error: {msg}"
    );
}
