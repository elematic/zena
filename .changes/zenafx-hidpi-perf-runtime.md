## zenafx

### Added

- Exposed `is-mac` on `HostEnv` and `HostAttribute::IsMac` (defaulting to `cfg!(target_os = "macos")` natively and platform detection on web, overridable in `DriverSession` and `TestHost`), along with `isMac` and `hostIsMac()` in `zenafx-ui`.

### Fixed

- Moved HiDPI scaling from `TextEngine` glyph shaping into `Painter` (`set_scale` transform, tile rasterization, dirty rects, and scroll blits) so layout runs in logical DIPs across `winit`, headless driver, and `zenafx-web` without oversized text or layout distortion.
- Eliminated full-tree style resolution fallbacks on `hasWithinRule`, `dropNode`, and `defineStylesheet`, removed per-property `HashMap` allocations in `getResolved` and empty-map allocations in `resolveNodeAndSubtree`, fast-skipped unstyled property resolution in `materializeBuiltins`, and indexed style watchers by node ID.
- Disposed detached overlay nodes on `OverlayHandle.close()` and auto-dismissed orphaned anchored overlays in `RenderCore` when their anchor node is removed or detached from the active tree.
