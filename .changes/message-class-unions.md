## compiler

### Added

- A worker message can hold a union of classes, such as `Start | Stop`, also with text or `null` among its members (`Stop | String`, `'none' | Stop | null`). A union whose members are all text, `'read' | 'write'`, is written as a `String`.
