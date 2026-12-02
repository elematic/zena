# Website Context (For AI Agents)

`packages/website` builds `zena-lang.dev` with Eleventy (`eleventy.config.js`),
serving static HTML/CSS/JS alongside interactive playgrounds from
`packages/website-client` and `packages/playground`.

## Layout

- `src/index.md` & `src/css/home.css` — home page (hero, News section, feature
  cards, install block, Beyond TypeScript, embedded examples, project status).
- `src/blog/posts/*.md` — blog posts (permalink `/blog/YYYY/MM/<slug>/`,
  configured in `src/blog/posts/posts.json`).
- `src/_layouts/base.njk` — page shell and Open Graph / Twitter social card
  `<meta>` tags.
- `src/_includes/` — reusable Nunjucks partials (navigation, playground example
  sets such as `playground-examples.njk` and `aoc-2026-puzzles.njk`).
- `src/public/` — static files copied verbatim to `_site/` (images live under
  `src/public/images/`).

## Rules

- **Social-card images (`og:image` / `twitter:image`) must resolve to raster
  formats (`PNG`, `JPEG`, or `WebP`), never `.svg`.** Link-card scrapers
  (Bluesky, Twitter/X, Slack, Discord, LinkedIn) ignore `image/svg+xml`. Keep
  custom SVG hero illustrations under `src/public/images/blog/` as `.svg` so the
  site serves crisp vector art on the page; `src/_layouts/base.njk` runs
  `heroImage` through the `socialImage` filter in `eleventy.config.js`
  (`lib/social-images.js`), which rewrites local `.svg` paths to `.png` in
  `og:image` / `twitter:image` and rasterizes them to `_site/` at 1200px wide
  during the Eleventy build using `@resvg/resvg-wasm` and the workspace's
  vendored Open Sans + DejaVu Sans Mono fonts. Do not use external `.svg` URLs
  for hero images, and keep custom SVG text on `sans-serif` / `monospace`
  fallbacks so build-time rasterization renders cleanly.
- **No blank lines inside raw HTML blocks in Markdown files** (especially
  `src/index.md`): Markdown ends an HTML block at the first blank line and
  parses subsequent lines as Markdown.
- **Run `./packages/website:build` and `./packages/website:test`** after
  editing pages, layouts, includes, or CSS.
