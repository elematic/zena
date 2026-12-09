//! Integration tests for Phase 0 driver, screenshot, perf telemetry, and
//! DevTools inspection infrastructure (`DriverSession`, `zfx screenshot`,
//! `zfx driver`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Command as ProcessCommand, Stdio};

use zenafx::driver::{
    DEFAULT_SETTLE_TIMEOUT, DriverAction, DriverSession, decode_rgba_png, format_perf_line,
};
use zenafx::loader::{Capabilities, engine};

fn out_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("out")
}

fn zfx_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("target/release/zfx")
}

fn button_wasm() -> PathBuf {
    let wasm = out_dir().join("button.wasm");
    assert!(
        wasm.exists(),
        "{} is missing; build it with `./target/release/zena build ./packages/zenafx:build:button`",
        wasm.display()
    );
    wasm
}

#[test]
fn driver_session_clicks_inspects_highlights_and_renders_png() {
    let eng = engine(false).expect("engine");
    let mut session = DriverSession::load(
        &eng,
        &button_wasm(),
        None,
        Capabilities::default(),
        640,
        400,
        1.0,
    )
    .expect("load button.wasm");

    let perf = session.settle(DEFAULT_SETTLE_TIMEOUT).expect("settle");
    assert!(perf.total_nodes > 0);
    assert!(perf.visible_nodes > 0);
    assert!(perf.quads >= 2);
    assert!(perf.glyph_runs >= 1);
    assert!(format_perf_line(&perf).contains("[zfx perf]"));

    let before_snap = session.scene_snapshot();
    assert!(before_snap.contains("\"0\""), "expected initial count 0 in:\n{before_snap}");

    // Click the button by text query
    let matches = session.query_by_text("Add", false);
    let btn = matches.first().expect("expected Add button node");
    let bounds = btn.bounds.expect("placed bounds");
    session
        .click(bounds.x + bounds.width / 2.0, bounds.y + bounds.height / 2.0)
        .expect("click");

    let after_snap = session.scene_snapshot();
    assert!(after_snap.contains("\"1\""), "expected count 1 after click in:\n{after_snap}");

    // DevTools console inspection report & box-model highlight overlay
    let report = session
        .format_inspect_at(bounds.x + bounds.width / 2.0, bounds.y + bounds.height / 2.0)
        .expect("inspect report");
    assert!(report.contains("ZenaFX Inspector:"));
    assert!(report.contains("bounds:"));
    assert!(report.contains("padding:"));

    let base_quads = session.frame().quads;
    assert!(session.set_inspect_highlight(Some(btn.id)));
    let highlighted_quads = session.frame().quads;
    assert!(
        highlighted_quads > base_quads,
        "inspect highlight should add box-model quads ({highlighted_quads} vs {base_quads})"
    );
    assert!(session.set_inspect_highlight(None));
    session.frame();

    // PNG roundtrip
    let png_bytes = session.screenshot_png().expect("encode png");
    let (w, h, rgba) = decode_rgba_png(&png_bytes).expect("decode png");
    assert_eq!((w, h), (640, 400));
    assert_eq!(rgba.len(), 640 * 400 * 4);
}

#[test]
fn driver_session_runs_scripted_actions_and_golden_diff() {
    let eng = engine(false).expect("engine");
    let mut session = DriverSession::load(
        &eng,
        &button_wasm(),
        None,
        Capabilities::default(),
        480,
        320,
        1.0,
    )
    .expect("load button.wasm");
    session.settle(DEFAULT_SETTLE_TIMEOUT).expect("settle");

    let golden = out_dir().join("driver_test_golden.png");
    let updated = session
        .compare_screenshot(&golden, 0.0, true)
        .expect("write golden");
    assert!(updated.matched);

    // Same frame matches golden identically
    let same = session
        .compare_screenshot(&golden, 0.0, false)
        .expect("compare identical");
    assert!(same.matched, "{}", same.message);
    assert_eq!(same.diff_pixels, 0);

    // Click button via scripted action — rendered pixels must now differ
    session
        .run_actions(&[DriverAction::ClickText {
            text: "Add".to_owned(),
            exact: Some(false),
        }])
        .expect("run scripted click");
    session.frame();
    let changed = session
        .compare_screenshot(&golden, 0.0, false)
        .expect("compare changed");
    assert!(!changed.matched, "expected pixel diff after button click");
    assert!(changed.diff_pixels > 0);

    // Clean up test output files in out/
    let _ = std::fs::remove_file(&golden);
    let _ = std::fs::remove_file(out_dir().join("driver_test_golden.actual.png"));
    let _ = std::fs::remove_file(out_dir().join("driver_test_golden.diff.png"));
}

fn http_request(port: u16, method: &str, path: &str, body: Option<&str>) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect driver");
    let body_bytes = body.unwrap_or("").as_bytes();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body_bytes.len()
    );
    stream.write_all(req.as_bytes()).expect("write header");
    stream.write_all(body_bytes).expect("write body");
    stream.flush().expect("flush");

    let mut resp = Vec::new();
    stream.read_to_end(&mut resp).expect("read response");
    let sep = resp
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("http header separator");
    let head = std::str::from_utf8(&resp[..sep]).expect("utf8 head");
    let status: u16 = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    (status, resp[sep + 4..].to_vec())
}

#[test]
fn zfx_driver_http_server_and_screenshot_cli_work() {
    let bin = zfx_bin();
    assert!(bin.exists(), "zfx binary missing at {}", bin.display());
    let wasm = button_wasm();

    // 1. Test `zfx screenshot` CLI subcommand
    let png_path = out_dir().join("cli_screenshot_test.png");
    let tree_path = out_dir().join("cli_tree_test.json");
    let output = ProcessCommand::new(&bin)
        .args([
            "screenshot",
            wasm.to_str().unwrap(),
            "-o",
            png_path.to_str().unwrap(),
            "--width",
            "500",
            "--height",
            "300",
            "--dump-tree",
            tree_path.to_str().unwrap(),
            "--perf",
        ])
        .output()
        .expect("run zfx screenshot");
    assert!(
        output.status.success(),
        "zfx screenshot failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("[zfx perf]"), "expected perf line in stderr: {stderr}");
    let png_bytes = std::fs::read(&png_path).expect("read screenshot png");
    let (w, h, _) = decode_rgba_png(&png_bytes).expect("valid png");
    assert_eq!((w, h), (500, 300));
    let tree_json = std::fs::read_to_string(&tree_path).expect("read tree json");
    assert!(tree_json.contains("\"width\": 500"));
    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_file(&tree_path);

    // 2. Test `zfx driver` HTTP+JSON server
    let mut child = ProcessCommand::new(&bin)
        .args([
            "driver",
            wasm.to_str().unwrap(),
            "--port",
            "0",
            "--width",
            "600",
            "--height",
            "400",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn zfx driver");

    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);
    let mut first_line = String::new();
    reader.read_line(&mut first_line).expect("read port json");
    let parsed: serde_json::Value =
        serde_json::from_str(first_line.trim()).expect("parse port json");
    let port = parsed["port"].as_u64().expect("port number") as u16;

    let (status, _) = http_request(port, "GET", "/health", None);
    assert_eq!(status, 200);

    let (status, q_body) = http_request(port, "POST", "/query", Some(r#"{"text":"Add"}"#));
    assert_eq!(status, 200);
    let q_json: serde_json::Value = serde_json::from_slice(&q_body).expect("query json");
    let node = &q_json["nodes"][0];
    let bx = node["bounds"]["x"].as_f64().unwrap();
    let by = node["bounds"]["y"].as_f64().unwrap();
    let bw = node["bounds"]["width"].as_f64().unwrap();
    let bh = node["bounds"]["height"].as_f64().unwrap();

    let click_body = format!(
        r#"{{"action":"click","x":{},"y":{}}}"#,
        bx + bw / 2.0,
        by + bh / 2.0
    );
    let (status, _) = http_request(port, "POST", "/pointer", Some(&click_body));
    assert_eq!(status, 200);

    let (status, snap) = http_request(port, "GET", "/snapshot/scene", None);
    assert_eq!(status, 200);
    let snap_str = String::from_utf8(snap).expect("utf8 snap");
    assert!(snap_str.contains("\"1\""), "expected count 1 in:\n{snap_str}");

    let (status, png) = http_request(port, "GET", "/screenshot", None);
    assert_eq!(status, 200);
    let (pw, ph, _) = decode_rgba_png(&png).expect("png from /screenshot");
    assert_eq!((pw, ph), (600, 400));

    // Verify new observability endpoints: /perf/history, /perf/reset, /state, /input/batch, settle:false.
    let (status, state_body) = http_request(port, "GET", "/state", None);
    assert_eq!(status, 200);
    let state_json: serde_json::Value = serde_json::from_slice(&state_body).expect("state json");
    assert!(state_json["render_nodes"].as_u64().unwrap_or(0) > 0);
    assert!(state_json["platform_gc_heap_bytes"].as_u64().unwrap_or(0) > 0);
    assert!(state_json["app_gc_heap_bytes"].as_u64().unwrap_or(0) > 0);

    let (status, _) = http_request(port, "POST", "/perf/reset", Some("{}"));
    assert_eq!(status, 200);
    let (status, batch_body) = http_request(
        port,
        "POST",
        "/input/batch",
        Some(r#"{"events":[{"kind":"move","x":10,"y":10},{"kind":"wheel","x":10,"y":10,"dx":0,"dy":10}],"frame":true}"#),
    );
    assert_eq!(status, 200);
    let batch_json: serde_json::Value = serde_json::from_slice(&batch_body).expect("batch json");
    assert_eq!(batch_json["events"].as_u64(), Some(2));
    assert_eq!(batch_json["frames"].as_u64(), Some(1));

    let (status, hist_body) = http_request(port, "GET", "/perf/history", None);
    assert_eq!(status, 200);
    let hist_json: serde_json::Value = serde_json::from_slice(&hist_body).expect("history json");
    assert_eq!(hist_json["summary"]["frame_count"].as_u64(), Some(1));
    assert!(hist_json["frames"][0]["commit_us"].is_u64());
    assert!(hist_json["frames"][0]["pointer_style_us"].is_u64());
    assert!(hist_json["frames"][0]["draw_style_us"].is_u64());

    let (status, _) = http_request(port, "POST", "/shutdown", Some("{}"));
    assert_eq!(status, 200);
    let exit = child.wait().expect("wait driver exit");
    assert!(exit.success());
}

#[test]
fn zfx_screenshot_and_drive_support_wasm_driver_components() {
    let bin = zfx_bin();
    let app = button_wasm();
    let driver = out_dir().join("button_driver_test.wasm");
    assert!(
        driver.exists(),
        "{} is missing; build it with `./target/release/zena build ./packages/zenafx:build:button-driver-test`",
        driver.display()
    );

    // 1. `zfx drive <app.wasm> <driver.wasm>`
    let drive_out = ProcessCommand::new(&bin)
        .args([
            "drive",
            app.to_str().unwrap(),
            driver.to_str().unwrap(),
            "--width",
            "640",
            "--height",
            "400",
            "--perf",
        ])
        .output()
        .expect("run zfx drive");
    assert!(
        drive_out.status.success(),
        "zfx drive failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&drive_out.stdout),
        String::from_utf8_lossy(&drive_out.stderr)
    );
    let drive_stderr = String::from_utf8_lossy(&drive_out.stderr);
    assert!(drive_stderr.contains("[zfx perf]"));

    // 2. `zfx screenshot <app.wasm> --actions <driver.wasm> -o <out.png> --dump-tree <tree.json>`
    let png_path = out_dir().join("wasm_driver_screenshot_test.png");
    let tree_path = out_dir().join("wasm_driver_tree_test.json");
    let shot_out = ProcessCommand::new(&bin)
        .args([
            "screenshot",
            app.to_str().unwrap(),
            "--actions",
            driver.to_str().unwrap(),
            "-o",
            png_path.to_str().unwrap(),
            "--dump-tree",
            tree_path.to_str().unwrap(),
            "--width",
            "640",
            "--height",
            "400",
        ])
        .output()
        .expect("run zfx screenshot --actions driver.wasm");
    assert!(
        shot_out.status.success(),
        "zfx screenshot --actions driver.wasm failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&shot_out.stdout),
        String::from_utf8_lossy(&shot_out.stderr)
    );

    let png_bytes = std::fs::read(&png_path).expect("read png");
    let (w, h, _) = decode_rgba_png(&png_bytes).expect("valid png");
    assert_eq!((w, h), (640, 400));

    let tree_json = std::fs::read_to_string(&tree_path).expect("read tree json");
    assert!(
        tree_json.contains("\"text\": \"2\""),
        "expected Wasm driver component to click button twice before capture:\n{tree_json}"
    );

    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_file(&tree_path);
}
