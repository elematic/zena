## compiler

### Added

- `zena:worker`: a message can hold a record with optional fields, such as `{host: String, port?: i32}`. A field that is absent arrives absent. `channel<Server>()` and `encode(writer, server)` compile for such a record, where they were an error before.
