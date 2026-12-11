## zenafx

### Fixed

- `CodeEditor` clicks and pointer drags now hit-test the shaped `Text` node
  directly (removing the dynamic slot wrapper that caused `CODE_TEXT_BFS = 1` to
  query an empty slot node and always return offset `0`), add vertical and
  horizontal scroll offsets when mapping pointer coordinates, focus and sync
  host selection immediately on pointer press, and scroll to keep the active
  caret visible.
