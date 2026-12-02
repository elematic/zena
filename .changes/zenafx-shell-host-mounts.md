## zenafx

### Added

- Added `MountedFilesystem` in `packages/zenafx-shell` so `shell.wasm` automatically mounts host `/work` and `/local` WASI preopens (both natively via `zfx --dir <host>::/local` and in the browser).
- Added `FileSystemAccessBackend` (Web File System Access API), `DynamicFsBackend`, and `MemoryFileSystem.onChange` in `packages/zenafx-web`, and added file upload/download, drag-and-drop, and live local folder mounting to `/demos/shell/`.
