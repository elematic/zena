# zenafx-ui-catalog

Standalone interactive catalog application for `zenafx-ui`, organized with a left navigation sidebar, theme/accent/density controls, interactive `Story` specimens (redlines, zoom, pseudo-state selector, knobs, and Zena source snippets), Styles token pages, Components pages, and Patterns pages.

## Commands

- Build `ui-catalog.wasm`: `./target/release/zena run ./packages/zenafx-ui-catalog:build`
- Launch native desktop window: `./target/release/zena run ./packages/zenafx-ui-catalog:run`
- Run router and navigation unit tests: `./target/release/zena test packages/zenafx-ui-catalog/test/*_test.zena`
- Run `TestHost` UI tests: `./target/release/zena run ./packages/zenafx-ui-catalog:test:ui`
- Run all package build and test checks: `./target/release/zena run ./packages/zenafx-ui-catalog:test`
- Capture a route screenshot:
  `cd packages/zenafx && ../../target/release/zfx screenshot ../zenafx-ui-catalog/out/ui-catalog.wasm --width 1440 --height 900 --scale 2 -o /tmp/ui-catalog.png -- --route=styles/colors --theme=light`
