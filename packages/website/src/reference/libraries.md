---
title: 'Libraries'
description: 'Libraries, source files, imports, exports, packages, and compilation structure in Zena.'
---

In Zena, every `.zena` source file is a **library** with its own top-level
lexical scope. Programs compose libraries through explicit imports and exports.

::: note Terminology: Libraries versus modules
In JavaScript, an individual source file is called a module. Zena uses the term
**library** for source files, reserving **module** exclusively for WebAssembly
modules (`.wasm` binaries).
:::

## Libraries and source files

Source files and libraries have a one-to-one relationship: each file defines an
isolated lexical scope with no implicit globals. Even when two files reside in
the same directory, declarations in one library are not visible in another
unless explicitly exported and imported.

Libraries within the same package reference one another using relative paths:

```zena
import { Config } from './config.zena';
import { Logger } from '../logging/logger.zena';
```

File paths in relative imports are normalized by the compiler. Redundant
segments such as `./` and `../` resolve to a single canonical path for each
library, guaranteeing that a given file is loaded, parsed, and checked only
once during compilation.

## Top-level declarations

A library consists of a sequence of top-level declarations:

- Library variables (`let` and `var`) and library-level accessors (`get` / `set`)
- Functions (`function` declarations and arrow variable bindings)
- Nominal classes (`class`, `case class`, `sealed class`)
- Interfaces (`interface`)
- Mixins (`mixin`)
- Enumerations (`enum`)
- Type aliases and distinct types (`type`, `distinct type`)
- Host declarations (`declare function`)
- Imports and exports

Declarations at the top level are private to the library by default. Prepending
the `export` keyword makes a declaration available to other libraries and
packages:

```zena
// Private to this library
let secretKey = "42";

function validateKey(key: String): boolean {
  return key == secretKey;
}

// Exported to other libraries
export let serviceName = "auth-service";

export function authenticate(key: String): boolean {
  return validateKey(key);
}
```

Top-level `function` declarations can never capture local lexical scopes. They
reside at the library level and can access library variables and other top-level
functions directly.

### Variable exports, accessors, and live bindings

Exported variables can be declared immutable with `let` or mutable with `var`:

```zena
export let appVersion = "1.0.0";
export var requestCount = 0;

var internalCount = 0;
export readonlyCount: i32 {
  get { return internalCount; }
}

export function recordRequest(): void {
  requestCount += 1;
  internalCount += 1;
}
```

- **Live bindings:** Named exports are live bindings. When a library updates an
  exported `var`, every importer observes the new value on subsequent reads.
- **Writable `export var`:** Importers can assign directly to an imported
  `export var` or an exported top-level accessor that declares a `set` clause.
  `export let` bindings and getter-only accessors remain read-only to importers.
  To expose state that only the declaring library can mutate, keep a private
  `var` and export a getter-only accessor.
- **Core Wasm exports:** At the core WebAssembly boundary, exported entry-point
  variables and accessors are exported as functions named `get:<name>` and (when
  writable) `set:<name>`.

## Entry points and main()

An executable Zena program defines an exported entry function named `main`.
Library variables initialize lazily on first read rather than running in a
module startup function before `main()`.

Like any function, `main` can return `void` or a value:

```zena
export function main(): void {
  console.log("Program started");
}
```

When `main` returns a value, it is returned directly to the host that invoked
it. For example, `zena run` prints non-void return values to standard output:

```zena
export function main(): i32 {
  return 42; // Printed to stdout by zena run
}
```

To terminate a command-line program with an explicit process exit code under WASI
or CLI environments, call `exit()` from the `zena:cli` library rather than returning
from `main`:

```zena
import { exit, ExitCode } from 'zena:cli';

export function main(): void {
  if (!checkPrerequisites()) {
    exit(ExitCode.Failure);
  }
}
```

`main` can also be declared as an exported variable bound to an arrow function:

```zena
export let main = (): i32 => {
  return 0;
};
```

### Async main

An entry function can be declared with `async`, returning a `Future<T>`:

```zena
export async function main(): Future<void> {
  console.log('Starting application...');
  let config = await loadConfig('config.json');
  await runServer(config);
}
```

When `main()` is asynchronous, the runtime enters the event loop and drives the
returned `Future` and its microtasks to completion before host execution ends.

## Imports and exports

Libraries exchange declarations using `import` and `export` statements.

### Named imports

Specific symbols are imported by name within braces:

```zena
import { Map, Set } from 'zena:collections';
import { Point } from './geometry.zena';
```

Imported names can be renamed at the import site using `as`:

```zena
import { StringBuilder as SB } from 'zena:core';

let builder = new SB();
```

Zena also supports the `from ... import` inverted syntax:

```zena
from 'zena:collections' import { Map, Set };
```

Imported variables are read-only in the importing library, but reflect live
updates if the exporting library mutates an exported `var`.

### Namespace imports

An entire library can be imported under a single namespace identifier using
`import * as`:

```zena
import * as math from 'zena:math';

let result = math.min(10, 20);
```

In Zena, namespace imports are compiled as structural record values
(`RecordType`). The imported identifier `math` is a read-only variable whose
record fields are the exported values of the target library. Because namespace
imports are first-class records, they can be stored in variables, passed to
functions, and destructured:

```zena
let { min, max } = math;
```

### Exports

Declarations are exported inline by prefixing the declaration with `export`:

```zena
export let timeout = 5000;
export var activeConnections = 0;

export function connect(): void {
  activeConnections += 1;
}

export class Client {
  id: i32;
  new(this.id);
}

export type ID = i64;
```

Existing declarations can also be exported with an export clause:

```zena
let version = 1;
let internalName = "engine";

export { version, internalName as name };
```

### Re-exports

Named symbols can be re-exported directly from another library:

```zena
export { Point, distance } from './geometry.zena';
export { Formatter as PrettyPrinter } from './format.zena';
```

All public exports from another library can be aggregated and re-exported using
`export * from`:

```zena
export * from './types.zena';
export * from './errors.zena';
```

If two libraries re-exported via `export *` declare an export with the same
name, referencing that ambiguous name from the re-exporting library is a
compile-time error.

## Host imports

External functions provided by the host environment (such as JavaScript or a
WASI interface) are declared using `declare function` paired with the
`@external` decorator:

```zena
@external("env", "readTimestamp")
declare function readTimestamp(): i64;

@external("wasi:clocks/monotonic-clock@0.3.0", "now")
declare function now(): u64;
```

The `@external` decorator takes two arguments: the WebAssembly import module
name and the field name within that module. On a core-module target (`core`,
`js`, `zena-js`) the module name is a core import namespace such as `env`; on a
component target (`component`, `zena-component`) it names a WIT interface. Host
declarations omit the function body and compile directly to WebAssembly
function imports.

## Library resolution

The compiler resolves import specifiers to canonical libraries according to
three formats:

1. **Relative specifiers**: Begin with `./` or `../`. The compiler resolves the
   path relative to the directory of the importing library on disk. Relative
   imports are used between libraries within the same package.
2. **Standard library specifiers**: Begin with `zena:` (such as `zena:core`,
   `zena:collections`, `zena:math`). These resolve against the standard library
   manifest shipped with the compiler.
3. **Package specifiers**: Follow the format `package/library` or
   `scope:package/library` (such as `compiler/parser` or
   `acme:ui/components`). The compiler resolves the package name through
   the importing package's dependencies, which its `zena-package.json`
   lists. A `:` before any `/` ends the scope, and the first `/` after it
   ends the package's name. A package's name alone, such as `acme:ui`,
   imports its main library: `main.zena`, or the library the package's
   manifest names in `main`.

The resolver normalizes all paths to a canonical identity. Every library is
loaded, parsed, and checked exactly once, ensuring that types originating from
the same file have identical identity throughout the program.

Circular dependencies between libraries are supported. Mutual dependencies are
resolved across compilation units before code generation.

## Packages and manifests

A package is a directory of libraries with a `zena-package.json`. The
manifest gives the package's name, the libraries other packages may import,
and the packages its own libraries import, each under a local name of the
package's choosing.

```json
{
  "name": "parser",
  "exports": {
    "ast": {},
    "scanner": {"path": "lexer/scanner.zena"},
    "console": {
      "virtual": {
        "js": "console/none.zena",
        "zena-js": "console/js.zena",
        "component": "console/component.zena",
        "zena-component": "console/component.zena"
      }
    }
  },
  "dependencies": {
    "utils": {"path": "../utils"},
    "router": {"did": "did:plc:routerrouterrouterrouter", "version": "1.4.2"},
    "wasi-clocks": {"wit": "./wit/clocks"}
  }
}
```

- `exports`: The libraries other packages can import as `name:library`.
  Without it, every `.zena` library under the package's directory can be.
  With it, libraries not listed are private to the package, which reaches
  them by relative paths.
  - `path`: Overrides the entry file for a library, relative to the
    package's directory.
  - `virtual`: Target-conditional mapping. Selects different library files
    based on the compilation target (`core`, `js`, `zena-js`, `component`, or
    `zena-component`).
- `dependencies`: Each one is one of three kinds:
  - **A package on disk**, `{"path": "../utils"}`, a directory with a
    `zena-package.json` of its own.
  - **A published package**, by DID and the lowest version needed. `zena pkg add`
    writes these, and the versions chosen are pinned in `zena-lock.json`.
  - **A WIT-backed package**, `{"wit": "./path"}`. The compiler synthesizes
    declarations directly from the WebAssembly Component Model WIT
    definitions.

A package can import its own libraries by its own name, the standard library
as `zena` and the WIT packages it carries (`wasi`), and the packages it lists.

Several packages developed together form a workspace: the manifest at its
root lists their directories under `workspace`, as in
`{"workspace": {"packages": ["packages/*"]}}`, and the workspace has one
`zena-lock.json`.

## Initialization order

When a Zena program is compiled, the compiler computes a topological sort of all
reachable libraries based on their import dependencies:

1. If library `A` imports library `B`, library `B` is ordered before library `A`.
2. Top-level variables in each library evaluate in lexical declaration order.
3. Once all dependency libraries have completed initialization, the main library
   initializes and invokes `main()`.

In the presence of circular dependencies, the compiler breaks the cycle at an
arbitrary link in the cycle. Top-level variables should not depend on
uninitialized state from circular imports during library instantiation.

## WebAssembly representation

A Zena program compiles all reachable libraries into a single WebAssembly module:

- **Top-level variables**: Library-level variables compile to WebAssembly
  globals (`global`). Immutable variables (`let`) with constant initializers
  become immutable globals. Variables with non-constant expressions initialize
  during module startup inside a synthetic start function.
- **Top-level functions**: Emitted as WebAssembly functions (`func`) with
  mangled internal names reflecting their canonical library path.
- **Host imports**: Lower to WebAssembly import entries:
  `(import "module" "field" (func ...))`.
- **Namespace imports**: Compiled into WebAssembly GC struct instances whose
  fields store function references and global values.
- **Dead code elimination**: The compiler analyzes reachability across all
  libraries starting from `main()` and exported declarations, discarding unused
  functions, classes, and variables from the emitted WebAssembly binary.
- **Entry export**: The entry function is exported from the WebAssembly module
  as `(export "main" (func $main))`.
