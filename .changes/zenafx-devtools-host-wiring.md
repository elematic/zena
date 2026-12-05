## zenafx

### Added

- Exposed `DriverSession::open_devtools`, `DriverSession::composite_docked_devtools_png`, and `DriverSession::save_docked_devtools_screenshot` (alongside `surface::classify_devtools_shortcut` and `surface::compute_docked_layout`) so headless tests and driver runners can mount `devtools.wasm` against an inspected app and render docked HiDPI composites.

### Fixed

- Forwarded `HostEnv::prefers_dark` to `devtools_scene` across `resumed()`, `ensure_devtools_loaded()`, `sync_devtools_window()`, and `WindowEvent::ThemeChanged` on both main and separate DevTools windows.
- Wired `F12`, `Cmd/Ctrl+Shift+I`, and `Cmd/Ctrl+Alt+I` to `toggle_devtools` (with inspect-picker fallback only when no `devtools.wasm` is found), kept `Cmd/Ctrl+Shift+C` as Element Picker, and mirrored those shortcuts, `ThemeChanged`, and cursor updates inside `handle_devtools_window_event`.
- Synced `App::inspect_mode` with `Scene::is_inspect_enabled()` on `HostRelayout` and pointer/mouse events, cleared only hover state on `CursorLeft` during inspect mode, and removed early returns in docked pointer handlers so cursor icons update over `devtools_rect` and inspect targets.
- Invoked `SceneDevToolsController::host_relayout` without holding its mutex across callback execution.
