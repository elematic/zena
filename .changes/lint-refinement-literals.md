## lint

### Fixed

- `unnecessary-annotation` no longer removes an annotation that makes a
  literal a refinement type, as in `let host: NonEmpty = 'localhost'` and
  `var port: Port = 80`.
- `unnecessary-cast` no longer removes the cast of a literal to a
  refinement type, as in `'localhost' as NonEmpty`.
