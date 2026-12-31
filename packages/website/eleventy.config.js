import {createRequire} from 'node:module';
import fs from 'node:fs/promises';
import * as esbuild from 'esbuild';
import MarkdownIt from 'markdown-it';
import {createZenaHighlighter, renderCodeBlock} from './lib/highlight.js';
import {configureMarkdown} from './lib/markdown.js';
import {writeSearchIndex} from './lib/search-index.js';
import {compressSite} from './lib/compress.js';
import {
  localSvgSocialPath,
  rasterizeSocialImages,
  socialImageUrlPath,
} from './lib/social-images.js';
import {writeShellStdlibManifest} from './lib/shell-stdlib.js';
import {writeZenaFxUiManifest} from './lib/zenafx-ui-manifest.js';
import {extractOutline} from './lib/toc.js';
import {containsActive, flattenSidebar, sidebarFor} from './lib/sidebar.js';
import {
  escapeXml,
  getNewestDate,
  htmlToAbsoluteUrls,
  isoDateTime,
} from './lib/feed.js';

const require = createRequire(import.meta.url);

const CLIENT_ENTRY = require.resolve('@zena-lang/website-client');
const CSS_ENTRY = './src/css/index.css';
// The playground starts this with `new URL('./worker/compiler-worker.js',
// import.meta.url)`, so it has to land next to the client bundle in `js/`.
const WORKER_ENTRY = require.resolve('@zena-lang/playground/worker');
const SW_ENTRY = require.resolve('@zena-lang/playground/service-worker');
const SW_PROXY_ENTRY =
  require.resolve('@zena-lang/playground/service-worker-proxy');
const RUNTIME_ENTRY = require.resolve('@zena-lang/runtime');
const WEB_UI_ENTRY = require.resolve('@zena-lang/wasm-web-ui');
const LIT_HTML_ENTRY = require.resolve('lit-html');

/** Held across rebuilds so esbuild's watcher is started exactly once. */
let assetContext;

/**
 * esbuild plugin to handle CSS imports with `with { type: 'css' }` attributes,
 * outputting Constructable CSSStyleSheets for web components.
 */
const cssTypeAttributePlugin = {
  name: 'css-type-attribute',
  setup(build) {
    build.onLoad({filter: /\.css$/}, async (args) => {
      // Only intercept JS imports using `with { type: 'css' }`
      if (args.with?.type !== 'css') {
        return null;
      }
      const cssText = await fs.readFile(args.path, 'utf8');
      return {
        contents: `
          const sheet = new CSSStyleSheet();
          sheet.replaceSync(${JSON.stringify(cssText)});
          export default sheet;
        `,
        loader: 'js',
      };
    });
  },
};

/**
 * Bundles the Lit client and the stylesheet straight into `_site`.
 *
 * In watch/serve mode esbuild watches its own input graph. It has to: the
 * client lives in a sibling package, and registering that as an Eleventy watch
 * target moves chokidar's watch root up to `packages/`, after which every
 * "File changed" path Eleventy reports is prefixed (`./website/src/…`) and no
 * longer matches the `./src/…` keys in its template registry. Eleventy then
 * invalidates nothing, rebuilds every page, and re-renders all of them from a
 * cache seeded at startup — so the site silently stops updating.
 *
 * Keep every Eleventy watch target inside this package.
 */
const bundleAssets = async () => {
  const isProduction = process.env.NODE_ENV === 'production';
  const isWatching = process.env.ELEVENTY_RUN_MODE !== 'build';

  const options = {
    entryPoints: [
      {in: CLIENT_ENTRY, out: 'js/zena'},
      {in: WORKER_ENTRY, out: 'js/worker/compiler-worker'},
      {in: SW_ENTRY, out: 'sandbox/service-worker'},
      {in: SW_PROXY_ENTRY, out: 'sandbox/service-worker-proxy'},
      {in: RUNTIME_ENTRY, out: 'sandbox/vendor/zena-runtime'},
      {in: WEB_UI_ENTRY, out: 'sandbox/vendor/wasm-web-ui'},
      {in: LIT_HTML_ENTRY, out: 'sandbox/vendor/lit-html'},
      {in: './src/demos/zenafx-client.js', out: 'demos/zenafx/demo'},
      {in: '../zenafx-web/src/index.js', out: 'demos/zenafx/runtime'},
      {in: '../zenafx-web/src/cli-worker.js', out: 'demos/zenafx/cli-worker'},
      {in: './src/demos/shell-client.js', out: 'demos/shell/demo'},
      {in: '../zenafx-web/src/cli-worker.js', out: 'demos/shell/cli-worker'},
      {in: CSS_ENTRY, out: 'css/style'},
    ],
    outdir: '_site',
    bundle: true,
    format: 'esm',
    target: ['es2022', 'chrome111', 'firefox113', 'safari16.4'],
    plugins: [cssTypeAttributePlugin],
    minify: isProduction,
    sourcemap: !isProduction,
    logLevel: 'warning',
  };

  if (!isWatching) {
    await esbuild.build(options);
    return;
  }

  if (assetContext) return;
  assetContext = await esbuild.context(options);
  await assetContext.rebuild();
  await assetContext.watch();
};

export default async function (eleventyConfig) {
  const highlighter = await createZenaHighlighter();
  const svgSocialImages = new Set();

  eleventyConfig.setServerOptions({
    headers: {
      'Cross-Origin-Opener-Policy': 'same-origin',
      'Cross-Origin-Embedder-Policy': 'credentialless',
    },
  });

  /* Markdown ------------------------------------------------------------- */

  eleventyConfig.amendLibrary('md', (md) => configureMarkdown(md, highlighter));

  /* Assets --------------------------------------------------------------- */

  eleventyConfig.on('eleventy.before', async () => {
    await bundleAssets();
    const count = await writeShellStdlibManifest(
      '../stdlib/zena',
      '_site/demos/shell/stdlib.json',
    );
    console.log(`[zena] shell stdlib manifest: ${count} files`);
    const fxCount = await writeZenaFxUiManifest(
      '..',
      '_site/demos/zenafx/zenafx-ui.json',
    );
    console.log(`[zena] zenafx-ui manifest: ${fxCount} files`);
  });

  // Inside this package, so it doesn't move chokidar's watch root (see
  // bundleAssets). esbuild does the rebuild; this is what triggers the reload.
  eleventyConfig.addWatchTarget('./src/css/');
  eleventyConfig.addWatchTarget('./src/_includes/aoc-2026/');

  // esbuild owns the stylesheet tree and demo client scripts; Eleventy would
  // otherwise turn docs/scripts in there into pages.
  eleventyConfig.ignores.add('src/css/**');
  eleventyConfig.ignores.add('src/demos/zenafx-client.js');
  eleventyConfig.ignores.add('src/demos/shell-client.js');
  eleventyConfig.addWatchTarget('./src/demos/zenafx-client.js');
  eleventyConfig.addWatchTarget('./src/demos/shell-client.js');

  eleventyConfig.addPassthroughCopy({'src/public': '.'});
  // The playground resolves the compiler with `new URL('./compiler.wasm',
  // import.meta.url)`. Bundlers that understand that emit the binary
  // themselves; esbuild leaves the expression alone, so at runtime it resolves
  // against the bundle's own URL — which is why this lands in `js/`.
  eleventyConfig.addPassthroughCopy({
    '../compiler-js/compiler.wasm': 'js/compiler.wasm',
  });
  // Unlinked ZenaFX Web demo assets at `/demos/zenafx/`.
  eleventyConfig.addPassthroughCopy({
    '../zenafx-web/out/zenafx_web_engine.wasm':
      'demos/zenafx/zenafx_web_engine.wasm',
    '../zenafx/out/platform.wasm': 'demos/zenafx/platform.wasm',
    '../zenafx/out/button.wasm': 'demos/zenafx/examples/button.wasm',
    '../zenafx/out/cards.wasm': 'demos/zenafx/examples/cards.wasm',
    '../zenafx/out/counter.wasm': 'demos/zenafx/examples/counter.wasm',
    '../zenafx/out/scroll.wasm': 'demos/zenafx/examples/scroll.wasm',
    '../zenafx/out/split.wasm': 'demos/zenafx/examples/split.wasm',
    '../zenafx/out/cursors.wasm': 'demos/zenafx/examples/cursors.wasm',
    '../zenafx/out/disclosure.wasm': 'demos/zenafx/examples/disclosure.wasm',
    '../zenafx/out/input.wasm': 'demos/zenafx/examples/input.wasm',
    '../zenafx/out/selection.wasm': 'demos/zenafx/examples/selection.wasm',
    '../zenafx/out/richtext.wasm': 'demos/zenafx/examples/richtext.wasm',
    '../zenafx/out/directives.wasm': 'demos/zenafx/examples/directives.wasm',
    '../zenafx/out/styles.wasm': 'demos/zenafx/examples/styles.wasm',
    '../zenafx/out/terminal.wasm': 'demos/zenafx/examples/terminal.wasm',
    '../../node_modules/@radica/base/fonts/Open Sans/Open_Sans/OpenSans-VariableFont_wdth,wght.ttf':
      'demos/zenafx/font.ttf',
    '../zenafx-web/fonts/DejaVuSansMono.ttf': 'demos/zenafx/font-mono.ttf',
  });
  // Interactive ZenaFX Shell CLI demo assets at `/demos/shell/`.
  eleventyConfig.addPassthroughCopy({
    '../zenafx/out/shell.wasm': 'demos/shell/shell.wasm',
    '../zenafx/out/shell-bin/prompts.wasm': 'demos/shell/bin/prompts.wasm',
    '../zenafx/out/shell-bin/changes.wasm': 'demos/shell/bin/changes.wasm',
    '../zenafx/out/shell-bin/zenadoc.wasm': 'demos/shell/bin/zenadoc.wasm',
    '../zenafx/out/shell-bin/zebra.wasm': 'demos/shell/bin/zebra.wasm',
    '../cli/out/zena.wasm': 'demos/shell/bin/zena.wasm',
  });
  // Prebuilt standalone WebAssembly Component browser demos at
  // `/demos/components-web/standalone/` (paired with the live playground at
  // `/demos/components-web/`).
  eleventyConfig.addPassthroughCopy({
    '../../examples/components-web/index.html':
      'demos/components-web/standalone/index.html',
    '../../examples/components-web/style.css':
      'demos/components-web/standalone/style.css',
    '../../examples/components-web/web-host.js':
      'demos/components-web/standalone/web-host.js',
    '../../examples/components-web/hello-js/index.html':
      'demos/components-web/standalone/hello-js/index.html',
    '../../examples/components-web/hello-js/main.js':
      'demos/components-web/standalone/hello-js/main.js',
    '../../examples/components-web/hello-js/hello-js.wasm':
      'demos/components-web/standalone/hello-js/hello-js.wasm',
    '../../examples/components-web/hello-dom/index.html':
      'demos/components-web/standalone/hello-dom/index.html',
    '../../examples/components-web/hello-dom/main.js':
      'demos/components-web/standalone/hello-dom/main.js',
    '../../examples/components-web/hello-dom/hello-dom.wasm':
      'demos/components-web/standalone/hello-dom/hello-dom.wasm',
    '../../examples/components-web/dom-app/index.html':
      'demos/components-web/standalone/dom-app/index.html',
    '../../examples/components-web/dom-app/main.js':
      'demos/components-web/standalone/dom-app/main.js',
    '../../examples/components-web/dom-app/dom-app.wasm':
      'demos/components-web/standalone/dom-app/dom-app.wasm',
    '../../examples/components-web/hello-dom-native/index.html':
      'demos/components-web/standalone/hello-dom-native/index.html',
    '../../examples/components-web/hello-dom-native/main.js':
      'demos/components-web/standalone/hello-dom-native/main.js',
    '../../examples/components-web/hello-dom-native/hello-dom-native.wasm':
      'demos/components-web/standalone/hello-dom-native/hello-dom-native.wasm',
    '../../examples/components-web/hello-dom-zero-js/index.html':
      'demos/components-web/standalone/hello-dom-zero-js/index.html',
    '../../examples/components-web/hello-dom-zero-js/hello-dom-zero-js.wasm':
      'demos/components-web/standalone/hello-dom-zero-js/hello-dom-zero-js.wasm',
    '../../examples/components-web/zero-js/index.html':
      'demos/components-web/standalone/zero-js/index.html',
    '../../examples/components-web/zero-js/zero-js.wasm':
      'demos/components-web/standalone/zero-js/zero-js.wasm',
    '../../examples/components-web/templates/index.html':
      'demos/components-web/standalone/templates/index.html',
    '../../examples/components-web/templates/templates.wasm':
      'demos/components-web/standalone/templates/templates.wasm',
  });

  /* Search index & precompression ---------------------------------------- */

  eleventyConfig.on('eleventy.after', async ({dir, results}) => {
    if (svgSocialImages.size > 0) {
      const written = await rasterizeSocialImages(
        svgSocialImages,
        'src/public',
        dir.output,
      );
      console.log(`[zena] rasterized social images: ${written.length} png`);
    }
    const count = await writeSearchIndex(dir.output, results);
    console.log(`[zena] search index: ${count} sections`);
    if (process.env.ELEVENTY_RUN_MODE === 'build') {
      const compressed = await compressSite(dir.output);
      console.log(`[zena] precompressed: ${compressed} files (.br, .gz)`);
    }
  });

  /* Filters -------------------------------------------------------------- */

  /** Builds the right-hand "On this page" tree from rendered HTML. */
  eleventyConfig.addFilter('outline', extractOutline);

  /**
   * Marks a nav/sidebar entry active. `link` matches when it is the current
   * page; a `match` prefix matches anywhere in the section, which is what
   * makes "Guide" stay lit while you read any guide page.
   */
  eleventyConfig.addFilter('isActive', (url, link, match) =>
    match ? url.startsWith(match) : url === link,
  );

  eleventyConfig.addFilter('containsActive', containsActive);
  eleventyConfig.addFilter('sidebarFor', sidebarFor);
  eleventyConfig.addFilter('flattenSidebar', flattenSidebar);

  /**
   * Renders a markdown string. Used for the design docs, which are read from
   * `docs/design/` as data rather than being Eleventy templates. Its own
   * markdown-it instance, configured identically to Eleventy's.
   */
  const standaloneMarkdown = configureMarkdown(new MarkdownIt(), highlighter);
  eleventyConfig.addFilter('markdown', (content) =>
    standaloneMarkdown.render(String(content ?? '')),
  );

  /** Renders a code sample outside markdown (used by the home page). */
  eleventyConfig.addFilter('highlight', (code, lang = 'zena', label) =>
    renderCodeBlock(highlighter, String(code).trim() + '\n', lang, label),
  );

  eleventyConfig.addFilter('date', (value) =>
    new Date(value).toLocaleDateString('en-US', {
      year: 'numeric',
      month: 'long',
      day: 'numeric',
      timeZone: 'UTC',
    }),
  );

  /** Formats a date into a YYYY/MM slug for blog post URLs. */
  eleventyConfig.addFilter('dateSlug', (value) => {
    const d = new Date(value);
    const year = d.getUTCFullYear();
    const month = String(d.getUTCMonth() + 1).padStart(2, '0');
    return `${year}/${month}`;
  });

  /** Formats a date into an ISO YYYY-MM-DD string for time tags. */
  eleventyConfig.addFilter(
    'isoDate',
    (value) => new Date(value).toISOString().split('T')[0],
  );

  /**
   * Rewrites local `.svg` hero/social images to `.png` for Open Graph / Twitter
   * meta tags and queues them for rasterization during the Eleventy build.
   */
  eleventyConfig.addFilter('socialImage', (url) => {
    const svgPath = localSvgSocialPath(url);
    if (svgPath) {
      svgSocialImages.add(svgPath);
    }
    return socialImageUrlPath(url);
  });

  /** Resolves a URL to an absolute URL using the site base URL if relative. */
  eleventyConfig.addFilter(
    'absoluteUrl',
    (url, base = 'https://zena-lang.dev') => {
      if (!url) return '';
      if (url.startsWith('http://') || url.startsWith('https://')) return url;
      return new URL(url, base).toString();
    },
  );

  /** Estimates reading time for prose content. */
  eleventyConfig.addFilter('readingTime', (content) => {
    const text = String(content ?? '').replace(/<[^>]+>/g, '');
    const words = text.trim().split(/\s+/).filter(Boolean).length;
    const minutes = Math.max(1, Math.round(words / 200));
    return `${minutes} min read`;
  });

  /* Feed filters --------------------------------------------------------- */

  eleventyConfig.addFilter('htmlToAbsoluteUrls', htmlToAbsoluteUrls);
  eleventyConfig.addFilter('isoDateTime', isoDateTime);
  eleventyConfig.addFilter('getNewestDate', getNewestDate);
  eleventyConfig.addFilter('escapeXml', escapeXml);

  /* Collections ---------------------------------------------------------- */

  eleventyConfig.addCollection('posts', (collectionApi) =>
    collectionApi
      .getFilteredByGlob('src/blog/posts/*.md')
      .sort((a, b) => b.date - a.date),
  );

  /* Shortcodes ----------------------------------------------------------- */

  eleventyConfig.addPairedShortcode('zena', (code, label) =>
    renderCodeBlock(highlighter, String(code).trim() + '\n', 'zena', label),
  );

  return {
    dir: {
      input: 'src',
      output: '_site',
      includes: '_includes',
      layouts: '_layouts',
      data: '_data',
    },
    htmlTemplateEngine: 'njk',
    markdownTemplateEngine: 'njk',
  };
}
