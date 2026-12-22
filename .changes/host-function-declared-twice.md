## compiler

### Fixed

- A program in which two libraries declare the same host function with
  `@external` now builds a component that runs: the module imports the
  function once. Before, the runtime refused the component ("duplicate
  import name"). Declarations of one function that differ in their
  parameters, result or options are a compile error on the component
  targets.
