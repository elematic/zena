## codemirror

### Fixed

- Check active string and template-literal state before matching `//` and `/*`
  comments in `zenaLanguage`, so strings containing `//` or `/*` (such as URLs)
  stay highlighted as strings.
