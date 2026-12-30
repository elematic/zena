## lint

### Fixed

- `unnecessary-annotation` no longer reports a return type that is a
  refinement type, such as `(text: String): NonNegative => text.utf8.length`.
  Without the annotation the function returns the type before `where`,
  an `i32` here, so `zena lint --fix` changed the function's type
  wherever the program still type-checked.
