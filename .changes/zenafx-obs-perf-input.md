## zenafx

### Added

- Structured observability endpoints and telemetry in `zfx driver` and
  `zfx screenshot`: per-frame `pointer_style_us`, `draw_style_us`, `commit_us`,
  `style_nodes_visited`, `render_ops`, `dirty_rects`, `scroll_blits`,
  `damage_px`, `tile_reallocs`, `paint_cache_hits`, `watcher_updates`,
  `wit_calls_frame`, `platform_gc_heap_bytes`, `app_gc_heap_bytes`, and
  `rss_kb`; `GET /perf/history` (512-frame ring buffer and `p50`/`p95`/`p99`/`max`
  summaries), `POST /perf/reset`, `GET /state`, `POST /input/batch`,
  `settle: false` on `/wheel` and `/pointer`, and `--perf-json <path>` on
  `zfx screenshot` and `zfx drive`.
- Host-level scrollbar interaction in `RenderCore` (shared by native `zfx` and
  `zenafx-web`): thumb drag, track jump-scroll, pointer event consumption so
  scrollbar drags leave underlying text selection untouched, default hover
  cursor, and wider higher-contrast hover and active thumb rendering.

### Changed

- `RenderCore::draw` quantizes painted scroll offsets to physical pixels and
  emits explicit `ScrollBlit` hints with per-command scroller tags, and
  `Painter::draw_with_scrollers_timed` (wired through native `zfx` and
  `zenafx-web`) blits vertical scroll regions across fragmented nested clips,
  HiDPI `.5` logical deltas, touching sibling panes, shared-clip container
  backgrounds, and overlay scrollbar thumbs while pooling 64px-bucketed scratch
  tiles.
- `zenafx-platform` evaluates property and condition watchers directly on
  scroll and size core events when no style rule depends on them, prunes
  unchanged-inheritance child recursion in `resolveNodeAndSubtree`, and
  deduplicates identical flat rule sets by canonical content key.
- `ScrollView` registers `watchScroll` lazily when `onScroll`, `scrollY`, or
  `scrollReachY` is used.
- `surface.rs` coalesces consecutive wheel deltas before redraw, releases the
  platform lock before Vello CPU rasterization, and reserves 16 MB initial GC
  heaps for platform and app Wasmtime stores.

### Fixed

- Clicking inside an editable `TextArea` (unscrolled, scrolled, or under rapid
  pointer-down/pointer-up sequences) no longer jumps the caret or scroll offset
  to EOF, double-paints host selection over guest carets, or leaves pointer
  capture stuck in a drag state.
