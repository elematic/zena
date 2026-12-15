## compiler

### Added

- **Breaking:** A build refuses a refinement type in a signature the host sees: a parameter or the result of an exported function of the entry library, the type of an exported variable or accessor there, and a parameter or the result of an `@external` function. A host is not held to a `where` condition, so `export function half(n: Positive)` could be called with any `i32`. Take the base type and cast inside the function. `CompileFileOptions.hostRefinements` set to `HostRefinements.Trust` builds the program as written.

## cli

### Added

- `zena build` and `zena run` take `--host-refinements refuse|trust`. `refuse`, the default, fails the build on a refinement type in a signature the host sees; `trust` builds the program as written.
