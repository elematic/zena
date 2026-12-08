/**
 * Unit and end-to-end tests for the ZenaFX Web ARIA mirror DOM bridge.
 *
 * Covers:
 *   1. `ZenaFxAriaBridge` semantic projection, wrapper flattening, ARIA
 *      attributes/states/relations, incremental DOM reuse/removal, and
 *      click/focus/input callback dispatch.
 *   2. End-to-end `ZenaFxCanvasSurface` + `ZenaFxAriaBridge` over real
 *      `zenafx_web_engine.wasm`, `platform.wasm`, `button.wasm`, `input.wasm`,
 *      and `scroll.wasm`.
 */

import {suite, test, before} from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {execSync} from 'node:child_process';

import {
  RenderEngineModule,
  ZenaFxAriaBridge,
  ZenaFxCanvasSurface,
} from '../src/index.js';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(__dirname, '..');
const repoRoot = path.resolve(pkgRoot, '../..');

const engineWasmPath = path.join(pkgRoot, 'out/zenafx_web_engine.wasm');
const platformWasmPath = path.join(
  repoRoot,
  'packages/zenafx/out/platform.wasm',
);
const examplePath = (name) =>
  path.join(repoRoot, `packages/zenafx/out/${name}.wasm`);
const OPEN_SANS_FONT = path.join(
  repoRoot,
  'node_modules/@radica/base/fonts/Open Sans/Open_Sans/OpenSans-VariableFont_wdth,wght.ttf',
);
const MONO_FONT = path.join(pkgRoot, 'fonts/DejaVuSansMono.ttf');

const findTestFont = () => {
  if (
    process.env.ZENAFX_WEB_FONT &&
    fs.existsSync(process.env.ZENAFX_WEB_FONT)
  ) {
    return process.env.ZENAFX_WEB_FONT;
  }
  if (fs.existsSync(OPEN_SANS_FONT)) {
    return OPEN_SANS_FONT;
  }
  try {
    const out = execSync('fc-match -f "%{file}" sans-serif', {
      encoding: 'utf8',
    }).trim();
    if (out && fs.existsSync(out)) return out;
  } catch {
    // fall through
  }
  throw new Error('Could not locate a TTF font for Parley');
};

/**
 * Lightweight DOM shim supporting element attributes, child tree mutations,
 * event dispatch, and `activeElement` tracking.
 */
const createMockDocument = () => {
  const doc = {
    activeElement: null,
    createElement: (tagName) => {
      const attrs = new Map();
      const listeners = new Map();
      const el = {
        tagName: tagName.toUpperCase(),
        id: '',
        className: '',
        type: '',
        value: '',
        min: '',
        max: '',
        checked: false,
        indeterminate: false,
        disabled: false,
        readOnly: false,
        tabIndex: -1,
        textContent: '',
        style: {},
        parentNode: null,
        childNodes: [],
        get nextSibling() {
          if (!el.parentNode) return null;
          const siblings = el.parentNode.childNodes;
          const idx = siblings.indexOf(el);
          return idx >= 0 && idx + 1 < siblings.length
            ? siblings[idx + 1]
            : null;
        },
        setAttribute: (name, val) => attrs.set(name, String(val)),
        getAttribute: (name) => (attrs.has(name) ? attrs.get(name) : null),
        removeAttribute: (name) => attrs.delete(name),
        hasAttribute: (name) => attrs.has(name),
        appendChild: (child) => {
          if (child.parentNode) {
            child.parentNode.removeChild(child);
          }
          child.parentNode = el;
          el.childNodes.push(child);
          return child;
        },
        insertBefore: (child, ref) => {
          if (child.parentNode) {
            child.parentNode.removeChild(child);
          }
          child.parentNode = el;
          if (!ref) {
            el.childNodes.push(child);
          } else {
            const idx = el.childNodes.indexOf(ref);
            if (idx >= 0) {
              el.childNodes.splice(idx, 0, child);
            } else {
              el.childNodes.push(child);
            }
          }
          return child;
        },
        removeChild: (child) => {
          const idx = el.childNodes.indexOf(child);
          if (idx >= 0) {
            el.childNodes.splice(idx, 1);
            child.parentNode = null;
          }
          return child;
        },
        remove: () => {
          el.parentNode?.removeChild(el);
        },
        contains: (other) => {
          let cur = other;
          while (cur) {
            if (cur === el) return true;
            cur = cur.parentNode;
          }
          return false;
        },
        addEventListener: (type, fn, opts) => {
          if (opts?.signal?.aborted) return;
          if (!listeners.has(type)) listeners.set(type, new Set());
          listeners.get(type).add(fn);
          opts?.signal?.addEventListener?.('abort', () => {
            listeners.get(type)?.delete(fn);
          });
        },
        dispatchEvent: (event) => {
          const ev = event ?? {};
          if (!ev.target) ev.target = el;
          ev.preventDefault ??= () => {};
          let cur = el;
          while (cur) {
            const set = cur._listeners?.get(ev.type);
            if (set) {
              for (const fn of [...set]) fn(ev);
            }
            if (ev.type === 'focus') break;
            cur = cur.parentNode;
          }
        },
        focus: () => {
          doc.activeElement = el;
          el.dispatchEvent({type: 'focus'});
        },
        click: () => {
          el.dispatchEvent({type: 'click'});
        },
        _listeners: listeners,
      };
      return el;
    },
  };
  return doc;
};

const findElements = (root, pred) => {
  const out = [];
  const walk = (node) => {
    if (pred(node)) out.push(node);
    for (const child of node.childNodes ?? []) {
      walk(child);
    }
  };
  walk(root);
  return out;
};

suite('zenafx-web: ZenaFxAriaBridge unit tests', () => {
  test('projects semantics, relations, states, and reconciles incremental updates', () => {
    const doc = createMockDocument();
    const clicked = [];
    const focused = [];
    const values = [];

    const bridge = new ZenaFxAriaBridge({
      document: doc,
      prefix: 'test-a11y',
      onClick: (id) => clicked.push(id),
      onFocus: (id) => focused.push(id),
      onSetValue: (id, v) => values.push([id, v]),
    });

    const snapshot1 = {
      focused: 4,
      nodes: [
        {
          id: 1,
          parent: null,
          children: [2],
          kind: 'box',
          bounds: {x: 0, y: 0, w: 800, h: 600},
          text: null,
          focusable: false,
          editable: false,
          focused: false,
          role: 'main',
          name: 'Workspace',
          description: null,
          level: null,
          live: 'off',
          valueNow: null,
          valueMin: null,
          valueMax: null,
          valueText: null,
          states: [],
        },
        // Transparent layout wrapper (should be flattened out).
        {
          id: 2,
          parent: 1,
          children: [3, 4, 5],
          kind: 'box',
          bounds: {x: 10, y: 10, w: 300, h: 200},
          text: null,
          focusable: false,
          editable: false,
          focused: false,
          role: null,
          name: null,
          description: null,
          level: null,
          live: 'off',
          valueNow: null,
          valueMin: null,
          valueMax: null,
          valueText: null,
          states: [],
        },
        {
          id: 3,
          parent: 2,
          children: [],
          kind: 'text',
          bounds: {x: 10, y: 10, w: 200, h: 30},
          text: 'Settings',
          focusable: false,
          editable: false,
          focused: false,
          role: 'heading',
          name: null,
          description: null,
          level: 2,
          live: 'off',
          valueNow: null,
          valueMin: null,
          valueMax: null,
          valueText: null,
          states: [],
        },
        {
          id: 4,
          parent: 2,
          children: [],
          kind: 'box',
          bounds: {x: 10, y: 50, w: 150, h: 32},
          text: null,
          focusable: true,
          editable: true,
          focused: true,
          role: 'textbox',
          name: 'Username',
          description: 'Public handle',
          level: null,
          live: 'polite',
          valueNow: null,
          valueMin: null,
          valueMax: null,
          valueText: 'alice',
          states: ['invalid'],
          labelledBy: [3],
          describedBy: [3],
          controls: [5],
        },
        {
          id: 5,
          parent: 2,
          children: [],
          kind: 'box',
          bounds: {x: 10, y: 90, w: 100, h: 36},
          text: null,
          focusable: true,
          editable: false,
          focused: false,
          role: 'button',
          name: 'Save',
          description: null,
          level: null,
          live: 'off',
          valueNow: null,
          valueMin: null,
          valueMax: null,
          valueText: null,
          states: [],
        },
      ],
    };

    bridge.sync(snapshot1, 2);
    // Wrapper node 2 is flattened out: 4 elements (1, 3, 4, 5).
    assert.equal(bridge.nodeCount, 4);
    assert.equal(bridge.elementFor(2), null);

    const mainEl = bridge.elementFor(1);
    assert.equal(mainEl.getAttribute('role'), 'main');
    assert.equal(mainEl.getAttribute('aria-label'), 'Workspace');
    assert.equal(mainEl.childNodes.length, 3);

    const h2 = bridge.elementFor(3);
    assert.equal(h2.tagName, 'H2');
    assert.equal(h2.textContent, 'Settings');

    const input = bridge.elementFor(4);
    assert.equal(input.tagName, 'INPUT');
    assert.equal(input.value, 'alice');
    assert.equal(input.getAttribute('aria-label'), 'Username');
    assert.equal(input.getAttribute('aria-description'), 'Public handle');
    assert.equal(input.getAttribute('aria-live'), 'polite');
    assert.equal(input.getAttribute('aria-invalid'), 'true');
    assert.equal(input.getAttribute('aria-labelledby'), 'test-a11y-3');
    assert.equal(input.getAttribute('aria-describedby'), 'test-a11y-3');
    assert.equal(input.getAttribute('aria-controls'), 'test-a11y-5');
    assert.equal(input.getAttribute('data-zenafx-focused'), 'true');
    assert.equal(input.style.left, '5.0px');
    assert.equal(input.style.top, '25.0px');

    const btn = bridge.elementFor(5);
    assert.equal(btn.tagName, 'BUTTON');
    assert.equal(btn.tabIndex, 0);

    // Event forwarding from DOM -> host callbacks.
    btn.focus();
    btn.click();
    input.value = 'bob';
    input.dispatchEvent({type: 'input'});
    assert.deepEqual(focused, [5]);
    assert.deepEqual(clicked, [5]);
    assert.deepEqual(values, [[4, 'bob']]);

    // Incremental sync reuses existing DOM elements and removes dropped nodes.
    const snapshot2 = {
      focused: 5,
      nodes: snapshot1.nodes
        .slice(0, 4)
        .map((n) => (n.id === 2 ? {...n, children: [3, 4]} : n)),
    };
    bridge.sync(snapshot2, 1);
    assert.equal(bridge.elementFor(1), mainEl, 'reused main element');
    assert.equal(bridge.elementFor(4), input, 'reused input element');
    assert.equal(bridge.elementFor(5), null, 'removed button element');
    assert.equal(mainEl.childNodes.length, 2);

    bridge.dispose();
    assert.equal(bridge.nodeCount, 0);
  });
});

suite('zenafx-web: ZenaFxCanvasSurface + ARIA mirror E2E', () => {
  let engineModule;
  let fontBytes;
  let monoFontBytes;

  before(async () => {
    engineModule = await RenderEngineModule.compile(
      fs.readFileSync(engineWasmPath),
      fs.readFileSync(platformWasmPath),
    );
    fontBytes = new Uint8Array(fs.readFileSync(findTestFont()));
    monoFontBytes = new Uint8Array(fs.readFileSync(MONO_FONT));
  });

  const mountSurfaceWithShim = async (componentName) => {
    const doc = createMockDocument();
    const container = doc.createElement('div');
    const canvas = doc.createElement('canvas');
    canvas.getBoundingClientRect = () => ({
      left: 0,
      top: 0,
      width: 800,
      height: 600,
    });
    canvas.getContext = (kind) =>
      kind === '2d'
        ? {
            createImageData: (w, h) => ({
              width: w,
              height: h,
              data: new Uint8ClampedArray(w * h * 4),
            }),
            putImageData: () => {},
          }
        : null;
    container.appendChild(canvas);

    const rafQueue = [];
    const prevWindow = globalThis.window;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancelRaf = globalThis.cancelAnimationFrame;

    globalThis.window = {devicePixelRatio: 1};
    globalThis.requestAnimationFrame = (cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    };
    globalThis.cancelAnimationFrame = () => {};

    const flushRaf = () => {
      const batch = rafQueue.splice(0);
      for (const cb of batch) cb(performance.now());
    };

    const engine = await engineModule.instantiate();
    engine.registerFont(fontBytes);
    engine.registerMonospaceFont(monoFontBytes);

    const surface = await ZenaFxCanvasSurface.create(canvas, engine, {
      backend: 'canvas2d',
      document: doc,
      ariaSyncDelayMs: 0,
    });
    await surface.loadComponent(fs.readFileSync(examplePath(componentName)));
    flushRaf();

    return {
      doc,
      container,
      canvas,
      engine,
      surface,
      flushRaf,
      cleanup: () => {
        surface.dispose();
        engine.dispose();
        globalThis.window = prevWindow;
        globalThis.requestAnimationFrame = prevRaf;
        globalThis.cancelAnimationFrame = prevCancelRaf;
      },
    };
  };

  test('button.wasm: clicking projected ARIA mirror button activates component', async () => {
    const ctx = await mountSurfaceWithShim('button');
    try {
      const mirror = ctx.surface.aria.root;
      assert.equal(mirror.parentNode, ctx.container);
      const textsBefore = findElements(
        mirror,
        (el) => el.tagName === 'SPAN' && el.textContent,
      ).map((el) => el.textContent);
      assert.ok(textsBefore.includes('0'));

      // Button in button.wasm has text "Add one" inside a Box.
      const addOneSpan = findElements(
        mirror,
        (el) => el.textContent === 'Add one',
      )[0];
      assert.ok(addOneSpan, 'Add one span projected');
      addOneSpan.click();
      await ctx.surface.runner.waitForDeliveries();
      ctx.flushRaf();

      const textsAfter = findElements(
        mirror,
        (el) => el.tagName === 'SPAN' && el.textContent,
      ).map((el) => el.textContent);
      assert.ok(
        textsAfter.includes('1'),
        `expected count "1" in mirror DOM, got ${JSON.stringify(textsAfter)}`,
      );
      assert.equal(
        ctx.engine.inspectFrame().commands.find((c) => c.type === 'glyphs')
          .text,
        '1',
      );
    } finally {
      ctx.cleanup();
    }
  });

  test('input.wasm: focusing and editing ARIA mirror input updates component state', async () => {
    const ctx = await mountSurfaceWithShim('input');
    try {
      const mirror = ctx.surface.aria.root;
      const inputs = findElements(mirror, (el) => el.tagName === 'INPUT');
      // Two TextInput containers (role="textbox") + two editable Text leaves.
      assert.ok(inputs.length >= 2);
      const firstBox = inputs.find(
        (el) => el.getAttribute('aria-label') === 'Your name',
      );
      assert.ok(firstBox, 'first TextInput projected with aria-label');

      firstBox.focus();
      assert.equal(
        ctx.engine.inspectA11y().focused,
        Number(firstBox.getAttribute('data-zenafx-id')),
      );

      firstBox.value = 'Ada';
      firstBox.dispatchEvent({type: 'input'});
      await ctx.surface.runner.waitForDeliveries();
      ctx.flushRaf();

      const allText = findElements(mirror, (el) => Boolean(el.textContent)).map(
        (el) => el.textContent,
      );
      assert.ok(
        allText.includes('Hello, Ada.'),
        `expected "Hello, Ada." in ${JSON.stringify(allText)}`,
      );
    } finally {
      ctx.cleanup();
    }
  });

  test('scroll.wasm: scrollIntoView brings offscreen row into view and click activates it', async () => {
    const ctx = await mountSurfaceWithShim('scroll');
    try {
      const a11yBefore = ctx.engine.inspectA11y();
      const row35 = a11yBefore.nodes.find((n) => n.text === 'Row 35');
      assert.ok(row35, 'Row 35 present in semantic tree');
      const rowId = row35.parent ?? row35.id;

      ctx.surface.aria.scrollIntoView(rowId);
      ctx.flushRaf();

      const row35El = ctx.surface.aria.elementFor(row35.id);
      assert.ok(row35El, 'Row 35 projected in mirror DOM');
      row35El.click();
      await ctx.surface.runner.waitForDeliveries();
      ctx.flushRaf();

      const allText = findElements(ctx.surface.aria.root, (el) =>
        Boolean(el.textContent),
      ).map((el) => el.textContent);
      assert.ok(
        allText.some((t) => t.includes('35')),
        `expected Row 35 activation text in ${JSON.stringify(allText)}`,
      );
    } finally {
      ctx.cleanup();
    }
  });

  test('debounces ARIA sync off rAF and skips unchanged hover frames', async () => {
    const doc = createMockDocument();
    const container = doc.createElement('div');
    const canvas = doc.createElement('canvas');
    canvas.getBoundingClientRect = () => ({
      left: 0,
      top: 0,
      width: 800,
      height: 600,
    });
    canvas.getContext = (kind) =>
      kind === '2d'
        ? {
            createImageData: (w, h) => ({
              width: w,
              height: h,
              data: new Uint8ClampedArray(w * h * 4),
            }),
            putImageData: () => {},
          }
        : null;
    container.appendChild(canvas);

    const rafQueue = [];
    const prevWindow = globalThis.window;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancelRaf = globalThis.cancelAnimationFrame;
    globalThis.window = {devicePixelRatio: 1};
    globalThis.requestAnimationFrame = (cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    };
    globalThis.cancelAnimationFrame = () => {};

    const flushRaf = () => {
      const batch = rafQueue.splice(0);
      for (const cb of batch) cb(performance.now());
    };

    const engine = await engineModule.instantiate();
    engine.registerFont(fontBytes);
    engine.registerMonospaceFont(monoFontBytes);

    let inspectCalls = 0;
    const origInspect = engine.inspectA11y.bind(engine);
    engine.inspectA11y = () => {
      inspectCalls += 1;
      return origInspect();
    };

    let surface;
    try {
      surface = await ZenaFxCanvasSurface.create(canvas, engine, {
        backend: 'canvas2d',
        document: doc,
        ariaSyncDelayMs: 40,
      });
      await surface.loadComponent(fs.readFileSync(examplePath('button')));
      flushRaf();

      // Deferred off the synchronous rAF path.
      assert.equal(
        inspectCalls,
        0,
        'rAF frame must not run inspectA11y synchronously',
      );

      // flushAria() runs the pending sync immediately.
      surface.flushAria();
      assert.equal(inspectCalls, 1, 'flushAria syncs pending ARIA snapshot');

      // A clean redraw with unchanged solves/nodes/guestEntries/events skips ARIA.
      surface.requestRedraw();
      flushRaf();
      surface.flushAria();
      assert.equal(
        inspectCalls,
        1,
        'unchanged frame skips ARIA sync completely',
      );
    } finally {
      surface?.dispose();
      engine.dispose();
      globalThis.window = prevWindow;
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.cancelAnimationFrame = prevCancelRaf;
    }
  });
});
