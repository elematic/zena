## zenafx

### Fixed

- `TextArea` now subscribes to `watchScroll` so wheel scrolling updates its
  tracked scroll offset, guards degenerate caret rects and negative offsets in
  `#revealCaret`, and resets scroll when cleared.
- `Link` now supports middle-click and `Shift+click`/`Shift+Enter` for `newTab`,
  and suppresses activation when the pointer drags more than 6 px before
  release.
- `ListItem` bodies (`listItemBodyStyle`) now set `shrink: 1.0` and
  `minWidth: px(0.0)` so list content wraps inside narrow containers.
