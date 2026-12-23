// The functions of WASI preview 1 that the harness calls. AssemblyScript
// names the module of an import after the file that declares the function,
// so the name of this file is the name of the module they are imported from.

/** Stores the number of arguments at `argc` and the size of their text at `size`. */
export declare function args_sizes_get(argc: usize, size: usize): i32;

/** Stores a pointer to each argument at `argv` and their text at `buf`. */
export declare function args_get(argv: usize, buf: usize): i32;

/** Writes the `len` buffers listed at `iovs`, and stores the count of bytes written at `written`. */
export declare function fd_write(
  fd: i32,
  iovs: usize,
  len: usize,
  written: usize,
): i32;

/** Stores the time of clock `id`, in nanoseconds, at `time`. Clock 1 is monotonic. */
export declare function clock_time_get(
  id: i32,
  precision: u64,
  time: usize,
): i32;

/** Ends the program with the exit status `code`. */
export declare function proc_exit(code: i32): void;
