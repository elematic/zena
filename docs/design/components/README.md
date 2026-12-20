# Component Model Design Docs

Design documents for Zena's WebAssembly Component Model support, WIT interop,
binary component emission, async exports, and authoring model.

## Documents

| Document                               | Scope                                                                                                                                                                                                                                                             |
| -------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| [wit-interop.md](./wit-interop.md)     | WIT-typed module synthesis, WIT → Zena type mapping, resource lifetime (`Own`/`Borrow`/`Unmanaged`/`ResourceCell`/`ResourceTable`), browser `wasm:js/*` conventions (`[get]`/`[set]`, `@external-id`, member pruning, `wasm:js/cast`), and parser/resolver notes. |
| [emission.md](./emission.md)           | Native component binary encoding (`component-emitter.zena`), core module layout (runtime memory module, destructor shim/fixup), canonical ABI lifting/lowering, and async timers/entry.                                                                           |
| [async-exports.md](./async-exports.md) | Concurrent async exports, per-task waitable sets, microtask checkpoints, and `.component-entry.zena` export wrapper modules.                                                                                                                                      |
| [authoring.md](./authoring.md)         | WIT-first vs. Zena-first workflows, authored vs. synthesized declarations, explicit export binding, boundary type restrictions, and wrapper reduction roadmap.                                                                                                    |

## Related

- [targets.md](../targets.md) — Authoritative definition of Zena's five compilation targets (`core`, `js`, `zena-js`, `component`, `zena-component`) and capability flags.
- [ownership.md](../ownership.md) — Unified resource-management model (`resource class`, `Own`, `Borrow`, `Unmanaged`, `ResourceCell`).
- [runtime-components.md](../runtime-components.md) — Dynamic extension loading (`zena:extensions`).
- [wit-parser.md](../wit-parser.md) — WIT lexer, parser, resolver, and component type encoder (`packages/wit-parser`).
- [wasi.md](../wasi.md) — Earlier WASI overview (largely superseded by these documents).
