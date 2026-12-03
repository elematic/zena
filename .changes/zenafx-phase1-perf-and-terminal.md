## zenafx

### Changed

- Phase 1G retained incremental layout and paint caching plus `TerminalView` single-node virtualization:
  - Added `RetainedLayout` in `zenafx-render/src/layout.rs` and wired incremental dirty tracking into `RenderCore` (`packages/zenafx-render/src/core.rs`), keeping `taffy::NodeId` mappings across frames and skipping clean subtrees and redundant overlay/scroll solves.
  - Added `PaintBackend`, `ScrollBlit`, run-version tracking (`TextEngine::run_version`), and `Painter` snapshot dirty-rect tile rasterization + vertical scroll-blit caching in `zenafx-render/src/paint.rs` and `text.rs`.
  - Migrated `TerminalView` (`packages/zenafx-ui/src/terminal.zena`) from nested per-span `Box`+`Text` (`TerminalSpanView`) trees to single-node `Text` rows with inline `TextSpan`s and `RangeDecoration`s plus `O(viewport rows)` row virtualization.
