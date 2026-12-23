## wit-parser

### Fixed

- The component encoder failed with `type 'end' is not declared in this interface` for an interface where a type holds a resource and a method of that resource names the type, when the type is declared before the resource: a `variant end { sender(sender) }` and a `sender` with `send: func(ends: list<end>)`, for example. The resource's functions are now encoded after the type that led to the resource.

## compiler

### Fixed

- A build against a WIT interface of that shape failed with the same error.
