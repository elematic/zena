## zenafx

### Added

- Added `WasmHost` (`zena:wasm/{vfs,run,run-interactive}@0.1.0`) and `cli-worker.js` in `packages/zenafx-web`, and wired opt-in `allowWasm`, `mounts`, and `wasi:cli/environment` capabilities into `ZenaFxComponentRunner` so unmodified `shell.wasm` runs interactive child CLIs in Web Workers over async `postMessage` VFS RPC.
