## compiler

### Changed

- The standard library's `Map` and `Set` interfaces no longer declare their lookups `readonly`, so a class that implements one may count its lookups or fill a cache in `get`. The classes declare it: `[]`, `get`, `getOr`, `getOption` and `has` of `HashMap` and `OrderedMap`, and `[]` and `has` of `HashSet` and `OrderedHashSet`. A `static` condition or a `readonly` function that looks a value up through `Map` or `Set` is now an error; it takes the class, or an interface that extends `Map` and restates the lookups as `readonly`. `Array` is as it was.
- The error for a call through an interface that makes no promise says so: `it calls 'has' through the interface 'Map', which does not declare 'has' 'readonly'`.
