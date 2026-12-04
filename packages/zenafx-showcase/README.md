# zenafx-showcase

Showcase WebAssembly component exercising `zenafx-ui` across three sections:

- **Catalog** (`src/catalog/`): interactive component gallery organized by view category.
- **Notes** (`src/notes/`): Markdown notes workspace with file tree, outline, formatted prose/editor view, and command palette.
- **Workbench** (`src/workbench/`): code editor workbench with activity bar, file tree, tabs, code editor with diagnostics, and integrated `TerminalView`.

## Commands

- Build `showcase.wasm`: `./target/release/zena build packages/zenafx-showcase/src/main.zena -o packages/zenafx-showcase/out/showcase.wasm --target component --wit packages/zenafx-showcase/showcase.wit --world showcase`
- Run unit tests: `./target/release/zena test packages/zenafx-showcase/test/*_test.zena`
- Run section TestHost UI suites (`test:catalog`, `test:notes`, `test:workbench`): `cd packages/zenafx && ../../target/release/zfx --test ../zenafx-showcase/out/<suite>.wasm`
- Launch desktop window: `cd packages/zenafx && ../../target/release/zfx --app ../zenafx-showcase/out/showcase.wasm`
- Capture a specific section screenshot:
  `cd packages/zenafx && ../../target/release/zfx screenshot ../zenafx-showcase/out/showcase.wasm --width 1440 --height 900 -o /tmp/showcase.png -- --route=catalog --theme=light`
