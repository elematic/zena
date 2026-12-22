//! Host side of the `zena-component` compilation target.
//!
//! A Zena program compiled for the `zena-component` target is a WebAssembly
//! component that imports WASI 0.3 and the `zena:host` interfaces
//! (`packages/stdlib/zena/host-wit/host.wit`): stack traces for `Error`,
//! process spawning behind `zena:process`, running other programs
//! behind `zena:wasm`, loading components as extensions behind
//! `zena:extensions` ([`extensions`]), and raw mode for the terminal's
//! prompts (`src/terminal.rs`). This crate
//! implements all of that on wasmtime
//! ([`component`]), plus the engine configuration such a component needs
//! ([`engine`]) and a cache of ahead-of-time compiled components and
//! core modules so repeated runs skip Cranelift ([`cache`]). A core
//! module — a `core` Zena build, hand-written `.wat`, another
//! language's `wasm32-unknown-unknown` output — runs with no imports
//! ([`core_module`]).
//!
//! It is the Rust counterpart of `packages/runtime-js`, which does the same
//! job for the `zena-js` target in JavaScript. Two binaries embed it:
//! `zena-run`, a small wrapper that runs one compiled component, and
//! `zena`, which runs the `zena` command's own component, the CLI
//! module.
//!
//! Typical use:
//!
//! ```no_run
//! # fn main() -> anyhow::Result<()> {
//! use wasmtime::Store;
//! use zena_runtime::component::ComponentState;
//!
//! let engine = zena_runtime::engine::shared_component_engine(false)?;
//! let component =
//!     zena_runtime::cache::load_component_variant(&engine, "prog.wasm".as_ref(), false, false)?;
//! let linker = zena_runtime::component::linker_for(&engine, &component)?;
//! let wasi = wasmtime_wasi::WasiCtxBuilder::new().inherit_stdio().build();
//! let mut store = Store::new(&engine, ComponentState::new(&engine, wasi, None));
//! zena_runtime::component::run_main(&mut store, &linker, &component, "main")?;
//! # Ok(()) }
//! ```

pub mod cache;
pub mod component;
pub mod extensions;
pub mod core_module;
pub mod engine;
mod fs_read;
pub mod http_client;
mod terminal;
pub mod vfs;
pub mod workers;

/// Prints wasmtime's log records to stderr when `ZENA_RUST_LOG` is set, in
/// `RUST_LOG` syntax. `ZENA_RUST_LOG=wasmtime::runtime::store::gc=trace`
/// prints one line per collection and per heap growth, which is how a
/// compile's collector work is counted (docs/design/compiler-memory.md).
///
/// Both binaries call this, so both read the same variable.
pub fn init_logging() {
    if std::env::var_os("ZENA_RUST_LOG").is_some() {
        env_logger::Builder::from_env("ZENA_RUST_LOG")
            .format_timestamp_micros()
            .init();
    }
}

/// Installs `SIGTERM` and `SIGINT` handlers when the process runs as PID 1 on
/// Unix.
///
/// Linux ignores unhandled signals whose action is `SIG_DFL` on PID 1, so a
/// container running `zena-run` or `zena` without an init process would ignore
/// `docker stop` or Cloud Run shutdown signals unless a handler is installed.
pub fn init_signals() {
    #[cfg(unix)]
    if std::process::id() == 1 {
        extern "C" fn exit_on_signal(_sig: libc::c_int) {
            // SAFETY: `_exit` is async-signal-safe (POSIX.1-2008).
            unsafe {
                libc::_exit(0);
            }
        }
        // SAFETY: `exit_on_signal` only invokes async-signal-safe `_exit`.
        unsafe {
            libc::signal(
                libc::SIGTERM,
                exit_on_signal as *const () as libc::sighandler_t,
            );
            libc::signal(
                libc::SIGINT,
                exit_on_signal as *const () as libc::sighandler_t,
            );
        }
    }
}

/// Whether this invocation may spawn processes and run components. The
/// `--allow-spawn` flag comes through here so that ZENA_ALLOW_SPAWN=1
/// grants it too.
pub fn spawn_allowed(flag: bool) -> bool {
    flag || std::env::var("ZENA_ALLOW_SPAWN").is_ok_and(|v| v == "1")
}

/// Whether this invocation may load extensions (`zena:extensions`). The `--allow-extensions` flag comes through
/// here so that ZENA_ALLOW_EXTENSIONS=1 grants it too.
pub fn extensions_allowed(flag: bool) -> bool {
    flag || std::env::var("ZENA_ALLOW_EXTENSIONS").is_ok_and(|v| v == "1")
}

/// The host process's environment followed by `overrides`, leaving out
/// the inherited variables that `overrides` sets again.
///
/// WASI gives a guest every entry it is handed, duplicates included, and
/// `zena:cli`'s `getEnv` returns the first. Inheriting the environment and
/// then setting a variable the shell also has would leave the shell's
/// value in effect.
pub fn inherited_env_with(overrides: &[(String, String)]) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars()
        .filter(|(name, _)| !overrides.iter().any(|(set, _)| set == name))
        .collect();
    env.extend(overrides.iter().cloned());
    env
}

/// Returns freed heap pages to the operating system on glibc Linux.
///
/// Cranelift compiles of large components (such as the CLI module) allocate
/// several gigabytes of temporary buffers across glibc's per-thread arenas,
/// and glibc retains those freed arenas until process exit unless trimmed.
pub fn trim_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: `malloc_trim(0)` is thread-safe in glibc and releases free
    // pages across arenas without affecting live allocations.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Guest-to-host directory mappings, mirroring the invocation's WASI
/// preopens. The guest names paths by its preopen layout ('.', '/tmp'),
/// but children spawn on the host, where those directories may live
/// elsewhere (a sandboxed temp dir, the repo root) — so a spawn cwd
/// must be translated before it reaches the OS.
pub type PathMap = Vec<(String, std::path::PathBuf)>;

/// What a component is granted beyond WASI, per instantiation, and what
/// it needs to use the grants. `zena:process` and `zena:wasm` leave the
/// WASI sandbox, so they are granted together, as `spawn`; loading
/// extensions (`zena:extensions`) runs other code in the process, so it
/// is granted on its own, as `extensions`. Without
/// the grant, an interface's imports trap with an explanation.
pub struct Grant {
    /// The guest-to-host directory map, mirroring the component's
    /// preopens. It translates a directory the guest names (a spawn's
    /// working directory, a component's path, a directory handed to a
    /// run) into a host path. See [`PathMap`].
    pub path_map: PathMap,
    /// Whether the engine is the debug configuration. A component
    /// started through `zena:wasm` is cached under the matching
    /// `.cwasm` name; see [`cache`].
    pub debug: bool,
    /// `--allow-spawn`: `zena:process` and `zena:wasm`.
    pub spawn: bool,
    /// `--allow-extensions`: `zena:extensions`.
    pub extensions: bool,
}

/// The exit status a guest asked for through WASI's `exit` (Zena's
/// `exit(code)`), when that is what ended the call. Such an error is the
/// program's own result, and a host should exit with the same code.
pub fn exit_code(error: &wasmtime::Error) -> Option<i32> {
    error
        .downcast_ref::<wasmtime_wasi::I32Exit>()
        .map(|exit| exit.0)
}

/// Prints the wasm backtrace attached to an instantiation or call error,
/// if there is one, to stderr.
pub fn report_trap(error: &wasmtime::Error) {
    if let Some(bt) = error.downcast_ref::<wasmtime::WasmBacktrace>() {
        eprintln!("Wasm Backtrace:\n{bt}");
    }
}

/// One `--dir` argument in the wasmtime CLI's syntax: `HOST` or
/// `HOST::GUEST`, mapping a host directory to a guest path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirMapping {
    pub host: String,
    pub guest: String,
}

impl DirMapping {
    pub fn parse(arg: &str) -> DirMapping {
        match arg.split_once("::") {
            Some((host, guest)) => DirMapping {
                host: host.to_string(),
                guest: guest.to_string(),
            },
            None => DirMapping {
                host: arg.to_string(),
                guest: arg.to_string(),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_mapping_parses_both_forms() {
        assert_eq!(
            DirMapping::parse("/tmp"),
            DirMapping {
                host: "/tmp".into(),
                guest: "/tmp".into()
            }
        );
        assert_eq!(
            DirMapping::parse(".::/work"),
            DirMapping {
                host: ".".into(),
                guest: "/work".into()
            }
        );
    }

    #[test]
    fn trim_allocator_releases_freed_heap_pages() {
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        {
            fn current_rss_kib() -> Option<u64> {
                let status = std::fs::read_to_string("/proc/self/status").ok()?;
                for line in status.lines() {
                    if let Some(rest) = line.strip_prefix("VmRSS:") {
                        return rest.split_whitespace().next()?.parse().ok();
                    }
                }
                None
            }

            // Interleave 32 KiB blocks with small live allocations so freeing
            // the large blocks leaves fragmented free chunks inside glibc's
            // arena that are only returned to the OS by `malloc_trim(0)`.
            let mut blocks: Vec<Vec<u8>> = Vec::with_capacity(2048);
            let mut pins: Vec<Box<[u8; 64]>> = Vec::with_capacity(2048);
            for _ in 0..2048 {
                blocks.push(vec![1u8; 32 * 1024]);
                pins.push(Box::new([2u8; 64]));
            }
            std::hint::black_box(&blocks);
            std::hint::black_box(&pins);
            blocks.clear();
            drop(blocks);

            let before_trim = current_rss_kib().expect("VmRSS in /proc/self/status");
            trim_allocator();
            let after_trim = current_rss_kib().expect("VmRSS in /proc/self/status");
            std::hint::black_box(&pins);
            assert!(
                after_trim + 16 * 1024 < before_trim,
                "expected trim_allocator() to release freed arena pages (before={before_trim} KiB, after={after_trim} KiB)",
            );
        }
        #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
        trim_allocator();
    }
}
