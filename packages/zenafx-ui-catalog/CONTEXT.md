# zenafx-ui-catalog Context

Standalone interactive catalog application for `zenafx-ui` tokens, views, and composition patterns.

## Layout

- `ui-catalog.wit` — Component Model world (`zenafx:ui-catalog/ui-catalog`) importing `zenafx:host/{scene,style}`, `wasi:clocks/monotonic-clock`, `wasi:cli/environment`, and `zena:host/stack-trace`.
- `src/router.zena` — `CatalogConfig`, `CatalogThemeKind`, `CatalogAccent`, `CatalogState`, and CLI argument parsing (`--route=`, `--theme=`, `--accent=`, `--density=`).
- `src/nav.zena` — Left-nav section/group/page catalog registry (`Welcome`, `Styles`, `Components`, `Patterns`) and expandable sidebar `View`.
- `src/story.zena` — Clean `Story` specimen container with live stage (plus per-story Light/Dark override), single bottom toolbar (`Light`/`Dark`, `Specs`, stepped `Zoom` slider `1x | 1.5x | 2x`, `Params`, `Code`, `A11y`), and single collapsible flat drawer (`StoryKnob` controls, borderless `CodeBlock`, or live A11y summary + simulated state).
- `src/specs.zena` — Zero-shift Chrome DevTools-inspired dashed `Vector` overlay inspector (`margin`, `padding`, `gap`, box bounds, and opt-in Parley `TextMetrics` rules).
- `src/styles.zena` — Shared page header, linear `CatalogSection` prose blocks with `CatalogToc` anchoring, and layout styles.
- `src/pages/` — Individual page implementations: `welcome.zena`, `styles_*.zena` (8 design token pages: `colors`, `surfaces`, `typography`, `spacing`, `radii`, `elevation`, `icons`, `density`), `comp_{text,media,controls,layout,data,app}.zena` (58 component pages), `patterns_views.zena` (5 interactive pattern pages), and `part2_dispatch.zena`.
- `src/main.zena` — Root `CatalogApp` shell (`ThemeProvider`, top bar with route breadcrumb and Theme/Accent/Density controls, `SplitView` left nav, full-width scrollable reading column + floating top-right `On This Page` TOC rail, and `Mod+K` `CommandPalette`).
- `test/` — Host-independent `zena:test` suites (`router_test.zena`).
- `test/ui/` — In-process `TestHost` suites (`catalog_test.zena`, `part2_pages_test.zena`) compiled against `../zenafx-ui/test/ui/ui_test.wit` and run via `zfx --test`.

## Commands

- Build component: `./target/release/zena run ./packages/zenafx-ui-catalog:build`
- Launch desktop app: `./target/release/zena run ./packages/zenafx-ui-catalog:run`
- Run unit tests: `./target/release/zena test packages/zenafx-ui-catalog/test/*_test.zena`
- Run UI tests: `./target/release/zena run ./packages/zenafx-ui-catalog:test:ui`
