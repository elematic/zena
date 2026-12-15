## compiler

### Added

- `CompileFileOptions.hostRefinements` set to `HostRefinements.Check` builds a program with a refinement type in a signature the host sees, and the module runs the `where` condition on each value the host hands it: an argument of an exported function of the entry library, a value written to an exported variable or accessor there, and the result of an `@external` function. A value that fails throws as a failed cast does. A refinement type inside another type, as in `FixedArray<Positive>`, is still an error.

## cli

### Added

- `--host-refinements` on `zena build` and `zena run` takes `check`: the program checks each value the host hands it for a parameter, variable or result of a refinement type.
