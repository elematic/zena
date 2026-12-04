## zenafx

### Added

- Per-node `scale` transform (`OwnBox.scale`, `HostElement.scale`, `StyleProps.scale`, `scaleProp`, `BuiltinProperty::Scale`, `Command::PushTransform` / `Command::PopTransform`) preserving `1x` design layout while scaling painted quads, text glyphs, vector graphics, images, borders, shadows, clips, and inverse pointer hit-testing/local event coordinates.
- Queryable computed layout/box-model metrics (`RenderCore::node_metrics` / `readNodeMetrics(node, relativeTo?)`) and shaped Parley font/line metrics (`TextEngine::text_metrics` / `RenderCore::text_metrics` / `readTextMetrics(node)`), plus non-visual `mark` tags and non-owning `NodeRef` traversal (`nodeRef`, `nodeChildren`, `findNodes`, `findNodesByMark`).
- Forced interaction pseudo-states (`hovered`, `pressed`, `focused`) via `setState` and `setForcedStates(root, states, subtree)` across `zenafx-platform`, `zenafx`, `zenafx-web`, and `zenafx-ui`.
- Side-specific border color style property keys (`borderTopColorProp`, `borderRightColorProp`, `borderBottomColorProp`, `borderLeftColorProp`) and `createSystemTheme(options?)` for reactive system themes with custom accents and densities.

### Fixed

- Accumulated ancestor `scale` onto descendant nodes in `RenderCore::node_metrics` and flushed pending layout/scale state via `RenderCore::ensure_layout` before `get-node-metrics` / `get-text-metrics` queries.

- Painted uniform rounded borders and external `outline` focus rings as exact filled rings with tighter `0.01` flattening tolerance in `zenafx-render`, eliminating stroke-join corner gaps and notches at `1x` and `2x`, and expanded per-side border miter polygons past corner radii so rounded corners and single-side rounded caps render smoothly.
- Centered `Button`, `ToggleButton`, and `SegmentedControl` labels vertically across `Compact`, `Comfortable`, and `Spacious` densities by dropping vertical box padding inside fixed-height controls, dropped double-alpha translucent borders on resting/hovered/disabled `ButtonVariant.Subtle`, and removed `Overflow.Hidden` clipping from `ButtonGroup`.
- Refined `Tabs` active border colors (`borderBottomColorProp` / `borderTopColorProp` + `borderRightColorProp`), balanced vertical label padding, added `focusRingStyle` to `Document` close buttons, and set `outlineOffset: -2.0` on focused `Document` tabs.
