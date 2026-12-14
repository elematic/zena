# Custom Descriptors V8 Benchmark Harness

Compares Zena's standard WasmGC output against `--custom-descriptors` on V8
(Node.js 26+ with `--experimental-wasm-custom-descriptors`).

## Running

Build the CLI once (`./target/release/zena build ./packages/cli:build`), then
run the harness:

```bash
node --expose-gc --experimental-wasm-custom-descriptors \
  benchmarks/custom-descriptors/bench-v8.mjs --build
```

Omit `--build` on subsequent runs to reuse the `.wasm` binaries in `out/`.

## What It Measures

1. **Binary size breakdown (`lsp.wasm`)**: Per-section byte counts (type,
   global, code, total, gzip) for Zena's self-hosted compiler and language
   service (`packages/language-service/src/lsp.zena`, `-O2 -t zena-js`).
2. **V8 module compile time**: Median of 15 `new WebAssembly.Module(...)` calls
   on `lsp.wasm`.
3. **Compiler macro-benchmark**: Cold type-check (including stdlib), median
   `compileToWasm` latency, and post-GC live V8 heap (`used_heap_size`) for
   `lsp.wasm` in isolated Node processes.
4. **Polymorphic virtual dispatch and heap density (`virtual-dispatch.zena`)**:
   Allocates 400,000 live 1–2 field instances across 4 subclasses of `Node` and
   runs 10,000,000 virtual calls in isolated Node processes.
5. **Standard workloads (`benchmarks/workloads/*`)**: Round-robin median of 15
   runs across 10 workloads (`-O2 -t core`).
