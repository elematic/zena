# zenafx-devtools Context

Standalone WebAssembly inspector component loaded by `packages/zenafx` (`out/devtools.wasm`) on `F12`, `Cmd/Ctrl+Shift+I`, `Cmd/Ctrl+Alt+I`, or `Cmd/Ctrl+Shift+C` (picker).

## Layout

- `devtools.wit` — Component Model worlds `devtools` (runtime) and `devtools-test` (`zfx --test` with `zenafx:host/driver`).
- `src/model.zena` — `DevToolsStore` reactive state over `zenafx:host/devtools@0.1.0`, numeric/label formatters, selection/hover sync, and `watchInspect()` stream consumer.
- `src/tree_panel.zena` — `ElementsTreePanel` (filterable hierarchical tree with expand/collapse and host hover/select sync) and `A11yPanel` (ARIA metadata, `Focus Node`, and parent/child jump chips).
- `src/styles_panel.zena` — `BoxModelStylesPanel` (Chrome DevTools box model diagram plus filterable matched rules, inline declarations, resolved properties, flags, and numbers).
- `src/perf_panel.zena` — `PerfPanel` (per-stage frame budget breakdown, rolling timings, and render/signal/cache counters).
- `src/main.zena` — `DevToolsApp` (`ThemeProvider(createSystemTheme(), Density.Compact)`, top toolbar, `Elements | Performance | A11y` tabs, responsive `SplitView` via `watchSize` + dock mode, and footer status bar).
- `test/ui/devtools_app_test.zena` — In-process `TestHost` suite compiled against `devtools-test` and executed under `zfx --test`.
