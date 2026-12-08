## compiler

### Fixed

- Fields typed as nullable unions of late-registered generic classes or
  interfaces (such as `HashMap<String, SourceLocation> | null` in
  `zena:json`) are now re-resolved from `structref` once reachability
  discovery settles, fixing ZIR receiver-conformance failures in methods
  that narrow those fields.
