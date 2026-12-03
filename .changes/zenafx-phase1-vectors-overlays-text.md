## zenafx

### Added

- Phase 1D retained `VectorGraphic` (SVG `path-data` and typed `path-cmd` lists, `CurrentColor` inheritance, fill rules, and strokes) and decoded `ImageContent` (`create-image`, `drop-image`, `image-size`, `ImageFit`, rounded clips, and intrinsic layout sizing) exposed across `zenafx:core/render`, `zenafx-render`, `platform.wasm`, `zenafx-ui` (`Vector`, `Image`), and `zenafx-web`.
- Phase 1C detached top-layer overlays (`show-overlay`, `hide-overlay`) with `OverlayTier` stacking, modal scrim hit-blocking, outside-click and `Escape` dismissal streams, and viewport-constrained anchor placement (`Placement`, `mainOffset`, `crossOffset`, `flip`, `shift`) exposed via `View.showOverlay` / `View.showAnchoredOverlay` / `OverlayHandle`.
- Phase 1A/1B decomposed text editing and interactive `Flow` spans: single-node inline `TextSpan`s, `RangeDecoration`s (background, border, and solid/dashed/wavy underlines), multi-caret `TextCaret`s (`Bar`, `Block`, `Underline`), text geometry queries (`textIndexAt`, `textCaretRect`, `textRangeRects`, `textMoveLine`, `textWordBounds`), and focusable pointer-interactive `Flow` inline text children with full `zenafx-web` engine and Canonical ABI parity.
