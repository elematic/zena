## compiler

### Changed

- Reduced compile times by skipping redundant work in reachability analysis (type discovery, member specialization, instantiation-site and literal visits, and slot-key tracking), flow-analysis joins, inliner caller tables, copy-coalescing liveness, and short string literal interning.
