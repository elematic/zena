## zenafx

### Fixed

- Wheel events over inline flow children (such as links and code spans inside
  paragraphs) now walk up to the enclosing scroll container instead of stopping
  when the inline span has no layout `reaches` entry.
- Diagonal wheel scrolls across nested orthogonal scroll containers now consume
  each moved axis independently and propagate the remaining axis to ancestors.
- Text geometry queries (`text-index-at`, `text-caret-rect`, `text-range-rects`,
  and `text-move-line`) now break unbroken lines at the node's last known
  content width before answering, avoiding degenerate zero-height rects
  immediately after `SetContent`.
