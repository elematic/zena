## zenafx

### Added

- Spans. A flow container inside a flow container is a span: its texts are part of the lines of the container round it, to any depth, and it is one node for all of them. The pointer over any of its texts is over the span, so it can be hovered, pressed, focused and listened to, and its fill and outline are drawn for each line it is on. A link that holds a bold word is one span. Until now such a child was not shown.

### Fixed

- A flow container's text was no longer drawn once its own fill changed, as when a paragraph has a hovered background.
- A text taken out of a flow container and put in a row or a column is shaped by itself again. It was left with no size.
- A selection that ran past the end of a line was drawn one space too wide when the line had been broken at a space.
