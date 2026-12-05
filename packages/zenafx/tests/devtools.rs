//! Integration tests for DevTools host inspection (`zenafx:host/devtools`),
//! measurement mode guides, logical style rule/origin inspection, and cropped
//! PNG screenshot capture (`capture-screenshot`).

use std::path::PathBuf;
use std::time::Instant;

use zenafx::driver::{DEFAULT_SETTLE_TIMEOUT, DriverAction, DriverSession, decode_rgba_png};
use zenafx::loader::devtools::{DevToolsDockMode, DevToolsHost};
use zenafx::loader::{Capabilities, engine};

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out")
}

fn wasm_path(name: &str) -> PathBuf {
    let wasm = out_dir().join(format!("{name}.wasm"));
    assert!(
        wasm.exists(),
        "{} is missing; build examples with `./target/release/zena run ./packages/zenafx:build:examples`",
        wasm.display()
    );
    wasm
}

#[test]
fn devtools_controller_inspects_styles_origins_timings_and_cropped_png() {
    let eng = engine(false).expect("engine");
    let mut session = DriverSession::load(
        &eng,
        &wasm_path("styles"),
        None,
        Capabilities::default(),
        900,
        640,
        1.0,
    )
    .expect("load styles.wasm");
    let ctrl = session.devtools_controller();
    // Wait until styles.wasm's layout-driven watchCondition (`Narrow` -> `Wide`)
    // settles before snapshotting node bounds.
    let settle_deadline = Instant::now() + DEFAULT_SETTLE_TIMEOUT;
    let snap = loop {
        session.settle(DEFAULT_SETTLE_TIMEOUT).expect("settle");
        session.frame();
        let candidate = ctrl.inspect_tree();
        if candidate
            .nodes
            .iter()
            .any(|n| n.text.as_deref() == Some("Wide"))
            || Instant::now() >= settle_deadline
        {
            break candidate;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert_eq!((snap.width, snap.height), (900, 640));
    assert!(!snap.nodes.is_empty());
    assert!(snap.stats.total_nodes > 0);
    assert!(snap.stats.visible_nodes > 0);

    // Find a styled node that carries matched stylesheet rules and resolved properties.
    let styled_detail = snap
        .nodes
        .iter()
        .find_map(|n| {
            let detail = ctrl.inspect_node(n.id)?;
            (!detail.matched_rules.is_empty() && !detail.resolved_properties.is_empty())
                .then_some(detail)
        })
        .expect("at least one node with matched stylesheet rules and resolved properties");
    assert!(styled_detail.node.logical_id.is_some());
    assert!(
        styled_detail
            .resolved_properties
            .iter()
            .any(|p| p.property == "color-scheme" || p.origin.starts_with("stylesheet:")),
        "expected platform default or stylesheet origin in resolved properties: {:?}",
        styled_detail.resolved_properties
    );
    assert!(
        !styled_detail.active_flags.is_empty(),
        "expected active flags on styled node"
    );

    // Pick a placed non-root node contained within the viewport and capture cropped PNG vs full PNG.
    let target = snap
        .nodes
        .iter()
        .find(|n| {
            n.parent.is_some()
                && n.bounds.is_some_and(|b| {
                    b.width >= 20.0
                        && b.height >= 16.0
                        && b.width < 800.0
                        && b.x >= 0.0
                        && b.y >= 0.0
                        && b.x + b.width <= snap.width as f32
                        && b.y + b.height <= snap.height as f32
                })
        })
        .expect("placed non-root target node");
    let bounds = target.bounds.expect("bounds");

    let tmp = std::env::temp_dir();
    let full_path = tmp.join("zenafx_devtools_full.png");
    let crop_path = tmp.join("zenafx_devtools_crop.png");

    let saved_full = ctrl
        .capture_screenshot(None, Some(full_path.to_str().unwrap()))
        .expect("capture full screenshot");
    let full_bytes = std::fs::read(&saved_full).expect("read full png");
    let (fw, fh, _) = decode_rgba_png(&full_bytes).expect("decode full png");
    assert_eq!((fw, fh), (900, 640));

    let saved_crop = ctrl
        .capture_screenshot(Some(target.id), Some(crop_path.to_str().unwrap()))
        .expect("capture node crop screenshot");
    let crop_bytes = std::fs::read(&saved_crop).expect("read crop png");
    let (cw, ch, _) = decode_rgba_png(&crop_bytes).expect("decode crop png");
    assert!(
        (cw as f32 - bounds.width).abs() <= 2.0 && (ch as f32 - bounds.height).abs() <= 2.0,
        "cropped dimensions {cw}x{ch} should match node bounds {}x{}",
        bounds.width,
        bounds.height
    );

    let _ = std::fs::remove_file(&full_path);
    let _ = std::fs::remove_file(&crop_path);

    // Dock mode switching roundtrip
    assert_eq!(ctrl.get_dock_mode(), DevToolsDockMode::Right);
    ctrl.set_dock_mode(DevToolsDockMode::Bottom);
    assert_eq!(ctrl.get_dock_mode(), DevToolsDockMode::Bottom);
    ctrl.set_dock_mode(DevToolsDockMode::Window);
    assert_eq!(ctrl.get_dock_mode(), DevToolsDockMode::Window);
}

#[test]
fn devtools_measurement_mode_highlights_two_cards_with_distance_guides() {
    let eng = engine(false).expect("engine");
    let mut session = DriverSession::load(
        &eng,
        &wasm_path("widgets"),
        None,
        Capabilities::default(),
        800,
        600,
        1.0,
    )
    .expect("load widgets.wasm");
    session.settle(DEFAULT_SETTLE_TIMEOUT).expect("settle");
    let base_perf = session.frame();

    let tree = session.inspect_tree();
    let cards: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| {
            n.parent.is_some()
                && n.bounds
                    .is_some_and(|b| b.width > 120.0 && b.height > 80.0 && b.width < 700.0)
        })
        .collect();
    assert!(cards.len() >= 2, "expected at least 2 cards in widgets.wasm");
    let first = cards[0].bounds.expect("card 0 bounds");
    let second = cards[1].bounds.expect("card 1 bounds");

    let ctrl = session.devtools_controller();
    ctrl.set_inspect_mode(true, true);
    let picked = ctrl.pick_node(first.x + first.width / 2.0, first.y + first.height / 2.0);
    assert!(picked.is_some());
    ctrl.hover_node(Some(cards[1].id));
    assert_eq!(ctrl.selected_node(), picked);
    assert_eq!(ctrl.hovered_node(), Some(cards[1].id));

    let measured_perf = session.frame();
    assert!(
        measured_perf.quads > base_perf.quads,
        "measurement mode should emit box-model and guide quads ({} vs {})",
        measured_perf.quads,
        base_perf.quads
    );
    assert!(
        measured_perf.glyph_runs > base_perf.glyph_runs,
        "measurement mode should emit pixel/badge labels ({} vs {})",
        measured_perf.glyph_runs,
        base_perf.glyph_runs
    );

    // Also verify scripted DriverAction::InspectMeasure cleanly renders into a temp PNG.
    let tmp_png = std::env::temp_dir().join("zenafx_measure_action.png");
    session
        .run_actions(&[
            DriverAction::InspectMeasure {
                selected_x: first.x + 10.0,
                selected_y: first.y + 10.0,
                hovered_x: second.x + 10.0,
                hovered_y: second.y + 10.0,
            },
            DriverAction::Screenshot {
                path: tmp_png.to_string_lossy().into_owned(),
            },
        ])
        .expect("run InspectMeasure + Screenshot");
    let bytes = std::fs::read(&tmp_png).expect("read measure png");
    let (w, h, _) = decode_rgba_png(&bytes).expect("decode measure png");
    assert_eq!((w, h), (800, 600));
    let _ = std::fs::remove_file(&tmp_png);
}

#[test]
fn devtools_hidpi_scale2_screenshot_and_measure_overlay() {
    let eng = engine(false).expect("engine");
    let mut session = DriverSession::load(
        &eng,
        &wasm_path("widgets"),
        None,
        Capabilities::default(),
        800,
        600,
        2.0,
    )
    .expect("load widgets.wasm at 2x");
    session.settle(DEFAULT_SETTLE_TIMEOUT).expect("settle");
    session.frame();

    let tree = session.inspect_tree();
    let cards: Vec<_> = tree
        .nodes
        .iter()
        .filter(|n| {
            n.parent.is_some()
                && n.bounds
                    .is_some_and(|b| b.width > 120.0 && b.height > 80.0 && b.width < 700.0)
        })
        .collect();
    assert!(cards.len() >= 2, "expected at least 2 cards in widgets.wasm");
    let first = cards[0].bounds.expect("card 0 bounds");
    let second = cards[1].bounds.expect("card 1 bounds");

    let tmp = std::env::temp_dir();
    let measure_path = tmp.join("zenafx_devtools_measure_2x.png");
    let full_path = tmp.join("zenafx_devtools_full_2x.png");
    let crop_path = tmp.join("zenafx_devtools_crop_2x.png");

    session
        .run_actions(&[
            DriverAction::InspectMeasure {
                selected_x: first.x + 10.0,
                selected_y: first.y + 10.0,
                hovered_x: second.x + 10.0,
                hovered_y: second.y + 10.0,
            },
            DriverAction::Screenshot {
                path: measure_path.to_string_lossy().into_owned(),
            },
        ])
        .expect("run 2x InspectMeasure + Screenshot");
    let measure_bytes = std::fs::read(&measure_path).expect("read 2x measure png");
    let (mw, mh, _) = decode_rgba_png(&measure_bytes).expect("decode 2x measure png");
    assert_eq!((mw, mh), (1600, 1200));

    let ctrl = session.devtools_controller();
    let saved_full = ctrl
        .capture_screenshot(None, Some(full_path.to_str().unwrap()))
        .expect("capture 2x full screenshot");
    let full_bytes = std::fs::read(&saved_full).expect("read 2x full png");
    let (fw, fh, full_rgba) = decode_rgba_png(&full_bytes).expect("decode 2x full png");
    assert_eq!((fw, fh), (1600, 1200));
    // Verify 2x content fills past the bottom/right logical half of the physical buffer.
    let top_left = &full_rgba[0..4];
    let has_lower_right_content = (700..1150).any(|py| {
        (900..1550).any(|px| {
            let idx = (py * fw as usize + px) * 4;
            &full_rgba[idx..idx + 4] != top_left
        })
    });
    assert!(
        has_lower_right_content,
        "2x full capture_screenshot should render content past physical midpoint"
    );

    let saved_crop = ctrl
        .capture_screenshot(Some(cards[0].id), Some(crop_path.to_str().unwrap()))
        .expect("capture 2x node crop");
    let crop_bytes = std::fs::read(&saved_crop).expect("read 2x crop png");
    let (cw, ch, _) = decode_rgba_png(&crop_bytes).expect("decode 2x crop png");
    assert!(
        (cw as f32 - first.width * 2.0).abs() <= 4.0
            && (ch as f32 - first.height * 2.0).abs() <= 4.0,
        "2x cropped dimensions {cw}x{ch} should match ~{}x{}",
        first.width * 2.0,
        first.height * 2.0
    );

    let _ = std::fs::remove_file(&measure_path);
    let _ = std::fs::remove_file(&full_path);
    let _ = std::fs::remove_file(&crop_path);
}
