//! `zenafx` (`zfx`): graphical runtime for Zena WebAssembly components.
//!
//! Hosts the OS window event loop on the main thread via `winit` (required by
//! macOS/AppKit) and executes Wasm components on a Tokio worker thread with
//! full support for WasmGC, exception handling, `wasi:webgpu`, and `wasi-gfx:surface`.

use std::path::Path;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use clap::Parser;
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

#[derive(Parser, Debug)]
#[command(version, about, long_about = None)]
struct Cli {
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

    /// Directory to pre-open for the component, as HOST or HOST::GUEST
    /// (repeatable).
    #[arg(long = "dir", value_name = "HOST[::GUEST]")]
    dirs: Vec<String>,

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

fn main() -> Result<()> {
    env_logger::builder()
        .filter_level(log::LevelFilter::Info)
        .init();

    let cli = Cli::parse();

    // The host primitives on their own. No engine, no linker, no component —
    // this is the path that exists before the loader does.
    if let Some(message) = cli.ui {
        return zenafx::ui::surface::run(
            zenafx::ui::surface::WindowConfig {
                title: "ZenaFX".to_owned(),
                width: 800,
                height: 600,
            },
            zenafx::ui::demo::HelloScene::new(message),
        );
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
            dirs,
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
                        let default_chrome = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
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
