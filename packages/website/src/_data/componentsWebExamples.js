import {readFile} from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const examplesDir = path.resolve(
  __dirname,
  '../../../../examples/web-components',
);

function adaptHtml(html) {
  return html
    .replaceAll('../style.css', './style.css')
    .replace(/^\s*<(?:nav|div) id="nav">.*?<\/(?:nav|div)>\r?\n/m, '');
}

function escapeSampleScript(content) {
  return content.replace(/<\/script>/gi, '<\\/script>');
}

function prependComment(comment) {
  return (source) => `${comment}\n\n${source}`;
}

const DEMOS = [
  {
    id: 'hello-js',
    title: 'Hello World',
    worldName: 'hello',
    files: [
      {
        name: 'hello-js.zena',
        src: 'hello-js/hello-js.zena',
        type: 'zena',
        selected: true,
        transform: prependComment(
          [
            '// Hello World',
            '//',
            '// Imports a `log` function and exports `run()`, instantiated via',
            '// WebAssembly.Component in main.js.',
            '//',
            '// Requires Firefox Nightly with:',
            '//   javascript.options.wasm_components = true',
          ].join('\n'),
        ),
      },
      {
        name: 'world.wit',
        src: 'hello-js/hello-js.wit',
        type: 'wit',
      },
      {
        name: 'index.html',
        src: 'hello-js/index.html',
        type: 'html',
        transform: adaptHtml,
      },
      {
        name: 'main.js',
        src: 'hello-js/main.js',
        type: 'js',
      },
    ],
  },
  {
    id: 'hello-dom',
    title: 'Hello DOM',
    worldName: 'hello-dom',
    files: [
      {
        name: 'hello-dom-native.zena',
        src: 'hello-dom-native/hello-dom-native.zena',
        type: 'zena',
        selected: true,
        transform: prependComment(
          [
            '// Hello DOM',
            '//',
            '// Appends an <h1> to document.body using the shared web.wit interfaces,',
            '// instantiated via WebAssembly.Component with { builtins: ["js/global"] }.',
            '// Compare with "Hello DOM (No JS)" to see the component and JS size difference.',
            '//',
            '// Requires Firefox Nightly with:',
            '//   javascript.options.wasm_components = true',
          ].join('\n'),
        ),
      },
      {
        name: 'world.wit',
        src: 'hello-dom-native/world.wit',
        type: 'wit',
      },
      {
        name: 'web.wit',
        src: 'web-platform.wit',
        type: 'wit',
      },
      {
        name: 'index.html',
        src: 'hello-dom-native/index.html',
        type: 'html',
        transform: adaptHtml,
      },
      {
        name: 'main.js',
        src: 'hello-dom-native/main.js',
        type: 'js',
      },
    ],
  },
  {
    id: 'hello-dom-no-js',
    title: 'Hello DOM (No JS)',
    worldName: 'hello-dom',
    files: [
      {
        name: 'hello-dom-zero-js.zena',
        src: 'hello-dom-zero-js/hello-dom-zero-js.zena',
        type: 'zena',
        selected: true,
        transform: prependComment(
          [
            '// Hello DOM (No JS)',
            '//',
            '// Same DOM update using the shared web.wit interfaces, loaded directly via',
            '// <script type="module" src="./hello-dom-zero-js.wasm"> with no JavaScript.',
            '//',
            '// Requires Firefox Nightly with:',
            '//   javascript.options.wasm_components = true',
            '//   javascript.options.experimental.wasm_esm_integration = true',
          ].join('\n'),
        ),
      },
      {
        name: 'world.wit',
        src: 'hello-dom-zero-js/world.wit',
        type: 'wit',
      },
      {
        name: 'web.wit',
        src: 'web-platform.wit',
        type: 'wit',
      },
      {
        name: 'index.html',
        src: 'hello-dom-zero-js/index.html',
        type: 'html',
        transform: adaptHtml,
      },
    ],
  },
  {
    id: 'simple-app',
    title: 'Simple App',
    worldName: 'simple-app',
    files: [
      {
        name: 'zero-js.zena',
        src: 'zero-js/zero-js.zena',
        type: 'zena',
        selected: true,
        transform: prependComment(
          [
            '// Simple App',
            '//',
            '// Counter and todo list using the shared web.wit interfaces, loaded directly',
            '// via <script type="module" src="./zero-js.wasm"> with no JavaScript.',
            '//',
            '// Requires Firefox Nightly with:',
            '//   javascript.options.wasm_components = true',
            '//   javascript.options.experimental.wasm_esm_integration = true',
          ].join('\n'),
        ),
      },
      {
        name: 'world.wit',
        src: 'zero-js/world.wit',
        type: 'wit',
      },
      {
        name: 'web.wit',
        src: 'web-platform.wit',
        type: 'wit',
      },
      {
        name: 'index.html',
        src: 'zero-js/index.html',
        type: 'html',
        transform: adaptHtml,
      },
    ],
  },
  {
    id: 'templates',
    title: 'Templates',
    worldName: 'templates',
    files: [
      {
        name: 'templates.zena',
        src: 'templates/templates.zena',
        type: 'zena',
        selected: true,
        transform: prependComment(
          [
            '// Templates',
            '//',
            '// Simplified lit-html-style tagged templates (html`...`) in pure Zena,',
            '// using <template>, innerHTML, document.importNode(), TreeWalker, and',
            '// wasm:js/cast with no JavaScript.',
            '//',
            '// Requires Firefox Nightly with:',
            '//   javascript.options.wasm_components = true',
            '//   javascript.options.experimental.wasm_esm_integration = true',
          ].join('\n'),
        ),
      },
      {
        name: 'lit.zena',
        src: 'templates/lit.zena',
        type: 'zena',
      },
      {
        name: 'world.wit',
        src: 'templates/world.wit',
        type: 'wit',
      },
      {
        name: 'web.wit',
        src: 'web-platform.wit',
        type: 'wit',
      },
      {
        name: 'index.html',
        src: 'templates/index.html',
        type: 'html',
        transform: adaptHtml,
      },
    ],
  },
];

export default async function () {
  const sharedCss = await readFile(path.join(examplesDir, 'style.css'), 'utf8');

  return Promise.all(
    DEMOS.map(async (demo) => {
      const files = await Promise.all(
        demo.files.map(async (file) => {
          const raw = await readFile(path.join(examplesDir, file.src), 'utf8');
          const content = file.transform ? file.transform(raw) : raw;
          return {
            name: file.name,
            type: file.type,
            content,
            escapedContent: escapeSampleScript(content),
            selected: Boolean(file.selected),
            hidden: false,
          };
        }),
      );
      files.push({
        name: 'style.css',
        type: 'css',
        content: sharedCss,
        escapedContent: escapeSampleScript(sharedCss),
        selected: false,
        hidden: true,
      });
      return {
        id: demo.id,
        title: demo.title,
        worldName: demo.worldName,
        files,
      };
    }),
  );
}
