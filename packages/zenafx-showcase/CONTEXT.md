# zenafx-showcase Context

Showcase application package demonstrating `zenafx-ui` tokens, views, and models across three modular sections.

## Layout

- `showcase.wit` — Component Model world (`zenafx:showcase/showcase`) importing `zenafx:host/{scene,style}`, `wasi:clocks/monotonic-clock`, `wasi:cli/environment`, and `zena:host/stack-trace`.
- `src/router.zena` — `ShowcaseRoute`, `ShowcaseThemeMode`, `ShowcaseAccent`, `ShowcaseState` signal state, and CLI argument parser (`--route=`, `--theme=`, `--accent=`, `--density=`).
- `src/main.zena` — Top shell chrome (`ThemeProvider`, top `Toolbar`, route/theme/accent/density controls, `SplitView` sidebar + route outlet, `CommandPalette`, and `ToastHost`).
- `src/catalog/` — Component Catalog + 4 Kitchen Sink pages (`mod.zena`, `styles.zena`, `tokens_tab.zena`, `catalog_text_media.zena`, `catalog_controls.zena`, `catalog_layout_app_data.zena`, `kitchen_sinks.zena`).
- `src/notes/` — Notes Markdown vault workspace (`mod.zena`, `vault.zena`).
- `src/workbench/` — Code Workbench IDE shell and MillerColumns explorer (`mod.zena`, `shell.zena`, `data.zena`, `ide_workspace.zena`, `explorer_workspace.zena`).
- `test/` — Host-independent `zena:test` suites (`router_test.zena`).
- `test/ui/` — In-process `TestHost` suites (`catalog_test.zena`, `notes_test.zena`, `workbench_test.zena`) compiled against `../zenafx-ui/test/ui/ui_test.wit` and run via `zfx --test`.

## Commands

- Build component: `./target/release/zena build packages/zenafx-showcase/src/main.zena -o packages/zenafx-showcase/out/showcase.wasm --target component --wit packages/zenafx-showcase/showcase.wit --world showcase`
- Run unit tests: `./target/release/zena test packages/zenafx-showcase/test/*_test.zena`
- Run UI tests: build `test/ui/{catalog,notes,workbench}_test.zena` with `--wit packages/zenafx-ui/test/ui/ui_test.wit --world ui-test` and run via `cd packages/zenafx && ../../target/release/zfx --test ../zenafx-showcase/out/<suite>.wasm`
