## zenafx

### Changed

- `Painter` tracks the physical-pixel `last_damage_rect()` modified by each
  draw call (`None` on a clean cache hit).
- `zenafx-web` compiles `zenafx_web_engine.wasm` with `opt-level = 3` and
  Wasm SIMD128 (`-C target-feature=+simd128`), avoids per-frame
  unpremultiplication on opaque backgrounds and clean cache hits, defaults
  `ZenaFxCanvasSurface` to WebGPU with automatic Canvas 2D fallback, skips
  presenting on clean cache hits, uploads only damaged sub-rects on WebGPU and
  Canvas 2D (with zero-copy `ImageData`), and debounces ARIA mirror sync off
  the synchronous `requestAnimationFrame` path while skipping unchanged frames.
