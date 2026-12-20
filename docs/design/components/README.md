# Component Model & WASI Design Docs

Design documents for Zena's WebAssembly Component Model and WASI 0.3 support:
WIT parsing and encoding, WIT-typed module synthesis, binary component emission,
async exports, runtime extension loading, and authoring workflows.

Zena targets WASI 0.3 exclusively through components (Preview 1 was removed and
Preview 2 was skipped because its blocking calls stall the async event loop).
The standard library vendors the WASI 0.3 WIT definitions under
`packages/stdlib/zena/wit/`, and target-virtualized modules (`zena:console`,
`zena:cli`, `zena:fs`, `zena:time`, `zena:random`, `zena:fetch`, `zena:http`,
`zena:wasi`) bind directly to synthesized WIT modules.

## Documents

| Document                                         | Scope                                                                                                                                                                                                                                                               |
| ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [wit-interop.md](./wit-interop.md)               | WIT-typed module synthesis, WIT → Zena type mapping, resource lifetime (`Own`/`Borrow`/`Unmanaged`/`ResourceCell`/`ResourceTable`), `Result` representation, and browser `wasm:js/*` conventions (`[get]`/`[set]`, `@external-id`, member pruning, `wasm:js/cast`). |
| [emission.md](./emission.md)                     | Native component binary encoding (`component-emitter.zena`), core module layout (runtime memory module, destructor shim/fixup), canonical ABI lifting/lowering, `zena:console` over WASI 0.3 `stream<u8>`, and async timers/entry.                                  |
| [async-exports.md](./async-exports.md)           | Concurrent async exports, per-task waitable sets, microtask checkpoints, and `.component-entry.zena` export wrapper modules.                                                                                                                                        |
| [authoring.md](./authoring.md)                   | WIT-first vs. Zena-first workflows, authored vs. synthesized declarations, explicit export binding, boundary type restrictions, and wrapper reduction roadmap.                                                                                                      |
| [runtime-components.md](./runtime-components.md) | Dynamic extension loading (`zena:extensions`), long-lived component instances, plugin kinds, resource proxies, and isolation in `zena-runtime`.                                                                                                                     |
| [wit-parser.md](./wit-parser.md)                 | WIT lexer, parser, resolver, and component type encoder (`packages/wit-parser`).                                                                                                                                                                                    |

## Related

- [targets.md](../targets.md) — Authoritative definition of Zena's five compilation targets (`core`, `js`, `zena-js`, `component`, `zena-component`) and capability flags.
- [ownership.md](../ownership.md) — Unified resource-management model (`resource class`, `Own`, `Borrow`, `Unmanaged`, `ResourceCell`).
