//! End-to-end tests for fail-closed, host-allowlisted `wasi:http/client@0.3.0`
//! in top-level ZenaFX apps and zero-HTTP sandboxing for embedded micro-apps.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use zena_runtime::DirMapping;
use zenafx::loader::{Capabilities, GuestScene, engine};
use zenafx::ui::types::{Command, FrameEvent};

const WIDTH: u32 = 800;
const HEIGHT: u32 = 600;

struct CompiledFixtures {
    _tmp_dir: PathBuf,
    http_app_wasm: PathBuf,
    embed_parent_wasm: PathBuf,
}

const HTTP_APP_WIT: &str = r#"package test:http-app@0.1.0;

world app {
  import zenafx:host/scene@0.1.0;
  import zenafx:host/style@0.1.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:clocks/system-clock@0.3.0;
  import wasi:cli/environment@0.3.0;
  import wasi:http/types@0.3.0;
  import wasi:http/client@0.3.0;
  import zena:host/stack-trace@1.0.0;

  export zenafx:host/app@0.1.0;
}
"#;

const HTTP_APP_ZENA: &str = r#"import {
  ui,
  View,
  Box,
  Text,
  TemplateInstance,
  Style,
  full,
  runApp,
} from 'zenafx-ui';
import {Future} from 'zena:async';
import {getArguments} from 'zena:cli';
import {fetch} from 'zena:fetch';
import {signal} from 'zena:signals';

class HttpAppView extends View {
  @signal var #status: String = 'loading';

  new() : super() {
    this.#runFetch();
  }

  async #runFetch(): Future<void> {
    let args = getArguments();
    let url = if (args.length > 1) args[1] else 'http://127.0.0.1:1/unset';
    try {
      let res = await fetch(url);
      let status = res.status;
      let body = await res.text();
      this.#status = `OK:${status}:${body}`;
    } catch (e) {
      this.#status = `ERR:${e.message}`;
    }
  }

  build(): TemplateInstance {
    return @ui Box {
      style: Style { width: full, height: full },
      Text($(this.#status)) { style: Style { fontSize: 16.0 } }
    };
  }
}

export async function main(): Future<void> {
  runApp(new HttpAppView());
}
"#;

const EMBED_PARENT_WIT: &str = r#"package test:embed-http-parent@0.1.0;

world app {
  import zenafx:host/scene@0.1.0;
  import zenafx:host/style@0.1.0;
  import zenafx:host/embed@0.1.0;
  import wasi:clocks/monotonic-clock@0.3.0;
  import wasi:clocks/system-clock@0.3.0;
  import wasi:cli/environment@0.3.0;
  import wasi:filesystem/preopens@0.3.0;
  import wasi:filesystem/types@0.3.0;
  import wasi:http/types@0.3.0;
  import wasi:http/client@0.3.0;
  import zena:host/stack-trace@1.0.0;

  export zenafx:host/app@0.1.0;
}
"#;

const EMBED_PARENT_ZENA: &str = r#"import {
  ui,
  View,
  Box,
  Text,
  TemplateInstance,
  Style,
  full,
  runApp,
} from 'zenafx-ui';
import {Future} from 'zena:async';
import {some} from 'zena:core';
import {getArguments} from 'zena:cli';
import {readFileBytes} from 'zena:fs';
import {signal} from 'zena:signals';
import {MountOptions, ExitKind, mountBytes} from 'zenafx:host/embed';
import {createNode} from 'zenafx:host/scene';

class EmbedParentView extends View {
  @signal var #status: String = 'mounting';

  new() : super() {
    this.#mountChild();
  }

  async #mountChild(): Future<void> {
    let args = getArguments();
    let childPath = if (args.length > 1) args[1] else '/fixtures/http_app.wasm';
    try {
      let bytes = await readFileBytes(childPath);
      let viewport = createNode();
      let opts = new MountOptions(new FixedArray<u8>(0, 0 as u8), some('http-child'));
      match (mountBytes(viewport, bytes, opts)) {
        case (true, let app): {
          let exit = await app.wait();
          let kind = match (exit.kind) {
            case ExitKind.Finished: 'finished'
            case ExitKind.Closed: 'closed'
            case ExitKind.Trapped: 'trapped'
          };
          this.#status = `CHILD_EXIT:${kind}:${exit.message}`;
        }
        case (false, let err): {
          this.#status = `MOUNT_ERR:${err}`;
        }
      }
    } catch (e) {
      this.#status = `PARENT_ERR:${e.message}`;
    }
  }

  build(): TemplateInstance {
    return @ui Box {
      style: Style { width: full, height: full },
      Text($(this.#status)) { style: Style { fontSize: 16.0 } }
    };
  }
}

export async function main(): Future<void> {
  runApp(new EmbedParentView());
}
"#;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("repo root")
        .to_path_buf()
}

fn fixtures() -> &'static CompiledFixtures {
    static FIXTURES: OnceLock<CompiledFixtures> = OnceLock::new();
    FIXTURES.get_or_init(|| {
        let root = repo_root();
        let zena_bin = root.join("target/release/zena");
        assert!(
            zena_bin.exists(),
            "{} is missing; build the zena CLI first",
            zena_bin.display()
        );
        let tmp_dir = std::env::temp_dir().join(format!("zenafx-http-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp_dir).expect("create tmp dir");

        let http_wit = tmp_dir.join("http_app.wit");
        let http_src = tmp_dir.join("http_app.zena");
        let http_wasm = tmp_dir.join("http_app.wasm");
        std::fs::write(&http_wit, HTTP_APP_WIT).expect("write http wit");
        std::fs::write(&http_src, HTTP_APP_ZENA).expect("write http zena");

        let status = ProcessCommand::new(&zena_bin)
            .current_dir(&root)
            .args([
                "build",
                http_src.to_str().unwrap(),
                "-o",
                http_wasm.to_str().unwrap(),
                "--target",
                "component",
                "--wit",
                http_wit.to_str().unwrap(),
                "--world",
                "app",
            ])
            .status()
            .expect("run zena build for http_app");
        assert!(status.success(), "building http_app.wasm failed");

        let embed_wit = tmp_dir.join("embed_parent.wit");
        let embed_src = tmp_dir.join("embed_parent.zena");
        let embed_wasm = tmp_dir.join("embed_parent.wasm");
        std::fs::write(&embed_wit, EMBED_PARENT_WIT).expect("write embed wit");
        std::fs::write(&embed_src, EMBED_PARENT_ZENA).expect("write embed zena");

        let status = ProcessCommand::new(&zena_bin)
            .current_dir(&root)
            .args([
                "build",
                embed_src.to_str().unwrap(),
                "-o",
                embed_wasm.to_str().unwrap(),
                "--target",
                "component",
                "--wit",
                embed_wit.to_str().unwrap(),
                "--world",
                "app",
            ])
            .status()
            .expect("run zena build for embed_parent");
        assert!(status.success(), "building embed_parent.wasm failed");

        CompiledFixtures {
            _tmp_dir: tmp_dir,
            http_app_wasm: http_wasm,
            embed_parent_wasm: embed_wasm,
        }
    })
}

struct TestHttpServer {
    port: u16,
    hits: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
}

impl TestHttpServer {
    fn start(body: &'static str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback test server");
        listener
            .set_nonblocking(true)
            .expect("set nonblocking listener");
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let hits_bg = Arc::clone(&hits);
        let stop_bg = Arc::clone(&stop);

        std::thread::spawn(move || {
            while !stop_bg.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut buf = [0u8; 2048];
                        let _ = stream.read(&mut buf);
                        hits_bg.fetch_add(1, Ordering::SeqCst);
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(_) => break,
                }
            }
        });

        Self { port, hits, stop }
    }
}

impl Drop for TestHttpServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// The text runs a frame draws. A run that is gone by the time the text is
/// read is left out, as the renderer draws nothing for it: see
/// `drawn_texts` in `native_terminal.rs`.
fn drawn_texts(scene: &mut GuestScene) -> Vec<String> {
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
                    Command::Glyphs(g) => text.get(g.run).map(|run| run.content().to_owned()),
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
        if let Some(found) = texts.iter().find(|s| predicate(s)) {
            return found.clone();
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {desc}; last texts: {texts:?}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn top_level_app_fetches_allowlisted_local_server() {
    let fx = fixtures();
    let server = TestHttpServer::start("hello-allowlisted");
    let eng = engine(false).expect("engine");

    let mut scene = GuestScene::load_with_capabilities(
        &eng,
        &fx.http_app_wasm,
        Capabilities {
            allowed_http_hosts: vec!["127.0.0.1".to_owned()],
            args: vec![
                "http_app".to_owned(),
                format!("http://127.0.0.1:{}/ping", server.port),
            ],
            ..Capabilities::default()
        },
    )
    .expect("load http_app with 127.0.0.1 allowlisted");

    let text = wait_for_text(
        &mut scene,
        |s| s.starts_with("OK:") || s.starts_with("ERR:"),
        "fetch completion",
    );
    assert_eq!(text, "OK:200:hello-allowlisted");
    assert_eq!(server.hits.load(Ordering::SeqCst), 1);
}

#[test]
fn top_level_app_denies_non_allowlisted_host_fail_closed() {
    let fx = fixtures();
    let server = TestHttpServer::start("should-never-be-read");
    let eng = engine(false).expect("engine");

    // 1. Default empty allowlist (fail-closed) still instantiates the app,
    //    but refuses every outgoing request without contacting the server.
    let mut scene_empty = GuestScene::load_with_capabilities(
        &eng,
        &fx.http_app_wasm,
        Capabilities {
            args: vec![
                "http_app".to_owned(),
                format!("http://127.0.0.1:{}/denied", server.port),
            ],
            ..Capabilities::default()
        },
    )
    .expect("load http_app with empty allowlist");

    let text_empty = wait_for_text(
        &mut scene_empty,
        |s| s.starts_with("OK:") || s.starts_with("ERR:"),
        "fail-closed empty allowlist error",
    );
    assert!(
        text_empty.starts_with("ERR:"),
        "expected denied error with empty allowlist, got: {text_empty}"
    );
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);

    // 2. Non-matching allowlist host also denies fail-closed.
    let mut scene_other = GuestScene::load_with_capabilities(
        &eng,
        &fx.http_app_wasm,
        Capabilities {
            allowed_http_hosts: vec!["api.anthropic.com".to_owned()],
            args: vec![
                "http_app".to_owned(),
                format!("http://127.0.0.1:{}/denied", server.port),
            ],
            ..Capabilities::default()
        },
    )
    .expect("load http_app with non-matching allowlist");

    let text_other = wait_for_text(
        &mut scene_other,
        |s| s.starts_with("OK:") || s.starts_with("ERR:"),
        "fail-closed non-matching host error",
    );
    assert!(
        text_other.starts_with("ERR:"),
        "expected denied error for non-allowlisted host, got: {text_other}"
    );
    assert_eq!(server.hits.load(Ordering::SeqCst), 0);
}

#[test]
fn embedded_microapp_cannot_import_wasi_http_even_when_parent_has_allowlist() {
    let fx = fixtures();
    let eng = engine(false).expect("engine");
    let fixtures_dir = fx.http_app_wasm.parent().unwrap().display().to_string();

    let mut scene = GuestScene::load_with_capabilities(
        &eng,
        &fx.embed_parent_wasm,
        Capabilities {
            allowed_http_hosts: vec!["127.0.0.1".to_owned()],
            dirs: vec![DirMapping {
                host: fixtures_dir,
                guest: "/fixtures".to_owned(),
            }],
            args: vec![
                "embed_parent".to_owned(),
                "/fixtures/http_app.wasm".to_owned(),
            ],
            ..Capabilities::default()
        },
    )
    .expect("load embed_parent");

    let text = wait_for_text(
        &mut scene,
        |s| s.starts_with("CHILD_EXIT:") || s.starts_with("MOUNT_ERR:") || s.starts_with("PARENT_ERR:"),
        "embedded child instantiation failure",
    );
    assert!(
        text.starts_with("CHILD_EXIT:trapped:")
            && (text.contains("wasi:http") || text.contains("matching implementation was not found")),
        "embedded micro-app must fail instantiation when importing wasi:http, got: {text}"
    );
}
