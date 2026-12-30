## compiler

### Fixed

- Include symbol/type ids in overload signature keys so overloads taking same-named classes, interfaces, enums, or type aliases from different libraries do not collide (#2084).
- Select the matching overload and instantiate generic type arguments when an overloaded function is used as a value where a function type is expected (#2036).
- Rank generic overloads with equivalent instantiated forms by declared parameter shape specificity, reporting ambiguity only when neither is strictly more specific (#2024).
