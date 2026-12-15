## compiler

### Fixed

- A class or function specialized at a record type could fail to compile with "instantiation was not materialized" or a missing specialization, depending on the record's field names. The compiler named the record type by its fields in hash-map order, and two copies of one record type could list them in different orders. The fields are now listed sorted.
