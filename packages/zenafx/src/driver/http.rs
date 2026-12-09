//! Local HTTP+JSON WebDriver-style control server for `zfx driver`.
//!
//! Binds `127.0.0.1:<port>` (ephemeral when `port == 0`), prints
//! `{"port": <actual>}` on stdout line 1, and serves JSON and PNG endpoints
//! backed by [`DriverSession`].

use std::io::Write as _;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{Context as _, Result};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::{DEFAULT_SETTLE_TIMEOUT, DriverSession};
use crate::ui::events::Modifiers;

/// Run the HTTP+JSON driver server until `POST /shutdown` or process termination.
pub fn serve(session: DriverSession, port: u16) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to build tokio runtime for driver server")?;

    rt.block_on(async move {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .with_context(|| format!("failed to bind 127.0.0.1:{port}"))?;
        let bound_port = listener.local_addr()?.port();
        println!("{{\"port\":{bound_port}}}");
        let _ = std::io::stdout().flush();

        let shared = Arc::new(Mutex::new(session));
        loop {
            let (mut stream, _) = listener.accept().await?;
            let shutdown = handle_connection(&mut stream, &shared).await?;
            if shutdown {
                break;
            }
        }
        Ok(())
    })
}

async fn handle_connection(
    stream: &mut TcpStream,
    shared: &Arc<Mutex<DriverSession>>,
) -> Result<bool> {
    let Some((method, path, body)) = read_http_request(stream).await? else {
        return Ok(false);
    };
    let (status, content_type, resp_body, shutdown) =
        dispatch(&method, &path, &body, shared);
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        resp_body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    stream.write_all(&resp_body).await?;
    stream.flush().await?;
    Ok(shutdown)
}

async fn read_http_request(stream: &mut TcpStream) -> Result<Option<(String, String, Vec<u8>)>> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            break pos;
        }
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > 16 * 1024 * 1024 {
            return Ok(None);
        }
    };

    let header_str = std::str::from_utf8(&buf[..header_end]).unwrap_or("");
    let mut lines = header_str.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_owned();
    let raw_target = parts.next().unwrap_or("/");
    let path = raw_target.split('?').next().unwrap_or("/").to_owned();

    let mut content_length: usize = 0;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_length = v.trim().parse().unwrap_or(0);
        }
    }

    let body_start = header_end + 4;
    while buf.len() < body_start + content_length {
        let n = stream.read(&mut tmp).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body_end = (body_start + content_length).min(buf.len());
    Ok(Some((method, path, buf[body_start..body_end].to_vec())))
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn json_ok<T: serde::Serialize>(value: &T) -> (&'static str, &'static str, Vec<u8>, bool) {
    match serde_json::to_vec(value) {
        Ok(bytes) => ("200 OK", "application/json", bytes, false),
        Err(e) => json_err("500 Internal Server Error", &e.to_string()),
    }
}

fn json_err(status: &'static str, msg: &str) -> (&'static str, &'static str, Vec<u8>, bool) {
    let body = serde_json::to_vec(&serde_json::json!({ "error": msg })).unwrap_or_default();
    (status, "application/json", body, false)
}

fn parse_body<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> std::result::Result<T, String> {
    if body.is_empty() {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|e| format!("invalid JSON body: {e}"))
}

#[derive(Default, serde::Deserialize)]
struct FrameReq {
    width: Option<u32>,
    height: Option<u32>,
    scale: Option<f32>,
}

#[derive(Default, serde::Deserialize)]
struct PointerReq {
    action: String,
    x: f32,
    y: f32,
    x2: Option<f32>,
    y2: Option<f32>,
    steps: Option<u32>,
    button: Option<u8>,
    settle: Option<bool>,
}

#[derive(Default, serde::Deserialize)]
struct WheelReq {
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    settle: Option<bool>,
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum BatchInputEvent {
    Move {
        x: f32,
        y: f32,
    },
    Down {
        x: f32,
        y: f32,
        #[serde(default)]
        button: u8,
    },
    Up {
        x: f32,
        y: f32,
        #[serde(default)]
        button: u8,
    },
    Wheel {
        x: f32,
        y: f32,
        #[serde(default)]
        dx: f32,
        #[serde(default)]
        dy: f32,
    },
    Frame,
}

#[derive(Default, serde::Deserialize)]
struct InputBatchReq {
    events: Vec<BatchInputEvent>,
    /// Whether to run one `frame()` at the end of the batch (default: `true`).
    #[serde(default)]
    frame: Option<bool>,
    /// Whether to run `settle()` instead of a single `frame()` at the end (default: `false`).
    #[serde(default)]
    settle: Option<bool>,
}

#[derive(Default, serde::Deserialize)]
struct KeyReq {
    action: Option<String>,
    key: String,
    code: Option<String>,
    text: Option<String>,
    shift: Option<bool>,
    control: Option<bool>,
    alt: Option<bool>,
    meta: Option<bool>,
}

#[derive(Default, serde::Deserialize)]
struct TypeReq {
    text: String,
}

#[derive(Default, serde::Deserialize)]
struct QueryReq {
    text: Option<String>,
    exact: Option<bool>,
}

#[derive(Default, serde::Deserialize)]
struct InspectReq {
    id: Option<u32>,
    x: Option<f32>,
    y: Option<f32>,
    highlight: Option<bool>,
}

#[derive(Default, serde::Deserialize)]
struct ScreenshotReq {
    path: Option<String>,
    golden: Option<String>,
    max_diff_ratio: Option<f32>,
    update: Option<bool>,
}

fn dispatch(
    method: &str,
    path: &str,
    body: &[u8],
    shared: &Arc<Mutex<DriverSession>>,
) -> (&'static str, &'static str, Vec<u8>, bool) {
    let mut session = shared.lock().unwrap();
    match (method, path) {
        ("GET", "/health") => json_ok(&serde_json::json!({ "ok": true })),
        ("POST", "/shutdown") => {
            let bytes = serde_json::to_vec(&serde_json::json!({ "ok": true })).unwrap_or_default();
            ("200 OK", "application/json", bytes, true)
        }
        ("GET", "/metrics") => json_ok(&session.last_perf()),
        ("GET", "/perf/history") => json_ok(&session.perf_history()),
        ("POST", "/perf/reset") => {
            session.reset_perf_history();
            json_ok(&serde_json::json!({ "ok": true }))
        }
        ("GET", "/state") => json_ok(&session.state_snapshot()),
        ("POST", "/input/batch") => {
            let req: InputBatchReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            let mut frames_run: u32 = 0;
            for ev in &req.events {
                match *ev {
                    BatchInputEvent::Move { x, y } => {
                        session.pointer_move_raw(x, y);
                    }
                    BatchInputEvent::Down { x, y, button } => {
                        session.pointer_down_raw(x, y, button);
                    }
                    BatchInputEvent::Up { x, y, button } => {
                        session.pointer_up_raw(x, y, button);
                    }
                    BatchInputEvent::Wheel { x, y, dx, dy } => {
                        session.wheel_raw(x, y, dx, dy);
                    }
                    BatchInputEvent::Frame => {
                        session.frame();
                        frames_run += 1;
                    }
                }
            }
            let perf = if req.settle.unwrap_or(false) {
                match session.settle(DEFAULT_SETTLE_TIMEOUT) {
                    Ok(p) => {
                        frames_run += 1;
                        p
                    }
                    Err(e) => return json_err("500 Internal Server Error", &e.to_string()),
                }
            } else if req.frame.unwrap_or(true) {
                frames_run += 1;
                session.frame()
            } else {
                session.last_perf()
            };
            json_ok(&serde_json::json!({
                "events": req.events.len(),
                "frames": frames_run,
                "perf": perf,
            }))
        }
        ("GET", "/snapshot/scene") => {
            let snap = session.scene_snapshot();
            ("200 OK", "text/plain; charset=utf-8", snap.into_bytes(), false)
        }
        ("GET", "/inspect") => json_ok(&session.inspect_tree()),
        ("POST", "/inspect") => {
            let req: InspectReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            let node = if let Some(id) = req.id {
                if req.highlight.unwrap_or(false) {
                    session.set_inspect_highlight(Some(id));
                    session.frame();
                }
                session.inspect_node(id)
            } else if let (Some(x), Some(y)) = (req.x, req.y) {
                let found = session.inspect_at(x, y);
                if req.highlight.unwrap_or(false) {
                    session.set_inspect_highlight(found.as_ref().map(|n| n.id));
                    session.frame();
                }
                found
            } else {
                if req.highlight == Some(false) {
                    session.set_inspect_highlight(None);
                    session.frame();
                }
                return json_ok(&session.inspect_tree());
            };
            json_ok(&serde_json::json!({ "node": node }))
        }
        ("POST", "/frame") => {
            let req: FrameReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            if req.width.is_some() || req.height.is_some() || req.scale.is_some() {
                let (cw, ch, _) = session.viewport();
                session.resize(
                    req.width.unwrap_or(cw),
                    req.height.unwrap_or(ch),
                    req.scale,
                );
            }
            let perf = session.frame();
            json_ok(&perf)
        }
        ("POST", "/settle") => match session.settle(DEFAULT_SETTLE_TIMEOUT) {
            Ok(perf) => json_ok(&perf),
            Err(e) => json_err("500 Internal Server Error", &e.to_string()),
        },
        ("POST", "/pointer") => {
            let req: PointerReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            let btn = req.button.unwrap_or(0);
            let do_settle = req.settle.unwrap_or(true);
            if !do_settle {
                match req.action.as_str() {
                    "move" => {
                        session.pointer_move_raw(req.x, req.y);
                        return json_ok(&session.last_perf());
                    }
                    "down" => {
                        session.pointer_down_raw(req.x, req.y, btn);
                        return json_ok(&session.last_perf());
                    }
                    "up" => {
                        session.pointer_up_raw(req.x, req.y, btn);
                        return json_ok(&session.last_perf());
                    }
                    "click" => {
                        session.pointer_move_raw(req.x, req.y);
                        session.pointer_down_raw(req.x, req.y, btn);
                        session.pointer_up_raw(req.x, req.y, btn);
                        return json_ok(&session.last_perf());
                    }
                    "drag" => {
                        let x2 = req.x2.unwrap_or(req.x);
                        let y2 = req.y2.unwrap_or(req.y);
                        let steps = req.steps.unwrap_or(8).max(1);
                        session.pointer_move_raw(req.x, req.y);
                        session.pointer_down_raw(req.x, req.y, btn);
                        for i in 1..=steps {
                            let t = (i as f32) / (steps as f32);
                            session.pointer_move_raw(
                                req.x + (x2 - req.x) * t,
                                req.y + (y2 - req.y) * t,
                            );
                        }
                        session.pointer_up_raw(x2, y2, btn);
                        return json_ok(&session.last_perf());
                    }
                    _ => {}
                }
            }
            let res = match req.action.as_str() {
                "move" => session.pointer_move(req.x, req.y),
                "down" => session.pointer_down(req.x, req.y, btn),
                "up" => session.pointer_up(req.x, req.y, btn),
                "click" => session.click(req.x, req.y),
                "double_click" => session.double_click(req.x, req.y),
                "drag" => session.drag(
                    req.x,
                    req.y,
                    req.x2.unwrap_or(req.x),
                    req.y2.unwrap_or(req.y),
                    req.steps.unwrap_or(8),
                ),
                other => return json_err("400 Bad Request", &format!("unknown pointer action: {other}")),
            };
            match res {
                Ok(perf) => json_ok(&perf),
                Err(e) => json_err("500 Internal Server Error", &e.to_string()),
            }
        }
        ("POST", "/wheel") => {
            let req: WheelReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            if !req.settle.unwrap_or(true) {
                session.wheel_raw(req.x, req.y, req.dx, req.dy);
                return json_ok(&session.last_perf());
            }
            match session.wheel(req.x, req.y, req.dx, req.dy) {
                Ok(perf) => json_ok(&perf),
                Err(e) => json_err("500 Internal Server Error", &e.to_string()),
            }
        }
        ("POST", "/key") => {
            let req: KeyReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            let mods = Modifiers {
                shift: req.shift.unwrap_or(false),
                control: req.control.unwrap_or(false),
                alt: req.alt.unwrap_or(false),
                meta: req.meta.unwrap_or(false),
            };
            let code = req.code.as_deref().unwrap_or("");
            let res = match req.action.as_deref().unwrap_or("press") {
                "down" => session.key_down(&req.key, code, mods, req.text),
                "up" => session.key_up(&req.key, code, mods),
                "press" => session.press_key(&req.key, code, mods),
                other => return json_err("400 Bad Request", &format!("unknown key action: {other}")),
            };
            match res {
                Ok(perf) => json_ok(&perf),
                Err(e) => json_err("500 Internal Server Error", &e.to_string()),
            }
        }
        ("POST", "/type") => {
            let req: TypeReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            match session.type_text(&req.text) {
                Ok(perf) => json_ok(&perf),
                Err(e) => json_err("500 Internal Server Error", &e.to_string()),
            }
        }
        ("POST", "/query") => {
            let req: QueryReq = match parse_body(body) {
                Ok(r) => r,
                Err(e) => return json_err("400 Bad Request", &e),
            };
            let nodes = if let Some(ref text) = req.text {
                session.query_by_text(text, req.exact.unwrap_or(false))
            } else {
                session.inspect_tree().nodes
            };
            json_ok(&serde_json::json!({ "nodes": nodes }))
        }
        ("POST", "/screenshot") | ("GET", "/screenshot") => {
            let req: ScreenshotReq = if method == "POST" {
                match parse_body(body) {
                    Ok(r) => r,
                    Err(e) => return json_err("400 Bad Request", &e),
                }
            } else {
                ScreenshotReq::default()
            };
            session.frame();
            if let Some(ref golden) = req.golden {
                match session.compare_screenshot(
                    Path::new(golden),
                    req.max_diff_ratio.unwrap_or(0.0),
                    req.update.unwrap_or(false),
                ) {
                    Ok(diff) => return json_ok(&diff),
                    Err(e) => return json_err("500 Internal Server Error", &e.to_string()),
                }
            }
            if let Some(ref path) = req.path {
                match session.save_screenshot(Path::new(path)) {
                    Ok(()) => return json_ok(&serde_json::json!({ "path": path })),
                    Err(e) => return json_err("500 Internal Server Error", &e.to_string()),
                }
            }
            match session.screenshot_png() {
                Ok(bytes) => ("200 OK", "image/png", bytes, false),
                Err(e) => json_err("500 Internal Server Error", &e.to_string()),
            }
        }
        _ => json_err("404 Not Found", &format!("unknown endpoint: {method} {path}")),
    }
}
