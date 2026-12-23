//! What the harness needs from the system it runs on: its arguments, a
//! monotonic clock, standard output and an exit status.
//!
//! Rust's `wasm32-unknown-unknown` target has none of these: its standard
//! library returns no arguments, prints nowhere and has no clock. Built for
//! that target, this module imports the five functions it needs from WASI
//! preview 1 by name, so the module runs wherever a WASI command does
//! (`wasmtime run`, Node's `node:wasi`). Built for any other target, it uses
//! the standard library.

#[cfg(target_arch = "wasm32")]
mod system {
    #[link(wasm_import_module = "wasi_snapshot_preview1")]
    extern "C" {
        fn args_sizes_get(count: *mut usize, buffer_size: *mut usize) -> i32;
        fn args_get(pointers: *mut *mut u8, buffer: *mut u8) -> i32;
        fn fd_write(fd: i32, vectors: *const [usize; 2], count: usize, written: *mut usize) -> i32;
        fn clock_time_get(clock: i32, precision: u64, time: *mut u64) -> i32;
        fn proc_exit(status: i32) -> !;
    }

    const STDOUT: i32 = 1;
    const STDERR: i32 = 2;
    const CLOCK_MONOTONIC: i32 = 1;

    pub fn arguments() -> Vec<String> {
        let mut count = 0;
        let mut buffer_size = 0;
        // SAFETY: both pointers are to live variables of the type WASI writes.
        unsafe { args_sizes_get(&mut count, &mut buffer_size) };
        let mut pointers = vec![std::ptr::null_mut::<u8>(); count];
        let mut buffer = vec![0u8; buffer_size];
        // SAFETY: the two buffers have the sizes `args_sizes_get` reported.
        unsafe { args_get(pointers.as_mut_ptr(), buffer.as_mut_ptr()) };
        let start = buffer.as_ptr() as usize;
        pointers
            .iter()
            .map(|&pointer| {
                // Each argument is a NUL-terminated string inside `buffer`.
                let from = pointer as usize - start;
                let length = buffer[from..]
                    .iter()
                    .position(|&byte| byte == 0)
                    .unwrap_or(0);
                String::from_utf8_lossy(&buffer[from..from + length]).into_owned()
            })
            .collect()
    }

    fn write(fd: i32, text: &str) {
        let mut rest = text.as_bytes();
        while !rest.is_empty() {
            let vector = [rest.as_ptr() as usize, rest.len()];
            let mut written = 0;
            // SAFETY: `vector` describes the live slice `rest`.
            let status = unsafe { fd_write(fd, &vector, 1, &mut written) };
            if status != 0 || written == 0 {
                return;
            }
            rest = &rest[written..];
        }
    }

    pub fn print(text: &str) {
        write(STDOUT, text);
    }

    pub fn print_error(text: &str) {
        write(STDERR, text);
    }

    pub fn monotonic_microseconds() -> i64 {
        let mut nanoseconds = 0;
        // SAFETY: the pointer is to a live `u64`.
        unsafe { clock_time_get(CLOCK_MONOTONIC, 1, &mut nanoseconds) };
        (nanoseconds / 1000) as i64
    }

    pub fn exit(status: i32) -> ! {
        // SAFETY: `proc_exit` takes any status and does not return.
        unsafe { proc_exit(status) }
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod system {
    use std::io::Write;
    use std::sync::OnceLock;
    use std::time::Instant;

    pub fn arguments() -> Vec<String> {
        std::env::args().collect()
    }

    pub fn print(text: &str) {
        let _ = std::io::stdout().write_all(text.as_bytes());
    }

    pub fn print_error(text: &str) {
        let _ = std::io::stderr().write_all(text.as_bytes());
    }

    pub fn monotonic_microseconds() -> i64 {
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_micros() as i64
    }

    pub fn exit(status: i32) -> ! {
        std::process::exit(status)
    }
}

pub use system::{arguments, exit, monotonic_microseconds, print, print_error};
