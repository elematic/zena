## cli

### Added

- `zena pkg link <path...> [--name <local>] [--all]`, `zena pkg unlink <name...> | --all`, and `zena pkg links` (`list`) to record local package overrides in `<workspaceRoot>/.zena/links.json` without editing `zena-package.json` or `zena-lock.json`.
- `ZENA_ROOT` checkout override in the `zena` host binary for locating `packages/stdlib/zena` and the CLI module when invoked from external workspaces.

## package-manager

### Added

- `package-manager/links` module for reading, writing, and discovering linkable single packages and workspace members in `.zena/links.json`.

## compiler

### Added

- `.zena/links.json` local package override resolution in `loadWorkspace`, matching by local name or manifest DID and following transitive `path` and `wit` dependencies across external repositories.

## zebra

### Added

- Cross-repo input tracking for linked packages in `.zena/links.json`, hashing sources and transitive `path`/`wit` dependencies under external roots while keeping step state under `.zebra/external/<hash>` inside the consumer workspace.

## zenafx

### Added

- `ZENA_ROOT` override in `repo_package_dir()` and executable-relative resolution for default `chrome.wasm` paths when `zfx` runs from an external repository.
