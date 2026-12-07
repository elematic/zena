## language-service

### Fixed

- Member completions expose getter/setter pairs under their source names as `Property` items, match prefixes against those names, hide `#` private members outside their declaring class, and skip operators, symbol keys, and mixin-scoped storage keys (#1482).

## vscode-zena

### Fixed

- Map LSP `CompletionItemKind.Property` (`10`) explicitly to `vscode.CompletionItemKind.Property`.
