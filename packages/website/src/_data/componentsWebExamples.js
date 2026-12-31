import {readFile} from 'node:fs/promises';
import path from 'node:path';
import {fileURLToPath} from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const examplesDir = path.resolve(
  __dirname,
  '../../../../examples/components-web',
);

function adaptHtml(html) {
  return html
    .replaceAll('../style.css', './style.css')
    .replace(/^\s*<(?:nav|div) id="nav">.*?<\/(?:nav|div)>\r?\n/m, '');
}

function adaptShimmedMainJs(js) {
  return js.replaceAll('../web-host.js', './web-host.js');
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
    standaloneHref: '/demos/components-web/standalone/hello-js/',
    description:
      'Requires: Component Model JS-API (javascript.options.wasm_components).',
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
            '// Features required:',
            '//   - Component Model JS-API (Firefox: javascript.options.wasm_components)',
          ].join('\n'),
        ),
      },
      {
        name: 'world.wit',
        src: 'hello-js/world.wit',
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
    id: 'hello-dom-shimmed',
    title: 'Hello DOM (Shimmed)',
    worldName: 'hello-dom',
    standaloneHref: '/demos/components-web/standalone/hello-dom/',
    description:
      'Requires: Component Model JS-API (javascript.options.wasm_components). Uses a small JS shim for DOM property accessors.',
    files: [
      {
        name: 'hello-dom.zena',
        src: 'hello-dom/hello-dom.zena',
        type: 'zena',
        selected: true,
        transform: prependComment(
          [
            '// Hello DOM (Shimmed)',
            '//',
            '// Appends an <h1> to document.body using world-level DOM resource',
            '// imports and the minimal property-accessor shim in web-host.js.',
            '//',
            '// Features required:',
            '//   - Component Model JS-API (Firefox: javascript.options.wasm_components)',
          ].join('\n'),
        ),
      },
      {
        name: 'world.wit',
        src: 'hello-dom/world.wit',
        type: 'wit',
      },
      {
        name: 'index.html',
        src: 'hello-dom/index.html',
        type: 'html',
        transform: adaptHtml,
      },
      {
        name: 'main.js',
        src: 'hello-dom/main.js',
        type: 'js',
        transform: adaptShimmedMainJs,
      },
      {
        name: 'web-host.js',
        src: 'web-host.js',
        type: 'js',
      },
    ],
  },
  {
    id: 'hello-dom',
    title: 'Hello DOM',
    worldName: 'hello-dom',
    standaloneHref: '/demos/components-web/standalone/hello-dom-native/',
    description:
      'Requires: Component Model JS-API + Web Preview bindings (js/global, get/set accessors).',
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
            '// Features required:',
            '//   - Component Model JS-API (Firefox: javascript.options.wasm_components)',
            '//   - Web Preview bindings (js/global, get/set accessors, @external-id)',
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
        src: 'web.wit',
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
    standaloneHref: '/demos/components-web/standalone/hello-dom-zero-js/',
    description:
      'Requires: Component Model JS-API + Web Preview bindings + Wasm ESM integration (javascript.options.experimental.wasm_esm_integration).',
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
            '// Features required:',
            '//   - Component Model JS-API (Firefox: javascript.options.wasm_components)',
            '//   - Web Preview bindings (js/global, get/set accessors, @external-id)',
            '//   - Wasm ESM integration (Firefox: javascript.options.experimental.wasm_esm_integration)',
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
        src: 'web.wit',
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
    standaloneHref: '/demos/components-web/standalone/zero-js/',
    description:
      'Requires: Component Model JS-API + Web Preview bindings (including callbacks) + Wasm ESM integration.',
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
            '// Features required:',
            '//   - Component Model JS-API (Firefox: javascript.options.wasm_components)',
            '//   - Web Preview bindings (js/global, callbacks, get/set, @external-id)',
            '//   - Wasm ESM integration (Firefox: javascript.options.experimental.wasm_esm_integration)',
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
        src: 'web.wit',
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
    standaloneHref: '/demos/components-web/standalone/templates/',
    description:
      'Requires: Component Model JS-API + Web Preview bindings (callbacks, cast) + Wasm ESM integration.',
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
            '// Features required:',
            '//   - Component Model JS-API (Firefox: javascript.options.wasm_components)',
            '//   - Web Preview bindings (js/global, callbacks, cast, get/set, @external-id)',
            '//   - Wasm ESM integration (Firefox: javascript.options.experimental.wasm_esm_integration)',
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
        src: 'web.wit',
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
        standaloneHref: demo.standaloneHref,
        description: demo.description,
        files,
      };
    }),
  );
}
