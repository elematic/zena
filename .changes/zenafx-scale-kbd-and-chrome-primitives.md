## zenafx

### Added

- Generic string key-value node metadata attributes (`attrs`, `nodeAttrs`, `findNodesByAttr`, `readNodeAttr`, `readNodeAttrs`, `NodeRef.attr`, `NodeRef.attrs`) in `zenafx-ui/ui` for `@ui` host elements and `View` roots with automatic `unmount()` cleanup.
- Optional `tickLabels` and `tallTicks` properties on `Slider` (`zenafx-ui/views/controls/slider`), rendering rail-anchored notch ticks and aligned stop labels.

### Changed

- Updated `zenafx-ui` type scale (`fontSizeXs` 12px, `fontSizeSm` 14px, `fontSizeMd` 16px, `fontSizeLg` 18px, `fontSizeXl` 22px, `fontSize2xl` 26px, `fontSize3xl` 34px) and `Compact`/`Comfortable`/`Spacious` density control dimensions to match desktop browser proportions (`16px` body text).
- Switched `Kbd` text styling to a sans-serif UI stack (`ui-sans-serif, system-ui, sans-serif`) for native shortcut symbol proportions.

### Fixed

- Parsed comma-separated CSS font-family lists in `zenafx-render` `TextEngine::font_family` and appended generic and symbol fallback families (`ui-sans-serif`, `system-ui`, `sans-serif`, `monospace`, `Apple Symbols`, `DejaVu Sans`, `DejaVu Sans Mono`, `Noto Sans Symbols`, `Noto Sans Symbols 2`, `Segoe UI Symbol`) so macOS modifier and navigation glyphs fall back across installed fonts.
- Deferred bordered container border drawing in `zenafx-render` `Painter` until the matching `PopClip` closes clipped descendants, preserving crisp bottom and corner borders inside `Overflow::Hidden` and `Overflow::Scroll` containers without double-blending or changing emitted commands.
