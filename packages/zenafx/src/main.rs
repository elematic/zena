//! `zenafx` (`zfx`): graphical runtime for Zena WebAssembly components.
//!
//! Hosts the OS window event loop on the main thread via `winit` (required by
//! macOS/AppKit) and executes Wasm components on a Tokio worker thread with
//! full support for WasmGC, exception handling, `wasi:webgpu`, and `wasi-gfx:surface`.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use clap::{Parser, Subcommand};
use frame_buffer_wasmtime::{FrameBufferCtx, FrameBufferCtxView};
use surface_wasmtime::{
    SurfaceCtx, SurfaceCtxView, SurfaceFrameBufferCtx, SurfaceFrameBufferCtxView, SurfaceWebgpuCtx,
    SurfaceWebgpuCtxView, winit::WasiWinitEventLoopProxy,
};
use wasi_webgpu_wasmtime::reexports::{wgpu_core, wgpu_types};
use wasi_webgpu_wasmtime::{WasiWebGpuCtx, WasiWebGpuCtxView, WasiWebGpuOptions};
use wasmtime::{
    Config, Engine, Store,
    component::{Component, Linker},
};
use wasmtime_wasi::{FsPerms, ResourceTable, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

#[derive(Subcommand, Debug)]
enum Command {
    /// Render a ZenaFX component headlessly to a PNG screenshot.
    Screenshot {
        /// The ZenaFX .wasm application component to render.
        app: String,

        /// Output PNG path.
        #[arg(short = 'o', long = "output", value_name = "PNG")]
        output: String,

        /// Viewport width in logical pixels (DIPs).
        #[arg(long, default_value_t = 1280)]
        width: u32,

        /// Viewport height in logical pixels (DIPs).
        #[arg(long, default_value_t = 800)]
        height: u32,

        /// Display scale factor.
        #[arg(long, default_value_t = 1.0)]
        scale: f32,

        /// Optional actions script to run before capture: either a JSON file of
        /// `DriverAction` steps or a `.wasm` component speaking `zenafx:host/driver`.
        #[arg(long, value_name = "JSON|WASM")]
        actions: Option<String>,

        /// Optional render node ID to crop the screenshot to.
        #[arg(long = "node-id", value_name = "ID")]
        node_id: Option<u32>,

        /// Optional path to write the inspected render-tree JSON.
        #[arg(long = "dump-tree", value_name = "JSON")]
        dump_tree: Option<String>,

        /// Frame the component inside the browser chrome toolbar.
        #[arg(long = "with-chrome")]
        with_chrome: bool,

        /// Override the browser chrome component (.wasm) used with `--with-chrome`.
        #[arg(long, value_name = "FILE")]
        chrome: Option<String>,

        /// Override the bundled ZenaFX platform component (.wasm).
        #[arg(long, value_name = "FILE")]
        platform: Option<String>,

        /// Directory of .ttf/.otf fonts to register for deterministic rendering.
        #[arg(long = "font-dir", value_name = "DIR")]
        font_dir: Option<String>,

        /// Print per-frame render performance timings to stderr.
        #[arg(long)]
        perf: bool,

        /// Write structured per-frame performance history JSON (`{summary, frames}`) to this file.
        #[arg(long = "perf-json", value_name = "JSON")]
        perf_json: Option<String>,

        /// Allow child .wasm execution via zena:wasm.
        #[arg(long = "allow-wasm", alias = "allow-spawn")]
        allow_wasm: bool,

        /// Directory to pre-open for the component, as HOST or HOST::GUEST.
        #[arg(long = "dir", value_name = "HOST[::GUEST]")]
        dirs: Vec<String>,

        /// Allowlisted host (`host` or `host:port`) for top-level `wasi:http/client` requests (repeatable).
        #[arg(long = "allow-http-host", value_name = "HOST")]
        allow_http_hosts: Vec<String>,

        /// Extra arguments passed to the application component.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Start a local HTTP+JSON WebDriver-style control server for a ZenaFX component.
    Driver {
        /// The ZenaFX .wasm application component to drive.
        app: String,

        /// TCP port on 127.0.0.1 (0 picks an ephemeral port and prints `{"port":N}`).
        #[arg(long, default_value_t = 0)]
        port: u16,

        /// Initial viewport width in logical pixels (DIPs).
        #[arg(long, default_value_t = 1280)]
        width: u32,

        /// Initial viewport height in logical pixels (DIPs).
        #[arg(long, default_value_t = 800)]
        height: u32,

        /// Initial display scale factor.
        #[arg(long, default_value_t = 1.0)]
        scale: f32,

        /// Frame the component inside the browser chrome toolbar.
        #[arg(long = "with-chrome")]
        with_chrome: bool,

        /// Override the browser chrome component (.wasm) used with `--with-chrome`.
        #[arg(long, value_name = "FILE")]
        chrome: Option<String>,

        /// Override the bundled ZenaFX platform component (.wasm).
        #[arg(long, value_name = "FILE")]
        platform: Option<String>,

        /// Directory of .ttf/.otf fonts to register for deterministic rendering.
        #[arg(long = "font-dir", value_name = "DIR")]
        font_dir: Option<String>,

        /// Allow child .wasm execution via zena:wasm.
        #[arg(long = "allow-wasm", alias = "allow-spawn")]
        allow_wasm: bool,

        /// Directory to pre-open for the component, as HOST or HOST::GUEST.
        #[arg(long = "dir", value_name = "HOST[::GUEST]")]
        dirs: Vec<String>,

        /// Allowlisted host (`host` or `host:port`) for top-level `wasi:http/client` requests (repeatable).
        #[arg(long = "allow-http-host", value_name = "HOST")]
        allow_http_hosts: Vec<String>,

        /// Extra arguments passed to the application component.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },

    /// Drive a compiled ZenaFX application component with a separate `.wasm`
    /// driver component speaking `zenafx:host/driver@0.1.0`.
    Drive {
        /// The target ZenaFX .wasm application component to drive.
        app: String,

        /// The .wasm driver component speaking `zenafx:host/driver@0.1.0`.
        driver: String,

        /// Initial viewport width in logical pixels (DIPs).
        #[arg(long, default_value_t = 1280)]
        width: u32,

        /// Initial viewport height in logical pixels (DIPs).
        #[arg(long, default_value_t = 800)]
        height: u32,

        /// Initial display scale factor.
        #[arg(long, default_value_t = 1.0)]
        scale: f32,

        /// Frame the component inside the browser chrome toolbar.
        #[arg(long = "with-chrome")]
        with_chrome: bool,

        /// Override the browser chrome component (.wasm) used with `--with-chrome`.
        #[arg(long, value_name = "FILE")]
        chrome: Option<String>,

        /// Override the bundled ZenaFX platform component (.wasm).
        #[arg(long, value_name = "FILE")]
        platform: Option<String>,

        /// Directory of .ttf/.otf fonts to register for deterministic rendering.
        #[arg(long = "font-dir", value_name = "DIR")]
        font_dir: Option<String>,

        /// Print per-frame render performance timings to stderr.
        #[arg(long)]
        perf: bool,

        /// Write structured per-frame performance history JSON (`{summary, frames}`) to this file.
        #[arg(long = "perf-json", value_name = "JSON")]
        perf_json: Option<String>,

        /// Allow child .wasm execution via zena:wasm in the target app.
        #[arg(long = "allow-wasm", alias = "allow-spawn")]
        allow_wasm: bool,

        /// Directory to pre-open for the component, as HOST or HOST::GUEST.
        #[arg(long = "dir", value_name = "HOST[::GUEST]")]
        dirs: Vec<String>,

        /// Allowlisted host (`host` or `host:port`) for top-level `wasi:http/client` requests (repeatable).
        #[arg(long = "allow-http-host", value_name = "HOST")]
        allow_http_hosts: Vec<String>,

        /// Extra arguments passed to the application component.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
}

#[derive(Parser, Debug)]
#[command(version, about, long_about = None, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// Turn off Cranelift's inlining, so backtraces name the function that trapped
    #[arg(short = 'g', long = "debug")]
    debug: bool,

    /// The exported function to call (default: "start", then tries "run", "main")
    #[arg(long)]
    invoke: Option<String>,

    /// Open a window on the built-in scene instead of loading a component:
    /// the ZenaFX host primitives with no Wasm involved.
    #[arg(
        long,
        value_name = "MESSAGE",
        num_args = 0..=1,
        default_missing_value = "Hello, world"
    )]
    ui: Option<String>,

    /// Load a ZenaFX application component and open a window on it (framed by
    /// the browser chrome unless `--no-chrome` is passed). With no file, opens
    /// the browser chrome with an empty location field.
    #[arg(
        long,
        value_name = "FILE",
        num_args = 0..=1,
        default_missing_value = ""
    )]
    app: Option<String>,

    /// Run a compiled Zena UI test component in-process with `zenafx:host/driver`
    /// linked, exiting with its reported test status code.
    #[arg(long, value_name = "FILE")]
    test: Option<String>,

    /// Start windowed mode with DevTools Inspect Mode active (also toggleable
    /// at runtime with Ctrl/Cmd+Shift+C or Ctrl/Cmd+Shift+I).
    #[arg(long)]
    inspect: bool,

    /// Open the ZenaFX DevTools inspector alongside `--app` or `--ui` (pass an
    /// optional path to `devtools.wasm`, or toggle at runtime with F12).
    #[arg(
        long,
        value_name = "FILE",
        num_args = 0..=1,
        default_missing_value = ""
    )]
    devtools: Option<String>,

    /// Placement of the DevTools inspector (`right`, `bottom`, or `window`).
    #[arg(long = "devtools-dock", value_name = "MODE", default_value = "right")]
    devtools_dock: String,

    /// Print per-frame render performance timings to stderr.
    #[arg(long)]
    perf: bool,

    /// Directory of .ttf/.otf fonts to register into the text engine.
    #[arg(long = "font-dir", value_name = "DIR")]
    font_dir: Option<String>,

    /// Run `--app` directly without the browser chrome toolbar.
    #[arg(long)]
    no_chrome: bool,

    /// Override the bundled browser chrome component (.wasm) used with `--app`.
    #[arg(long, value_name = "FILE")]
    chrome: Option<String>,

    /// Override the bundled ZenaFX platform component (.wasm) used with --app.
    #[arg(long, value_name = "FILE")]
    platform: Option<String>,

    /// Allow the application component to launch child .wasm components via
    /// zena:wasm and zena:host/wasm.
    #[arg(long = "allow-wasm", alias = "allow-spawn")]
    allow_wasm: bool,

    /// Allow the application component to spawn native OS pseudoterminal (PTY)
    /// sessions via zenafx:host/pty.
    #[arg(long = "allow-pty")]
    allow_pty: bool,

    /// Launch the native ZenaFX terminal emulator (`out/terminal-app.wasm`)
    /// backed by an OS PTY.
    #[arg(long)]
    terminal: bool,

    /// Mount the component inline in the current ZenaFX terminal scrollback
    /// over APC (auto-detected when `TERM_PROGRAM=zenafx`).
    #[arg(long)]
    inline: bool,

    /// Mount the component in fullscreen takeover inside the current ZenaFX
    /// terminal over APC.
    #[arg(long)]
    fullscreen: bool,

    /// Force opening a standalone OS window even when running inside a ZenaFX
    /// terminal (`TERM_PROGRAM=zenafx`).
    #[arg(long)]
    window: bool,

    /// Header title for terminal inline/fullscreen mode.
    #[arg(long, value_name = "TITLE")]
    title: Option<String>,

    /// Initial payload text exposed via `zenafx:host/channel.init-data` in
    /// terminal inline/fullscreen mode.
    #[arg(long, value_name = "TEXT")]
    init: Option<String>,

    /// Fixed viewport height in CSS pixels for inline mode (`0` = auto-size).
    #[arg(long, value_name = "PX", default_value_t = 0)]
    height: u32,

    /// Fire-and-forget mode (`noreply=1`): exit immediately after mounting.
    #[arg(long)]
    detach: bool,

    /// Directory to pre-open for the component, as HOST or HOST::GUEST
    /// (repeatable).
    #[arg(long = "dir", value_name = "HOST[::GUEST]")]
    dirs: Vec<String>,

    /// Allowlisted host (`host` or `host:port`) for top-level `wasi:http/client`
    /// requests (repeatable; fail-closed when omitted).
    #[arg(long = "allow-http-host", value_name = "HOST")]
    allow_http_hosts: Vec<String>,

    /// The .wasm component file to run
    file: Option<String>,

    /// Arguments passed to the program
    #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
    args: Vec<String>,
}

struct HostState {
    instance: Arc<wgpu_core::global::Global>,
    webgpu_options: WasiWebGpuOptions,
    main_thread_proxy: Arc<WasiWinitEventLoopProxy>,
}

impl HostState {
    fn new(main_thread_proxy: WasiWinitEventLoopProxy) -> Self {
        Self {
            instance: Arc::new(wgpu_core::global::Global::new(
                "webgpu",
                wgpu_types::InstanceDescriptor {
                    backends: wgpu_types::Backends::all(),
                    flags: wgpu_types::InstanceFlags::from_build_config(),
                    backend_options: Default::default(),
                    memory_budget_thresholds: Default::default(),
                    display: None,
                },
                None,
            )),
            webgpu_options: WasiWebGpuOptions::default(),
            main_thread_proxy: Arc::new(main_thread_proxy),
        }
    }

    fn add_workload(&self, wasi: WasiCtx) -> WorkloadState {
        WorkloadState {
            table: ResourceTable::new(),
            wasi,
            instance: Arc::clone(&self.instance),
            webgpu_options: self.webgpu_options.clone(),
            main_thread_proxy: Arc::clone(&self.main_thread_proxy),
        }
    }
}

struct WorkloadState {
    table: ResourceTable,
    wasi: WasiCtx,
    instance: Arc<wgpu_core::global::Global>,
    webgpu_options: WasiWebGpuOptions,
    main_thread_proxy: Arc<WasiWinitEventLoopProxy>,
}

impl wasmtime::component::HasData for WorkloadState {
    type Data<'a> = &'a mut WorkloadState;
}

impl WasiView for WorkloadState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl WasiWebGpuCtxView for WorkloadState {
    fn webgpu_ctx(&mut self) -> WasiWebGpuCtx<'_> {
        WasiWebGpuCtx {
            instance: &self.instance,
            table: &mut self.table,
            options: &self.webgpu_options,
        }
    }
}

impl FrameBufferCtxView for WorkloadState {
    fn frame_buffer_ctx<'a>(&'a mut self) -> FrameBufferCtx<'a> {
        FrameBufferCtx {
            table: &mut self.table,
        }
    }
}

impl SurfaceCtxView for WorkloadState {
    type Spawner = WasiWinitEventLoopProxy;
    fn surface_ctx(&mut self) -> SurfaceCtx<'_, WasiWinitEventLoopProxy> {
        SurfaceCtx {
            table: &mut self.table,
            main_thread_spawner: &self.main_thread_proxy,
        }
    }
}

impl SurfaceWebgpuCtxView for WorkloadState {
    type Spawner = WasiWinitEventLoopProxy;
    fn surface_webgpu_ctx(&mut self) -> SurfaceWebgpuCtx<'_, WasiWinitEventLoopProxy> {
        SurfaceWebgpuCtx {
            table: &mut self.table,
            instance: &self.instance,
            main_thread_spawner: &self.main_thread_proxy,
        }
    }
}

impl SurfaceFrameBufferCtxView for WorkloadState {
    type Spawner = WasiWinitEventLoopProxy;
    fn surface_frame_buffer_ctx(&mut self) -> SurfaceFrameBufferCtx<'_, WasiWinitEventLoopProxy> {
        SurfaceFrameBufferCtx {
            table: &mut self.table,
            instance: &self.instance,
            main_thread_spawner: &self.main_thread_proxy,
        }
    }
}

fn configure_engine(debug: bool) -> Result<Engine> {
    // Start with Zena's engine config (GC, exceptions, tail calls, typed fn references)
    let mut config: Config = zena_runtime::engine::config(debug);
    // Enable component model & component model async for wasi-gfx
    config.wasm_component_model(true);
    config.wasm_component_model_async(true);
    Ok(Engine::new(&config)?)
}

#[allow(clippy::too_many_arguments)]
fn load_driver_session(
    engine: &Engine,
    app: &str,
    with_chrome: bool,
    chrome: Option<&str>,
    platform: Option<&str>,
    font_dir: Option<&str>,
    allow_wasm: bool,
    dirs: &[String],
    allowed_http_hosts: &[String],
    args: &[String],
    debug: bool,
    width: u32,
    height: u32,
    scale: f32,
) -> Result<zenafx::driver::DriverSession> {
    let app_path = Path::new(app);
    if !app_path.exists() {
        anyhow::bail!("File not found: {app}");
    }
    let plat_path = match platform {
        Some(plat) => {
            let p = Path::new(plat);
            if !p.exists() {
                anyhow::bail!("Platform component not found: {plat}");
            }
            Some(p)
        }
        None => None,
    };
    let dir_mappings: Vec<zena_runtime::DirMapping> = dirs
        .iter()
        .map(|d| zena_runtime::DirMapping::parse(d))
        .collect();
    let mut app_args = vec![app_path.display().to_string()];
    app_args.extend_from_slice(args);
    let capabilities = zenafx::loader::Capabilities {
        allow_wasm,
        dirs: dir_mappings,
        allowed_http_hosts: allowed_http_hosts.to_vec(),
        args: app_args,
        debug,
        ..Default::default()
    };
    let scene = if with_chrome {
        match chrome {
            Some(c) => {
                let cp = Path::new(c);
                if !cp.exists() {
                    anyhow::bail!("Chrome component not found: {c}");
                }
                zenafx::loader::GuestScene::load_browser_with_capabilities(
                    engine,
                    cp,
                    Some(app_path),
                    plat_path,
                    capabilities,
                )?
            }
            None => match plat_path {
                Some(plat) => {
                    let default_chrome = zenafx::loader::platform::repo_package_dir()
                        .join("out/chrome.wasm");
                    zenafx::loader::GuestScene::load_browser_with_capabilities(
                        engine,
                        &default_chrome,
                        Some(app_path),
                        Some(plat),
                        capabilities,
                    )?
                }
                None => zenafx::loader::GuestScene::load_browser_default_with_capabilities(
                    engine,
                    Some(app_path),
                    capabilities,
                )?,
            },
        }
    } else {
        zenafx::loader::GuestScene::load_with_options(engine, app_path, plat_path, capabilities)?
    };
    let mut session = zenafx::driver::DriverSession::from_scene(scene, width, height, scale);
    if let Some(dir) = font_dir {
        session.register_font_dir(Path::new(dir))?;
    }
    Ok(session)
}

fn main() -> Result<()> {
    env_logger::builder()
        .filter_level(log::LevelFilter::Info)
        .init();

    let cli = Cli::parse();

    if let Some(cmd) = cli.command {
        return match cmd {
            Command::Screenshot {
                app,
                output,
                width,
                height,
                scale,
                actions,
                node_id,
                dump_tree,
                with_chrome,
                chrome,
                platform,
                font_dir,
                perf,
                perf_json,
                allow_wasm,
                dirs,
                allow_http_hosts,
                args,
            } => {
                let engine = zenafx::loader::engine(false)?;
                let mut session = load_driver_session(
                    &engine,
                    &app,
                    with_chrome,
                    chrome.as_deref(),
                    platform.as_deref(),
                    font_dir.as_deref(),
                    allow_wasm,
                    &dirs,
                    &allow_http_hosts,
                    &args,
                    false,
                    width,
                    height,
                    scale,
                )?;
                let p = session.settle(zenafx::driver::DEFAULT_SETTLE_TIMEOUT)?;
                if perf {
                    eprintln!("{}", zenafx::driver::format_perf_line(&p));
                }
                if let Some(ref actions_path) = actions {
                    let ap = Path::new(actions_path);
                    if ap
                        .extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("wasm"))
                    {
                        let driver_caps = zenafx::loader::Capabilities {
                            args: vec![actions_path.clone()],
                            ..Default::default()
                        };
                        let (next_session, code) = zenafx::loader::run_driver_component(
                            &engine,
                            ap,
                            session,
                            driver_caps,
                        )?;
                        session = next_session;
                        if code != 0 {
                            anyhow::bail!("driver component {actions_path} exited with status {code}");
                        }
                    } else {
                        let raw = std::fs::read_to_string(ap)
                            .with_context(|| format!("failed to read actions file {actions_path}"))?;
                        let steps: Vec<zenafx::driver::DriverAction> = serde_json::from_str(&raw)
                            .with_context(|| format!("invalid actions JSON in {actions_path}"))?;
                        session.run_actions(&steps)?;
                    }
                }
                let final_perf = session.frame();
                if perf {
                    eprintln!("{}", zenafx::driver::format_perf_line(&final_perf));
                }
                if let Some(nid) = node_id {
                    session.capture_screenshot(Some(nid), Some(Path::new(&output)))?;
                } else {
                    session.save_screenshot(Path::new(&output))?;
                }
                if let Some(ref tree_path) = dump_tree {
                    let json = serde_json::to_string_pretty(&session.inspect_tree())?;
                    std::fs::write(tree_path, json)?;
                }
                if let Some(ref perf_path) = perf_json {
                    let json = serde_json::to_string_pretty(&session.perf_history())?;
                    std::fs::write(perf_path, json)?;
                }
                Ok(())
            }
            Command::Driver {
                app,
                port,
                width,
                height,
                scale,
                with_chrome,
                chrome,
                platform,
                font_dir,
                allow_wasm,
                dirs,
                allow_http_hosts,
                args,
            } => {
                let engine = zenafx::loader::engine(false)?;
                let mut session = load_driver_session(
                    &engine,
                    &app,
                    with_chrome,
                    chrome.as_deref(),
                    platform.as_deref(),
                    font_dir.as_deref(),
                    allow_wasm,
                    &dirs,
                    &allow_http_hosts,
                    &args,
                    false,
                    width,
                    height,
                    scale,
                )?;
                session.settle(zenafx::driver::DEFAULT_SETTLE_TIMEOUT)?;
                zenafx::driver::http::serve(session, port)
            }
            Command::Drive {
                app,
                driver,
                width,
                height,
                scale,
                with_chrome,
                chrome,
                platform,
                font_dir,
                perf,
                perf_json,
                allow_wasm,
                dirs,
                allow_http_hosts,
                args,
            } => {
                let engine = zenafx::loader::engine(false)?;
                let mut session = load_driver_session(
                    &engine,
                    &app,
                    with_chrome,
                    chrome.as_deref(),
                    platform.as_deref(),
                    font_dir.as_deref(),
                    allow_wasm,
                    &dirs,
                    &allow_http_hosts,
                    &args,
                    false,
                    width,
                    height,
                    scale,
                )?;
                let initial_perf = session.settle(zenafx::driver::DEFAULT_SETTLE_TIMEOUT)?;
                if perf {
                    eprintln!("{}", zenafx::driver::format_perf_line(&initial_perf));
                }
                let driver_path = Path::new(&driver);
                if !driver_path.exists() {
                    anyhow::bail!("Driver component not found: {driver}");
                }
                let driver_caps = zenafx::loader::Capabilities {
                    args: vec![driver.clone()],
                    ..Default::default()
                };
                let (mut session, code) = zenafx::loader::run_driver_component(
                    &engine,
                    driver_path,
                    session,
                    driver_caps,
                )?;
                if perf {
                    let final_perf = session.frame();
                    eprintln!("{}", zenafx::driver::format_perf_line(&final_perf));
                }
                if let Some(ref perf_path) = perf_json {
                    let json = serde_json::to_string_pretty(&session.perf_history())?;
                    std::fs::write(perf_path, json)?;
                }
                if code != 0 {
                    std::process::exit(code);
                }
                Ok(())
            }
        };
    }

    if let Some(test_file) = cli.test {
        let test_path = Path::new(&test_file);
        if !test_path.exists() {
            anyhow::bail!("Test component not found: {test_file}");
        }
        let plat_path = match cli.platform {
            Some(ref plat) => {
                let p = Path::new(plat);
                if !p.exists() {
                    anyhow::bail!("Platform component not found: {plat}");
                }
                Some(p)
            }
            None => None,
        };
        let font_path = cli.font_dir.as_deref().map(Path::new);
        let engine = zenafx::loader::engine(cli.debug)?;
        let dirs: Vec<zena_runtime::DirMapping> = cli
            .dirs
            .iter()
            .map(|d| zena_runtime::DirMapping::parse(d))
            .collect();
        let mut app_args = vec![test_path.display().to_string()];
        app_args.extend_from_slice(&cli.args);
        let capabilities = zenafx::loader::Capabilities {
            allow_wasm: cli.allow_wasm,
            allow_pty: cli.allow_pty,
            dirs,
            allowed_http_hosts: cli.allow_http_hosts.clone(),
            args: app_args,
            debug: cli.debug,
        };
        let code = zenafx::loader::run_test_component(
            &engine,
            test_path,
            plat_path,
            font_path,
            capabilities,
        )?;
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }

    let devtools_dock = zenafx::loader::devtools::DevToolsDockMode::parse(&cli.devtools_dock)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let devtools_path = cli.devtools.as_ref().map(|p| std::path::PathBuf::from(p));

    // The host primitives on their own. No engine, no linker, no component —
    // this is the path that exists before the loader does.
    if let Some(message) = cli.ui {
        return zenafx::ui::surface::run(
            zenafx::ui::surface::WindowConfig {
                title: "ZenaFX".to_owned(),
                width: 800,
                height: 600,
                inspect: cli.inspect,
                perf: cli.perf,
                devtools: devtools_path,
                devtools_dock,
            },
            zenafx::ui::demo::HelloScene::new(message),
        );
    }

    if cli.terminal {
        let terminal_wasm = std::env::var("ZENAFX_TERMINAL_WASM")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|_| {
                zenafx::loader::platform::repo_package_dir().join("out/terminal-app.wasm")
            });
        if !terminal_wasm.exists() {
            anyhow::bail!(
                "Terminal component not found at {}. Build it with `./target/release/zena run ./packages/zenafx:build:terminal-app`.",
                terminal_wasm.display()
            );
        }
        let plat_path = match cli.platform {
            Some(ref plat) => {
                let p = Path::new(plat);
                if !p.exists() {
                    anyhow::bail!("Platform component not found: {plat}");
                }
                Some(p)
            }
            None => None,
        };
        let engine = zenafx::loader::engine(cli.debug)?;
        let mut app_args = vec![terminal_wasm.display().to_string()];
        app_args.extend_from_slice(&cli.args);
        let capabilities = zenafx::loader::Capabilities {
            allow_wasm: cli.allow_wasm,
            allow_pty: true,
            dirs: cli
                .dirs
                .iter()
                .map(|d| zena_runtime::DirMapping::parse(d))
                .collect(),
            allowed_http_hosts: cli.allow_http_hosts.clone(),
            args: app_args,
            debug: cli.debug,
        };
        let mut scene = zenafx::loader::GuestScene::load_with_options(
            &engine,
            &terminal_wasm,
            plat_path,
            capabilities,
        )?;
        match zenafx::ui::clipboard::System::new() {
            Ok(clipboard) => scene.use_clipboard(Box::new(clipboard)),
            Err(e) => log::warn!("no platform clipboard: {e}"),
        }
        return zenafx::ui::surface::run(
            zenafx::ui::surface::WindowConfig {
                title: "ZenaFX Terminal".to_owned(),
                width: 960,
                height: 640,
                inspect: cli.inspect,
                perf: cli.perf,
                devtools: devtools_path,
                devtools_dock,
            },
            scene,
        );
    }

    let explicit_terminal_embed = cli.inline || cli.fullscreen;
    let auto_terminal_embed = !cli.window
        && cli.devtools.is_none()
        && !cli.inspect
        && cli.chrome.is_none()
        && !cli.no_chrome
        && zenafx::inline_cli::is_zenafx_terminal_env();
    let embed_target = cli
        .app
        .as_deref()
        .filter(|s| !s.is_empty())
        .or(cli.file.as_deref());
    if (explicit_terminal_embed || auto_terminal_embed)
        && let Some(target) = embed_target
    {
        let mode = if cli.fullscreen {
            zenafx::inline_cli::InlineMode::Fullscreen
        } else {
            zenafx::inline_cli::InlineMode::Inline
        };
        let opts = zenafx::inline_cli::InlineOptions {
            mode,
            title: cli.title.clone(),
            init: cli.init.clone(),
            height_px: cli.height,
            detach: cli.detach,
        };
        let code = zenafx::inline_cli::run_inline_microapp(Path::new(target), &opts)?;
        if code != 0 {
            std::process::exit(code);
        }
        return Ok(());
    }

    if let Some(app) = cli.app {
        let app_path = if app.is_empty() {
            None
        } else {
            let p = Path::new(&app);
            if !p.exists() {
                anyhow::bail!("File not found: {app}");
            }
            Some(p)
        };
        let plat_path = match cli.platform {
            Some(ref plat) => {
                let p = Path::new(plat);
                if !p.exists() {
                    anyhow::bail!("Platform component not found: {plat}");
                }
                Some(p)
            }
            None => None,
        };
        let engine = zenafx::loader::engine(cli.debug)?;
        let dirs: Vec<zena_runtime::DirMapping> = cli
            .dirs
            .iter()
            .map(|d| zena_runtime::DirMapping::parse(d))
            .collect();
        let mut app_args = Vec::new();
        if let Some(p) = app_path {
            app_args.push(p.display().to_string());
        }
        app_args.extend_from_slice(&cli.args);
        let capabilities = zenafx::loader::Capabilities {
            allow_wasm: cli.allow_wasm,
            allow_pty: cli.allow_pty,
            dirs,
            allowed_http_hosts: cli.allow_http_hosts.clone(),
            args: app_args,
            debug: cli.debug,
        };
        let mut scene = if cli.no_chrome {
            let Some(path) = app_path else {
                anyhow::bail!("--no-chrome requires a .wasm file passed to --app");
            };
            zenafx::loader::GuestScene::load_with_options(&engine, path, plat_path, capabilities)?
        } else {
            match cli.chrome {
                Some(ref chrome) => {
                    let chrome_path = Path::new(chrome);
                    if !chrome_path.exists() {
                        anyhow::bail!("Chrome component not found: {chrome}");
                    }
                    zenafx::loader::GuestScene::load_browser_with_capabilities(
                        &engine,
                        chrome_path,
                        app_path,
                        plat_path,
                        capabilities,
                    )?
                }
                None => match plat_path {
                    Some(plat) => {
                        let default_chrome = zenafx::loader::platform::repo_package_dir()
                            .join("out/chrome.wasm");
                        zenafx::loader::GuestScene::load_browser_with_capabilities(
                            &engine,
                            &default_chrome,
                            app_path,
                            Some(plat),
                            capabilities,
                        )?
                    }
                    None => zenafx::loader::GuestScene::load_browser_default_with_capabilities(
                        &engine,
                        app_path,
                        capabilities,
                    )?,
                },
            }
        };
        // A window copies to and pastes from the platform's clipboard. Where
        // there is none to reach, the scene keeps the one it started with,
        // and copying and pasting work within the window.
        match zenafx::ui::clipboard::System::new() {
            Ok(clipboard) => scene.use_clipboard(Box::new(clipboard)),
            Err(e) => log::warn!("no platform clipboard: {e}"),
        }
        return zenafx::ui::surface::run(
            zenafx::ui::surface::WindowConfig {
                title: "ZenaFX".to_owned(),
                width: 800,
                height: 600,
                inspect: cli.inspect,
                perf: cli.perf,
                devtools: devtools_path,
                devtools_dock,
            },
            scene,
        );
    }

    let Some(file) = cli.file.clone() else {
        anyhow::bail!(
            "No .wasm component given. Pass one, --app for a ZenaFX application, \
             or --ui for the built-in scene."
        );
    };
    let path = Path::new(&file);
    if !path.exists() {
        anyhow::bail!("File not found: {file}");
    }

    let (main_thread_loop, main_thread_proxy) =
        surface_wasmtime::winit::create_wasi_winit_event_loop();
    let host_state = HostState::new(main_thread_proxy);

    let engine = configure_engine(cli.debug)?;
    let mut linker: Linker<WorkloadState> = Linker::new(&engine);

    // Register wasi-gfx host interfaces
    wasi_webgpu_wasmtime::add_to_linker(&mut linker)?;
    frame_buffer_wasmtime::add_to_linker(&mut linker)?;
    surface_wasmtime::add_all_to_linker(&mut linker)?;

    // Register WASI 0.3: the same surface the zena host links, so a
    // component built for it (`zena:console`, `zena:time`'s timers over
    // `wasi:clocks`) runs here too.
    wasmtime_wasi::p3::add_to_linker(&mut linker)?;

    // Convenience root/example print helper used by wasi-gfx example apps
    linker
        .root()
        .func_wrap("print", |_caller, (msg,): (String,)| {
            println!("{msg}");
            Ok(())
        })
        .ok();

    let mut wasi_builder = WasiCtxBuilder::new();
    wasi_builder.inherit_stdio().inherit_env();
    let mut guest_args = vec![file.clone()];
    guest_args.extend_from_slice(&cli.args);
    wasi_builder.args(&guest_args);
    for dir in &cli.dirs {
        let mapping = zena_runtime::DirMapping::parse(dir);
        let host = std::fs::canonicalize(&mapping.host)
            .with_context(|| format!("--dir {}: no such directory", mapping.host))?;
        wasi_builder.preopened_dir(&host, &mapping.guest, FsPerms::ReadWrite)?;
    }
    let wasi_ctx = wasi_builder.build();

    let workload_state = host_state.add_workload(wasi_ctx);
    let mut store = Store::new(&engine, workload_state);

    let component = Component::from_file(&engine, path)
        .map_err(|e| anyhow::anyhow!("failed to load component from {file}: {e}"))?;

    let invoke_fn = cli.invoke.clone();

    // Spawn a Tokio runtime on a background thread to run the asynchronous Wasm component
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to create Tokio runtime");

        rt.block_on(async move {
            let instance = match linker.instantiate_async(&mut store, &component).await {
                Ok(inst) => inst,
                Err(e) => {
                    eprintln!("Instantiation failed: {e:?}");
                    return;
                }
            };

            // Determine which export to call
            let candidate_names: Vec<&str> = if let Some(ref name) = invoke_fn {
                vec![name.as_str()]
            } else {
                vec!["start", "run", "main"]
            };

            let mut called = false;
            for name in &candidate_names {
                if let Some(func) = instance.get_func(&mut store, name) {
                    if let Ok(typed) = func.typed::<(), ()>(&store) {
                        called = true;
                        if let Err(e) = typed.call_async(&mut store, ()).await {
                            eprintln!("Execution error in `{name}`: {e:?}");
                        }
                        break;
                    }
                }
            }

            if !called {
                eprintln!(
                    "No callable nullary function found among: {candidate_names:?}. \
                     Available exports may be sub-interfaces."
                );
            }
        });
    });

    // Run the main thread window event loop (blocks until window is closed)
    main_thread_loop.run();

    Ok(())
}
