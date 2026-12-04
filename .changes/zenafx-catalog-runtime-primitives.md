## zenafx

### Added

- Per-node `scale` transform (`OwnBox.scale`, `HostElement.scale`, `StyleProps.scale`, `scaleProp`, `BuiltinProperty::Scale`, `Command::PushTransform` / `Command::PopTransform`) preserving `1x` design layout while scaling painted quads, text glyphs, vector graphics, images, borders, shadows, clips, and inverse pointer hit-testing/local event coordinates.
- Queryable computed layout/box-model metrics (`RenderCore::node_metrics` / `readNodeMetrics(node, relativeTo?)`) and shaped Parley font/line metrics (`TextEngine::text_metrics` / `RenderCore::text_metrics` / `readTextMetrics(node)`), plus non-visual `mark` tags and non-owning `NodeRef` traversal (`nodeRef`, `nodeChildren`, `findNodes`, `findNodesByMark`).
- Forced interaction pseudo-states (`hovered`, `pressed`, `focused`) via `setState` and `setForcedStates(root, states, subtree)` across `zenafx-platform`, `zenafx`, `zenafx-web`, and `zenafx-ui`.
