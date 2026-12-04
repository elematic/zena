# zenafx-ui-catalog Context

Standalone interactive catalog application for `zenafx-ui` tokens, views, and composition patterns.

## Layout

- `ui-catalog.wit` — Component Model world (`zenafx:ui-catalog/ui-catalog`) importing `zenafx:host/{scene,style}`, `wasi:clocks/monotonic-clock`, `wasi:cli/environment`, and `zena:host/stack-trace`.
- `src/router.zena` — `CatalogConfig`, `CatalogThemeKind`, `CatalogAccent`, `CatalogState`, and CLI argument parsing (`--route=`, `--theme=`, `--accent=`, `--density=`).
- `src/nav.zena` — Left-nav section/group/page catalog registry (`Welcome`, `Styles`, `Components`, `Patterns`) and expandable sidebar `View`.
- `src/story.zena` — Reusable `Story` specimen container with header controls (`Redlines`, `Zoom` `1x | 1.5x | 2x`, `State` `Default | Hover | Focus | Active | Disabled`, `Code` toggle), live `Stage`, `StoryKnob` controls (`Select`, `Switch`, `Slider`, `TextInput`), and collapsible `CodeBlock`.
- `src/styles.zena` — Shared page header, layout styles, and specimen card helpers.
- `src/pages/` — Individual page implementations: `welcome.zena`, `styles_*.zena` (7 design token pages), `comp_{text,media,controls,layout,data,app}.zena` (30 component pages), `patterns_views.zena` (5 interactive pattern pages), and `part2_dispatch.zena`.
- `src/main.zena` — Root `CatalogApp` shell (`ThemeProvider`, top bar with route breadcrumb and Theme/Accent/Density controls, `SplitView` left nav + scrollable page outlet, and `Mod+K` `CommandPalette`).
- `test/` — Host-independent `zena:test` suites (`router_test.zena`).
- `test/ui/` — In-process `TestHost` suites (`catalog_test.zena`, `part2_pages_test.zena`) compiled against `../zenafx-ui/test/ui/ui_test.wit` and run via `zfx --test`.

## Commands

- Build component: `./target/release/zena run ./packages/zenafx-ui-catalog:build`
- Launch desktop app: `./target/release/zena run ./packages/zenafx-ui-catalog:run`
- Run unit tests: `./target/release/zena test packages/zenafx-ui-catalog/test/*_test.zena`
- Run UI tests: `./target/release/zena run ./packages/zenafx-ui-catalog:test:ui`
