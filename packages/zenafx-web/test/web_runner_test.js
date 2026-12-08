/**
 * End-to-end tests for the ZenaFX web runner.
 *
 * Runs in Node.js v26 against:
 *   - the REAL wasm32 `zenafx_web_engine.wasm` (Taffy + Parley + Vello CPU + Scene)
 *   - a real TTF font registered via `RenderEngine.registerFont`
 *   - ALL FOUR unmodified ZenaFX `.wasm` components (`cards.wasm`, `button.wasm`,
 *     `counter.wasm`, `scroll.wasm`) compiled by `zena build --target component`
 *
 * Mirrors the native assertions in `packages/zenafx/tests/{app,button,counter,scroll}.rs`.
 */

import {suite, test, before} from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {execSync} from 'node:child_process';

import {
  RenderEngineModule,
  ZenaFxComponentRunner,
  ZenaFxCanvasSurface,
} from '../src/index.js';
import {PlatformModule} from '../src/platform-runtime.js';
import {
  BinaryWriter,
  copyRangeDecorationsTo,
  copyTextCaretsTo,
  copyTextSpansTo,
  copyVectorLayersTo,
  transcodeShowOverlayArgs,
} from '../src/cabi.js';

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
  for (const candidate of [
    '/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf',
    '/System/Library/Fonts/Helvetica.ttc',
    '/Library/Fonts/Arial.ttf',
  ]) {
    if (fs.existsSync(candidate)) return candidate;
  }
  throw new Error(
    'Could not locate a TTF font for Parley; set ZENAFX_WEB_FONT',
  );
};

let engineModule;
let fontBytes;
let monoFontBytes;

before(async () => {
  assert.ok(
    fs.existsSync(engineWasmPath),
    `Missing ${engineWasmPath}; build packages/zenafx-web/engine first`,
  );
  assert.ok(
    fs.existsSync(platformWasmPath),
    `Missing ${platformWasmPath}; build packages/zenafx:build:platform first`,
  );
  assert.ok(fs.existsSync(MONO_FONT), `Missing ${MONO_FONT}`);
  engineModule = await RenderEngineModule.compile(
    fs.readFileSync(engineWasmPath),
    fs.readFileSync(platformWasmPath),
  );
  fontBytes = new Uint8Array(fs.readFileSync(findTestFont()));
  monoFontBytes = new Uint8Array(fs.readFileSync(MONO_FONT));
});

const createEngine = async () => {
  const engine = await engineModule.instantiate();
  const faces = engine.registerFont(fontBytes);
  assert.ok(faces > 0, `expected registered font faces, got ${faces}`);
  const monoFaces = engine.registerMonospaceFont(monoFontBytes);
  assert.ok(
    monoFaces > 0,
    `expected registered monospace font faces, got ${monoFaces}`,
  );
  return engine;
};

const loadComponent = async (name, opts = {}) => {
  const engine = await createEngine();
  const runner = new ZenaFxComponentRunner(engine, opts);
  const wasmPath = examplePath(name);
  assert.ok(fs.existsSync(wasmPath), `Missing ${wasmPath}`);
  await runner.load(fs.readFileSync(wasmPath));
  return {engine, runner};
};

const countDarkPixels = (rgba) => {
  let dark = 0;
  for (let i = 0; i < rgba.length; i += 4) {
    if (rgba[i] < 100 && rgba[i + 1] < 100 && rgba[i + 2] < 100) {
      dark += 1;
    }
  }
  return dark;
};

suite('zenafx-web: built-in hello demo (wasm32 engine)', () => {
  test('renders card and rasterizes dark text pixels via Vello CPU inside Wasm', async () => {
    const engine = await createEngine();
    try {
      engine.loadHelloDemo('Hello, web!');
      const res = engine.drawFrame(800, 600);
      assert.equal(res.width, 800);
      assert.equal(res.height, 600);
      assert.equal(res.commandCount, 2, 'card quad + text glyph run');

      const info = engine.inspectFrame();
      const card = info.commands.find((c) => c.type === 'quad');
      const glyphs = info.commands.find((c) => c.type === 'glyphs');
      assert.ok(card && glyphs);
      assert.equal(glyphs.text, 'Hello, web!');
      assert.ok(Math.abs(card.x + card.w / 2 - 400) < 1.5, 'card centered x');
      assert.ok(Math.abs(card.y + card.h / 2 - 300) < 1.5, 'card centered y');

      const rgba = engine.rgbaPixels();
      assert.equal(rgba.length, 800 * 600 * 4);
      // Corner is white background
      assert.equal(rgba[0], 255);
      assert.equal(rgba[1], 255);
      assert.equal(rgba[2], 255);
      assert.equal(rgba[3], 255);
      // Text pixels rendered by Parley + Vello CPU inside Wasm!
      const dark = countDarkPixels(rgba);
      assert.ok(dark > 100, `expected > 100 dark glyph pixels, got ${dark}`);
    } finally {
      engine.dispose();
    }
  });
});

suite('zenafx-web: cards.wasm component', () => {
  test('renders 3 cards, 7 quads, 7 glyph runs and resizes without re-entering guest', async () => {
    const {engine, runner} = await loadComponent('cards');
    try {
      assert.equal(runner.guestEntries, 1);
      runner.frame(800, 600);
      const wideInfo = engine.inspectFrame();
      const quads = wideInfo.commands.filter((c) => c.type === 'quad');
      const glyphs = wideInfo.commands.filter((c) => c.type === 'glyphs');
      assert.equal(quads.length, 7, 'page + 3 cards + 3 wells');
      assert.equal(glyphs.length, 7, '3 card titles + 4 slot labels');
      assert.equal(glyphs[0].text, 'First card');
      assert.equal(glyphs[1].text, 'Second card');
      assert.equal(glyphs[2].text, 'Third card');
      assert.ok(countDarkPixels(engine.rgbaPixels()) > 100);

      // Resize four times — guest must never be re-entered, and layout must re-solve.
      const wideHeight = quads[3].y + quads[3].h - quads[1].y;
      for (const [w, h] of [
        [400, 1000],
        [1200, 300],
        [800, 600],
        [360, 1000],
      ]) {
        runner.frame(w, h);
      }
      assert.equal(
        runner.guestEntries,
        1,
        'resizing must never re-enter the component',
      );
      const narrowQuads = engine
        .inspectFrame()
        .commands.filter((c) => c.type === 'quad');
      const narrowHeight =
        narrowQuads[3].y + narrowQuads[3].h - narrowQuads[1].y;
      assert.ok(
        narrowHeight > wideHeight,
        `narrow viewport should wrap text (${narrowHeight} > ${wideHeight})`,
      );
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite(
  'zenafx-web: button.wasm component (pointer events + state styles)',
  () => {
    const approxColor = (actual, expected) =>
      actual && expected.every((v, i) => Math.abs(actual[i] - v) < 0.01);

    const RESTING = [0.2, 0.38, 0.86, 1.0];
    const HOVERED = [0.31, 0.49, 0.95, 1.0];
    const PRESSED = [0.13, 0.27, 0.66, 1.0];

    test('hover/press restyles without waking component; click increments & stops propagation', async () => {
      let wakes = 0;
      const {engine, runner} = await loadComponent('button', {
        onWake: () => {
          wakes += 1;
        },
      });
      try {
        runner.frame(800, 600);
        const first = engine.inspectFrame();
        const buttonQuad = first.commands.filter((c) => c.type === 'quad')[1];
        const countGlyph = first.commands.find((c) => c.type === 'glyphs');
        assert.equal(countGlyph.text, '0');
        assert.ok(approxColor(buttonQuad.bg, RESTING));

        const bx = buttonQuad.x + buttonQuad.w / 2;
        const by = buttonQuad.y + buttonQuad.h / 2;

        // Hover over button: host restyles with zero events delivered to guest.
        assert.equal(runner.pointer({type: 'moved', x: bx, y: by}), true);
        runner.frame(800, 600);
        assert.ok(
          approxColor(
            engine.inspectFrame().commands.filter((c) => c.type === 'quad')[1]
              .bg,
            HOVERED,
          ),
        );
        assert.equal(
          runner.eventsDelivered,
          0,
          'hovering must not wake component',
        );

        // Press twice on the button: count becomes "2", same run id (patched in place),
        // and button stops propagation before the page's reset listener.
        const wakesBefore = wakes;
        runner.pointer({type: 'button', x: bx, y: by, button: 0, down: true});
        await runner.waitForDeliveries();
        runner.frame(800, 600);
        assert.ok(
          approxColor(
            engine.inspectFrame().commands.filter((c) => c.type === 'quad')[1]
              .bg,
            PRESSED,
          ),
        );
        runner.pointer({type: 'button', x: bx, y: by, button: 0, down: false});
        await runner.waitForDeliveries();

        runner.pointer({type: 'button', x: bx, y: by, button: 0, down: true});
        await runner.waitForDeliveries();
        runner.frame(800, 600);
        const afterTwo = engine
          .inspectFrame()
          .commands.find((c) => c.type === 'glyphs');
        assert.equal(afterTwo.text, '2');
        assert.equal(
          afterTwo.run,
          countGlyph.run,
          'count text node should be patched in place, not rebuilt',
        );
        assert.equal(
          runner.eventsDelivered,
          2,
          'button stopped propagation so page never heard button presses',
        );
        assert.ok(wakes > wakesBefore, 'handler mutation woke surface');

        // Click outside button on page: resets count back to "0".
        runner.pointer({type: 'button', x: 5, y: 5, button: 0, down: true});
        await runner.waitForDeliveries();
        runner.frame(800, 600);
        assert.equal(
          engine.inspectFrame().commands.find((c) => c.type === 'glyphs').text,
          '0',
        );
        assert.equal(runner.guestEntries, 1);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite(
  'zenafx-web: scroll.wasm component (clipping + wheel + hit testing)',
  () => {
    test('scrolls without waking component or re-solving layout, and clicks scrolled row', async () => {
      const {engine, runner} = await loadComponent('scroll');
      try {
        runner.frame(800, 600);
        const first = engine.inspectFrame();
        const clip = first.commands.find((c) => c.type === 'pushClip');
        assert.ok(clip, 'scrolling list must emit a clip');
        assert.equal(clip.w, 278);
        assert.equal(clip.h, 238);

        const glyphsOf = (info) =>
          info.commands.filter((c) => c.type === 'glyphs');
        const rowsOf = (info) =>
          glyphsOf(info)
            .filter((g) => g.text.startsWith('Row '))
            .map((g) => Number(g.text.slice(4)));

        const initialRows = rowsOf(first);
        assert.equal(initialRows[0], 1);
        assert.ok(initialRows.length > 3 && initialRows.length < 20);
        const solvesBefore = engine.solves();

        // Wheel down inside the list box.
        const moved = runner.pointer({
          type: 'wheel',
          x: clip.x + clip.w / 2,
          y: clip.y + clip.h / 2,
          dx: 0,
          dy: 330,
        });
        assert.equal(moved, true);
        runner.frame(800, 600);

        const scrolled = engine.inspectFrame();
        const scrolledRows = rowsOf(scrolled);
        assert.ok(
          scrolledRows[0] > 1,
          `list should have scrolled: ${scrolledRows}`,
        );
        assert.equal(
          runner.eventsDelivered,
          0,
          'scrolling must not wake component',
        );
        assert.equal(
          engine.solves(),
          solvesBefore,
          'scrolling must not trigger a Taffy layout re-solve',
        );

        // Click the 3rd visible row after scrolling.
        const targetRow = glyphsOf(scrolled).filter((g) =>
          g.text.startsWith('Row '),
        )[2];
        const expectedNum = targetRow.text.slice(4);
        runner.pointer({
          type: 'button',
          x: targetRow.x + 4,
          y: targetRow.y + 4,
          button: 0,
          down: true,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);

        const chosen = glyphsOf(engine.inspectFrame()).find(
          (g) => !g.text.startsWith('Row '),
        );
        assert.equal(chosen.text, `Chose row ${expectedNum}`);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite('zenafx-web: counter.wasm component (wasi:clocks timers)', () => {
  test('renders both dials and advances fast counter via monotonic-clock wait-for', async () => {
    const {engine, runner} = await loadComponent('counter');
    try {
      runner.frame(800, 600);
      const first = engine.inspectFrame();
      const quads = first.commands.filter((c) => c.type === 'quad');
      const glyphs = first.commands.filter((c) => c.type === 'glyphs');
      assert.equal(quads.length, 3, 'page + 2 dials');
      assert.equal(glyphs.length, 4, '2 labels + 2 digit runs');

      const fastDigitBefore = glyphs.find((g) => g.text === '0');
      assert.ok(fastDigitBefore);

      // Wait just over one 500ms period so the fast counter ticks via `wasi:clocks`.
      await new Promise((r) => setTimeout(r, 650));
      runner.frame(800, 600);
      const afterGlyphs = engine
        .inspectFrame()
        .commands.filter((c) => c.type === 'glyphs');
      const updatedFast = afterGlyphs.find(
        (g) => g.run === fastDigitBefore.run,
      );
      assert.ok(updatedFast, 'digit run should keep the same run id');
      assert.ok(
        Number(updatedFast.text) >= 1,
        `expected fast counter to advance >= 1, got '${updatedFast.text}'`,
      );
      assert.equal(runner.guestEntries, 1);
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite(
  'zenafx-web: split.wasm component (pointer capture + divider drag)',
  () => {
    test('dragging the divider captures pointer, keeps col-resize cursor, and resizes left panel', async () => {
      const {engine, runner} = await loadComponent('split');
      try {
        runner.frame(800, 600);
        const quadsBefore = engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'quad');
        // Divider is the narrow vertical bar between left and right panels.
        const divider = quadsBefore.find(
          (q) => q.w > 0 && q.w < 20 && q.h > 200,
        );
        assert.ok(divider, 'expected divider quad');
        const leftPanelBefore = quadsBefore.find(
          (q) => q.x < divider.x && q.w > 50 && q.h > 200,
        );
        assert.ok(leftPanelBefore, 'expected left panel quad');

        const dx = divider.x + divider.w / 2;
        const dy = divider.y + divider.h / 2;

        runner.pointer({type: 'moved', x: dx, y: dy});
        assert.equal(engine.cursor(), 'col-resize');

        // Press on divider to capture, then drag right by 100px.
        runner.pointer({type: 'button', x: dx, y: dy, button: 0, down: true});
        await runner.waitForDeliveries();
        runner.pointer({type: 'moved', x: dx + 100, y: dy});
        await runner.waitForDeliveries();
        assert.equal(
          engine.cursor(),
          'col-resize',
          'captured drag keeps col-resize cursor',
        );
        runner.frame(800, 600);

        const quadsAfter = engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'quad');
        const dividerAfter = quadsAfter.find(
          (q) => q.w > 0 && q.w < 20 && q.h > 200,
        );
        assert.ok(
          dividerAfter.x > divider.x + 50,
          `divider should have moved right (${divider.x} -> ${dividerAfter.x})`,
        );

        // Release pointer capture.
        runner.pointer({
          type: 'button',
          x: dx + 100,
          y: dy,
          button: 0,
          down: false,
        });
        await runner.waitForDeliveries();
        assert.equal(runner.guestEntries, 1);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite('zenafx-web: cursors.wasm component (CSS cursor tiles)', () => {
  test('reports each tile CSS cursor on hover without waking the component', async () => {
    const {engine, runner} = await loadComponent('cursors');
    try {
      runner.frame(800, 600);
      const glyphs = engine
        .inspectFrame()
        .commands.filter((c) => c.type === 'glyphs');
      assert.ok(
        glyphs.length >= 30,
        `expected cursor tiles, got ${glyphs.length}`,
      );

      for (const expected of [
        'pointer',
        'text',
        'grab',
        'col-resize',
        'zoom-in',
      ]) {
        const label = glyphs.find((g) => g.text === expected);
        assert.ok(label, `expected tile labeled '${expected}'`);
        runner.pointer({type: 'moved', x: label.x + 4, y: label.y + 4});
        assert.equal(engine.cursor(), expected);
      }
      assert.equal(
        runner.eventsDelivered,
        0,
        'hovering cursor tiles wakes no component',
      );
      assert.equal(runner.guestEntries, 1);
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite(
  'zenafx-web: disclosure.wasm component (keyboard focus + Tab + Enter)',
  () => {
    test('Tab moves focus and Enter toggles the disclosure body', async () => {
      const {engine, runner} = await loadComponent('disclosure');
      try {
        runner.frame(800, 600);
        const countGlyphs = () =>
          engine.inspectFrame().commands.filter((c) => c.type === 'glyphs')
            .length;
        const before = countGlyphs();

        // Tab focuses the first summary.
        runner.key({
          down: true,
          key: 'Tab',
          code: 'Tab',
          modifiers: {shift: false, control: false, alt: false, meta: false},
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);

        // Enter toggles it open -> more text runs appear.
        runner.key({
          down: true,
          key: 'Enter',
          code: 'Enter',
          modifiers: {shift: false, control: false, alt: false, meta: false},
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);
        const afterOpen = countGlyphs();
        assert.ok(
          afterOpen > before,
          `expected disclosure body to appear (${before} -> ${afterOpen})`,
        );
        assert.equal(runner.guestEntries, 1);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite(
  'zenafx-web: input.wasm component (text fields + caret + editing)',
  () => {
    test('Tab focuses text field and typing inserts characters', async () => {
      const {engine, runner} = await loadComponent('input');
      try {
        runner.frame(800, 600);
        // Tab into the first text field.
        runner.key({
          down: true,
          key: 'Tab',
          code: 'Tab',
          modifiers: {shift: false, control: false, alt: false, meta: false},
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);

        // Type "Hi!"
        for (const ch of ['H', 'i', '!']) {
          runner.key({
            down: true,
            key: ch,
            code: `Key${ch.toUpperCase()}`,
            modifiers: {shift: false, control: false, alt: false, meta: false},
            repeat: false,
            text: ch,
          });
          await runner.waitForDeliveries();
        }
        runner.frame(800, 600);
        const texts = engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'glyphs')
          .map((g) => g.text);
        assert.ok(
          texts.some((t) => t.includes('Hi!')),
          `expected typed text 'Hi!' in ${JSON.stringify(texts)}`,
        );
        assert.equal(runner.guestEntries, 1);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite(
  'zenafx-web: selection.wasm component (select all + copy + paste)',
  () => {
    test('Ctrl+A selects page text, Ctrl+C copies, Tab + Ctrl+V pastes into text field', async () => {
      const {engine, runner} = await loadComponent('selection');
      try {
        runner.frame(800, 600);
        const ctrl = {shift: false, control: true, alt: false, meta: false};

        // Select all window text and copy to clipboard.
        runner.key({
          down: true,
          key: 'a',
          code: 'KeyA',
          modifiers: ctrl,
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
        runner.key({
          down: true,
          key: 'c',
          code: 'KeyC',
          modifiers: ctrl,
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();

        const copied = runner.clipboard.read();
        assert.ok(
          copied && copied.length > 10,
          `expected copied page text, got ${JSON.stringify(copied)}`,
        );

        // Tab to the text field and paste.
        runner.key({
          down: true,
          key: 'Tab',
          code: 'Tab',
          modifiers: {shift: false, control: false, alt: false, meta: false},
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);

        runner.key({
          down: true,
          key: 'v',
          code: 'KeyV',
          modifiers: ctrl,
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);

        const texts = engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'glyphs')
          .map((g) => g.text);
        const firstLine = copied.split('\n')[0];
        assert.ok(
          texts.filter((t) => t.includes(firstLine)).length >= 2,
          `expected pasted text in field alongside original page text`,
        );
        assert.equal(runner.guestEntries, 1);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite('zenafx-web: ZenaFxCanvasSurface (demand-driven rAF + Canvas2D)', () => {
  test('presents pixels on Canvas2D, coalesces rAF, and translates pointer events with DPR', async () => {
    // Minimal DOM shims for running ZenaFxCanvasSurface in Node.
    const listeners = new Map();
    let presented = 0;
    let lastImageData = null;
    const mockCanvas = {
      width: 0,
      height: 0,
      getBoundingClientRect: () => ({
        left: 10,
        top: 20,
        width: 400,
        height: 300,
      }),
      getContext: (kind) => {
        if (kind !== '2d') return null;
        return {
          createImageData: (w, h) => ({
            width: w,
            height: h,
            data: new Uint8ClampedArray(w * h * 4),
          }),
          putImageData: (img) => {
            presented += 1;
            lastImageData = img;
          },
        };
      },
      addEventListener: (type, fn) => {
        listeners.set(type, fn);
      },
    };

    const rafQueue = [];
    const prevWindow = globalThis.window;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancelRaf = globalThis.cancelAnimationFrame;

    globalThis.window = {devicePixelRatio: 2};
    globalThis.requestAnimationFrame = (cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    };
    globalThis.cancelAnimationFrame = () => {};

    const flushRaf = () => {
      const batch = rafQueue.splice(0);
      for (const cb of batch) cb(performance.now());
    };

    const engine = await createEngine();
    const frameStats = [];
    let surface;
    try {
      surface = await ZenaFxCanvasSurface.create(mockCanvas, engine, {
        backend: 'canvas2d',
        onFrame: (s) => frameStats.push(s),
      });
      await surface.loadComponent(fs.readFileSync(examplePath('button')));
      assert.equal(rafQueue.length, 1, 'multiple wakes coalesce into one rAF');
      flushRaf();

      assert.equal(presented, 1);
      assert.equal(mockCanvas.width, 800, '400px CSS * 2 DPR');
      assert.equal(mockCanvas.height, 600, '300px CSS * 2 DPR');
      assert.ok(countDarkPixels(lastImageData.data) > 50);
      assert.equal(
        rafQueue.length,
        0,
        'idle surface schedules no extra frames',
      );

      // Click on the button in CSS coordinates (offset by canvas left/top).
      const btn = engine
        .inspectFrame()
        .commands.filter((c) => c.type === 'quad')[1];
      const cssX = 10 + btn.x + btn.w / 2;
      const cssY = 20 + btn.y + btn.h / 2;
      listeners.get('pointerdown')({clientX: cssX, clientY: cssY, button: 0});
      await surface.runner.waitForDeliveries();
      assert.equal(
        rafQueue.length,
        1,
        'button click wakes surface for one frame',
      );
      flushRaf();

      assert.equal(
        engine.inspectFrame().commands.find((c) => c.type === 'glyphs').text,
        '1',
      );
      assert.equal(frameStats.at(-1).guestEntries, 1);
      assert.equal(frameStats.at(-1).backend, 'canvas2d');
    } finally {
      surface?.dispose();
      engine.dispose();
      globalThis.window = prevWindow;
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.cancelAnimationFrame = prevCancelRaf;
    }
  });

  test('presents on WebGPU with a fresh canvas and falls back when canvas is locked to 2d', async () => {
    const createSpecCanvas = () => {
      let lockedContext = null;
      const webgpuCalls = {configured: 0, unconfigured: 0};
      const canvas = {
        width: 0,
        height: 0,
        webgpuCalls,
        getBoundingClientRect: () => ({
          left: 0,
          top: 0,
          width: 400,
          height: 300,
        }),
        getContext: (kind) => {
          if (lockedContext && lockedContext !== kind) return null;
          lockedContext = kind;
          if (kind === '2d') {
            return {
              createImageData: (w, h) => ({
                width: w,
                height: h,
                data: new Uint8ClampedArray(w * h * 4),
              }),
              putImageData: () => {},
            };
          }
          if (kind === 'webgpu') {
            return {
              configure: () => {
                webgpuCalls.configured += 1;
              },
              unconfigure: () => {
                webgpuCalls.unconfigured += 1;
              },
              getCurrentTexture: () => ({createView: () => ({})}),
            };
          }
          return null;
        },
        addEventListener: () => {},
      };
      return canvas;
    };

    const gpuStats = {writes: 0, draws: 0, submits: 0, destroyed: 0};
    const mockDevice = {
      createShaderModule: () => ({}),
      createRenderPipeline: () => ({getBindGroupLayout: () => ({})}),
      createSampler: () => ({}),
      createTexture: () => ({
        createView: () => ({}),
        destroy: () => {},
      }),
      createBindGroup: () => ({}),
      createCommandEncoder: () => ({
        beginRenderPass: () => ({
          setPipeline: () => {},
          setBindGroup: () => {},
          draw: (verts) => {
            assert.equal(verts, 3);
            gpuStats.draws += 1;
          },
          end: () => {},
        }),
        finish: () => ({}),
      }),
      queue: {
        writeTexture: (_dest, data) => {
          assert.ok(data.byteLength > 0);
          gpuStats.writes += 1;
        },
        submit: () => {
          gpuStats.submits += 1;
        },
      },
      destroy: () => {
        gpuStats.destroyed += 1;
      },
    };

    const rafQueue = [];
    const prevWindow = globalThis.window;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancelRaf = globalThis.cancelAnimationFrame;
    const prevGpuUsage = globalThis.GPUTextureUsage;
    const navDesc = Object.getOwnPropertyDescriptor(globalThis, 'navigator');

    globalThis.window = {devicePixelRatio: 1};
    globalThis.requestAnimationFrame = (cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    };
    globalThis.cancelAnimationFrame = () => {};
    globalThis.GPUTextureUsage = {TEXTURE_BINDING: 0x04, COPY_DST: 0x02};
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        gpu: {
          requestAdapter: async () => ({
            requestDevice: async () => mockDevice,
          }),
          getPreferredCanvasFormat: () => 'bgra8unorm',
        },
      },
    });

    const flushRaf = () => {
      const batch = rafQueue.splice(0);
      for (const cb of batch) cb(performance.now());
    };

    const engine = await createEngine();
    let surface2d;
    let surfaceFallback;
    let surfaceWebGpu;
    try {
      // 1. A canvas locked to 2D cannot switch to WebGPU in place (HTML Canvas spec).
      const lockedCanvas = createSpecCanvas();
      surface2d = await ZenaFxCanvasSurface.create(lockedCanvas, engine, {
        backend: 'canvas2d',
      });
      assert.equal(surface2d.backend, 'canvas2d');
      surface2d.dispose();

      surfaceFallback = await ZenaFxCanvasSurface.create(lockedCanvas, engine, {
        backend: 'webgpu',
      });
      assert.equal(
        surfaceFallback.backend,
        'canvas2d',
        'reusing a 2D-locked canvas falls back to canvas2d',
      );
      surfaceFallback.dispose();

      // 2. A fresh canvas acquires WebGPU cleanly and reports backend === 'webgpu'.
      const freshCanvas = createSpecCanvas();
      const frameStats = [];
      surfaceWebGpu = await ZenaFxCanvasSurface.create(freshCanvas, engine, {
        backend: 'webgpu',
        onFrame: (s) => frameStats.push(s),
      });
      assert.equal(surfaceWebGpu.backend, 'webgpu');
      assert.equal(freshCanvas.webgpuCalls.configured, 1);

      surfaceWebGpu.loadHelloDemo('WebGPU frame');
      flushRaf();

      assert.equal(gpuStats.writes, 1);
      assert.equal(gpuStats.draws, 1);
      assert.equal(gpuStats.submits, 1);
      assert.equal(frameStats.at(-1).backend, 'webgpu');

      surfaceWebGpu.dispose();
      assert.equal(freshCanvas.webgpuCalls.unconfigured, 1);
      assert.ok(gpuStats.destroyed >= 1);
    } finally {
      surface2d?.dispose();
      surfaceFallback?.dispose();
      surfaceWebGpu?.dispose();
      engine.dispose();
      globalThis.window = prevWindow;
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.cancelAnimationFrame = prevCancelRaf;
      globalThis.GPUTextureUsage = prevGpuUsage;
      if (navDesc) {
        Object.defineProperty(globalThis, 'navigator', navDesc);
      } else {
        delete globalThis.navigator;
      }
    }
  });

  test('defaults to WebGPU when available, skips clean cache-hit presents, and uploads damage sub-rects', async () => {
    const putCalls = [];
    const writeCalls = [];
    const mockCanvas2d = {
      width: 0,
      height: 0,
      getBoundingClientRect: () => ({
        left: 0,
        top: 0,
        width: 400,
        height: 300,
      }),
      getContext: (kind) =>
        kind === '2d'
          ? {
              createImageData: (w, h) => ({
                width: w,
                height: h,
                data: new Uint8ClampedArray(w * h * 4),
              }),
              putImageData: (img, dx, dy, dirtyX, dirtyY, dirtyW, dirtyH) => {
                putCalls.push({img, dx, dy, dirtyX, dirtyY, dirtyW, dirtyH});
              },
            }
          : null,
      addEventListener: () => {},
    };
    const mockCanvasGpu = {
      width: 0,
      height: 0,
      getBoundingClientRect: () => ({
        left: 0,
        top: 0,
        width: 400,
        height: 300,
      }),
      getContext: (kind) =>
        kind === 'webgpu'
          ? {
              configure: () => {},
              unconfigure: () => {},
              getCurrentTexture: () => ({createView: () => ({})}),
            }
          : null,
      addEventListener: () => {},
    };
    const mockDevice = {
      createShaderModule: () => ({}),
      createRenderPipeline: () => ({getBindGroupLayout: () => ({})}),
      createSampler: () => ({}),
      createTexture: () => ({createView: () => ({}), destroy: () => {}}),
      createBindGroup: () => ({}),
      createCommandEncoder: () => ({
        beginRenderPass: () => ({
          setPipeline: () => {},
          setBindGroup: () => {},
          draw: () => {},
          end: () => {},
        }),
        finish: () => ({}),
      }),
      queue: {
        writeTexture: (dest, data, layout, size) => {
          writeCalls.push({dest, byteLength: data.byteLength, layout, size});
        },
        submit: () => {},
      },
      destroy: () => {},
    };

    const rafQueue = [];
    const prevWindow = globalThis.window;
    const prevRaf = globalThis.requestAnimationFrame;
    const prevCancelRaf = globalThis.cancelAnimationFrame;
    const prevGpuUsage = globalThis.GPUTextureUsage;
    const prevImageData = globalThis.ImageData;
    const navDesc = Object.getOwnPropertyDescriptor(globalThis, 'navigator');

    let imageDataCtorCalls = 0;
    class FakeImageData {
      constructor(data, width, height) {
        imageDataCtorCalls += 1;
        this.data = data;
        this.width = width;
        this.height = height;
      }
    }

    globalThis.window = {devicePixelRatio: 1};
    globalThis.requestAnimationFrame = (cb) => {
      rafQueue.push(cb);
      return rafQueue.length;
    };
    globalThis.cancelAnimationFrame = () => {};
    globalThis.GPUTextureUsage = {TEXTURE_BINDING: 0x04, COPY_DST: 0x02};
    globalThis.ImageData = FakeImageData;
    Object.defineProperty(globalThis, 'navigator', {
      configurable: true,
      value: {
        gpu: {
          requestAdapter: async () => ({
            requestDevice: async () => mockDevice,
          }),
          getPreferredCanvasFormat: () => 'bgra8unorm',
        },
      },
    });

    const flushRaf = () => {
      const batch = rafQueue.splice(0);
      for (const cb of batch) cb(performance.now());
    };

    const engineGpu = await createEngine();
    const engine2d = await createEngine();
    let surfaceGpu;
    let surface2d;
    try {
      // 1. Omitting `backend` defaults to WebGPU when available.
      const gpuFrames = [];
      surfaceGpu = await ZenaFxCanvasSurface.create(mockCanvasGpu, engineGpu, {
        onFrame: (s) => gpuFrames.push(s),
      });
      assert.equal(surfaceGpu.backend, 'webgpu');
      await surfaceGpu.loadComponent(fs.readFileSync(examplePath('button')));
      flushRaf();
      assert.equal(writeCalls.length, 1);
      assert.equal(gpuFrames.at(-1).presented, true);
      assert.equal(writeCalls[0].size.width, 400);
      assert.equal(writeCalls[0].size.height, 300);

      // Clean cache hit skips writeTexture completely.
      surfaceGpu.requestRedraw();
      flushRaf();
      assert.equal(writeCalls.length, 1, 'clean cache hit skips WebGPU upload');
      assert.equal(gpuFrames.at(-1).presented, false);

      // Clicking updates only a sub-rect -> WebGPU uploads only that sub-rect.
      const btnGpu = engineGpu
        .inspectFrame()
        .commands.filter((c) => c.type === 'quad')[1];
      surfaceGpu.runner.pointer({
        type: 'button',
        x: btnGpu.x + btnGpu.w / 2,
        y: btnGpu.y + btnGpu.h / 2,
        button: 0,
        down: true,
        modifiers: {},
      });
      await surfaceGpu.runner.waitForDeliveries();
      flushRaf();
      assert.equal(writeCalls.length, 2);
      assert.ok(
        writeCalls[1].size.width < 400 || writeCalls[1].size.height < 300,
        `expected sub-rect WebGPU upload, got ${JSON.stringify(writeCalls[1].size)}`,
      );

      // 2. Canvas 2D uses zero-copy ImageData, skips cache hits, and blits dirty rect.
      const c2dFrames = [];
      surface2d = await ZenaFxCanvasSurface.create(mockCanvas2d, engine2d, {
        backend: 'canvas2d',
        onFrame: (s) => c2dFrames.push(s),
      });
      await surface2d.loadComponent(fs.readFileSync(examplePath('button')));
      flushRaf();
      assert.equal(putCalls.length, 1);
      assert.equal(
        imageDataCtorCalls,
        1,
        'zero-copy ImageData constructor used',
      );
      assert.equal(c2dFrames.at(-1).presented, true);

      // Clean cache hit skips putImageData completely.
      surface2d.requestRedraw();
      flushRaf();
      assert.equal(putCalls.length, 1, 'clean cache hit skips Canvas2D blit');
      assert.equal(c2dFrames.at(-1).presented, false);

      // Incremental update uses 7-arg dirty-rect putImageData.
      const btn2d = engine2d
        .inspectFrame()
        .commands.filter((c) => c.type === 'quad')[1];
      surface2d.runner.pointer({
        type: 'button',
        x: btn2d.x + btn2d.w / 2,
        y: btn2d.y + btn2d.h / 2,
        button: 0,
        down: true,
        modifiers: {},
      });
      await surface2d.runner.waitForDeliveries();
      flushRaf();
      assert.equal(putCalls.length, 2);
      assert.ok(
        putCalls[1].dirtyW > 0 &&
          (putCalls[1].dirtyW < 400 || putCalls[1].dirtyH < 300),
        `expected dirty-rect putImageData, got ${JSON.stringify(putCalls[1])}`,
      );
    } finally {
      surfaceGpu?.dispose();
      surface2d?.dispose();
      engineGpu.dispose();
      engine2d.dispose();
      globalThis.window = prevWindow;
      globalThis.requestAnimationFrame = prevRaf;
      globalThis.cancelAnimationFrame = prevCancelRaf;
      globalThis.GPUTextureUsage = prevGpuUsage;
      globalThis.ImageData = prevImageData;
      if (navDesc) {
        Object.defineProperty(globalThis, 'navigator', navDesc);
      } else {
        delete globalThis.navigator;
      }
    }
  });
});

suite('zenafx-web: richtext.wasm component (flow containers)', () => {
  test('draws each flow container as one run and copies its text joined', async () => {
    const {engine, runner} = await loadComponent('richtext');
    try {
      runner.frame(800, 600);
      const paragraphs = [
        'Rich text',
        'Text in a flow container is one piece of text. A phrase can be ' +
          'set apart, or be in another colour, or be larger, and the lines ' +
          'still break across all of it.',
        'A word that is half bold, like unbelievable, is still one word. ' +
          'Press on it twice.',
        'This note is centred.',
      ];
      const glyphs = engine
        .inspectFrame()
        .commands.filter((c) => c.type === 'glyphs');
      assert.deepEqual(
        glyphs.map((g) => g.text),
        paragraphs,
        'one run for each flow container, with its text nodes joined',
      );

      const ctrl = {shift: false, control: true, alt: false, meta: false};
      for (const [key, code] of [
        ['a', 'KeyA'],
        ['c', 'KeyC'],
      ]) {
        runner.key({
          down: true,
          key,
          code,
          modifiers: ctrl,
          repeat: false,
          text: null,
        });
        await runner.waitForDeliveries();
      }
      assert.equal(runner.clipboard.read(), paragraphs.join('\n'));
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite(
  'zenafx-web: styles.wasm component (platform style engine + watchers)',
  () => {
    const approxColor = (actual, expected) =>
      actual && expected.every((v, i) => Math.abs(actual[i] - v) < 0.01);

    const ACCENT = [0.18, 0.42, 0.92, 1.0];
    const SELECTED = [0.12, 0.72, 0.36, 1.0];

    test('resolves custom properties, scoped stylesheets, reactive tags, and watch-condition streams', async () => {
      const {engine, runner} = await loadComponent('styles');
      try {
        // Wide viewport (>= 600px): panel lays tiles in a row and watchCondition updates text to "Wide".
        runner.frame(800, 400);
        // Pump microtasks so the guest's `for await` watcher stream reads "Wide".
        await new Promise((r) => setTimeout(r, 10));
        runner.frame(800, 400);

        const wide = engine.inspectFrame();
        const wideQuads = wide.commands.filter((c) => c.type === 'quad');
        const wideGlyphs = wide.commands.filter((c) => c.type === 'glyphs');
        assert.equal(wideGlyphs[0].text, 'Wide');
        // Tiles sit side-by-side in a row (same y, second tile to the right).
        const tile1 = wideQuads[1];
        const tile2 = wideQuads[2];
        assert.ok(approxColor(tile1.bg, ACCENT));
        assert.ok(approxColor(tile2.bg, ACCENT));
        assert.equal(tile1.y, tile2.y);
        assert.ok(tile2.x > tile1.x);

        // Hover tile 1 -> border appears without waking guest.
        assert.equal(
          runner.pointer({
            type: 'moved',
            x: tile1.x + tile1.w / 2,
            y: tile1.y + tile1.h / 2,
          }),
          true,
        );
        runner.frame(800, 400);
        assert.equal(
          engine.inspectFrame().commands.filter((c) => c.type === 'quad')[1]
            .borderWidth,
          2,
        );
        assert.equal(runner.eventsDelivered, 0);

        // Click tile 1 -> toggles `selected` tag -> background switches to SELECTED.
        runner.pointer({
          type: 'button',
          x: tile1.x + tile1.w / 2,
          y: tile1.y + tile1.h / 2,
          button: 0,
          down: true,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 400);
        assert.ok(
          approxColor(
            engine.inspectFrame().commands.filter((c) => c.type === 'quad')[1]
              .bg,
            SELECTED,
          ),
        );

        // Narrow viewport (< 600px) -> tiles stack vertically and watcher updates text to "Narrow".
        runner.frame(400, 400);
        await new Promise((r) => setTimeout(r, 10));
        runner.frame(400, 400);
        const narrow = engine.inspectFrame();
        const narrowQuads = narrow.commands.filter((c) => c.type === 'quad');
        const narrowGlyphs = narrow.commands.filter((c) => c.type === 'glyphs');
        assert.equal(narrowGlyphs[0].text, 'Narrow');
        assert.ok(narrowQuads[2].y > narrowQuads[1].y);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });
  },
);

suite('zenafx-web: directives.wasm component', () => {
  test('loads and renders without waking the guest on resize', async () => {
    const {engine, runner} = await loadComponent('directives');
    try {
      runner.frame(800, 600);
      const info = engine.inspectFrame();
      assert.ok(
        info.commands.filter((c) => c.type === 'glyphs').length > 0,
        'expected text runs in directives demo',
      );
      assert.equal(runner.guestEntries, 1);
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite('zenafx-web: terminal.wasm component', () => {
  test('renders ANSI banner with monospace font, measures resize, edits cooked lines, and encodes raw VT keys', async () => {
    const {engine, runner} = await loadComponent('terminal');
    try {
      runner.frame(800, 600);
      await runner.waitForDeliveries();
      await new Promise((r) => setTimeout(r, 20));
      runner.frame(800, 600);

      const getTexts = () =>
        engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'glyphs')
          .map((c) => c.text);

      const initialTexts = getTexts();
      for (const expected of [
        '┌',
        'zenafx-terminal',
        'Bold',
        'Dim',
        'Italic',
        'Underline',
        'Inverse',
        '256-color',
        'truecolor',
        'ready',
      ]) {
        assert.ok(
          initialTexts.some((t) => t.includes(expected)),
          `expected ${expected} in terminal runs: ${JSON.stringify(initialTexts)}`,
        );
      }

      // Focus the terminal viewport by clicking inside it.
      runner.pointer({type: 'button', x: 400, y: 300, button: 0, down: true});
      await runner.waitForDeliveries();
      runner.pointer({type: 'button', x: 400, y: 300, button: 0, down: false});
      await runner.waitForDeliveries();
      runner.frame(800, 600);

      const sendKey = async (key, text = null, modifiers = {}) => {
        runner.key({
          down: true,
          key,
          code: key,
          modifiers: {
            shift: false,
            control: false,
            alt: false,
            meta: false,
            ...modifiers,
          },
          repeat: false,
          text,
        });
        await runner.waitForDeliveries();
        runner.frame(800, 600);
      };

      // Type a cooked command and submit.
      for (const ch of 'echo web-ok') {
        await sendKey(ch, ch);
      }
      await sendKey('Enter');
      assert.ok(
        getTexts().some((t) => t.includes('echo:echo web-ok')),
        `expected echo output, got: ${JSON.stringify(getTexts())}`,
      );

      // Enter raw mode, verify VT key encoding (`ArrowUp` -> `1b 5b 41`), then exit via Ctrl+C.
      for (const ch of 'raw') {
        await sendKey(ch, ch);
      }
      await sendKey('Enter');
      await sendKey('ArrowUp');
      assert.ok(
        getTexts().some((t) => t.includes('[raw 1b 5b 41]')),
        `expected raw VT ArrowUp sequence, got: ${JSON.stringify(getTexts())}`,
      );
      await sendKey('c', null, {control: true});
      assert.ok(
        getTexts().some((t) => t.includes('exited raw mode')),
        `expected Ctrl+C to exit raw mode, got: ${JSON.stringify(getTexts())}`,
      );

      // Verify resize updates the `(cols x rows)` status label.
      runner.frame(500, 320);
      await runner.waitForDeliveries();
      await new Promise((r) => setTimeout(r, 20));
      runner.frame(500, 320);
      const statusAfter = getTexts().find((t) => t.startsWith('size:')) ?? '';
      assert.match(statusAfter, /^size:\d+x\d+ /);
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite('zenafx-web: Phase 1 env, modifiers, and cancel parity', () => {
  test('cards.wasm loads with Role/set-state, handles setEnv, setModifiers, and pointer cancel', async () => {
    const {engine, runner} = await loadComponent('cards');
    try {
      runner.frame(800, 600);
      await runner.waitForDeliveries();
      const info = engine.inspectFrame();
      assert.ok(info.nodes > 0);
      assert.ok(
        info.commands.some(
          (c) => c.type === 'quad' && typeof c.opacity === 'number',
        ),
      );

      // Update host env and modifier state cleanly without errors.
      runner.setEnv({
        prefersDark: true,
        prefersReducedMotion: true,
        prefersHighContrast: false,
        isMac: true,
        textScale: 1.25,
      });
      runner.setModifiers({
        shift: true,
        control: false,
        alt: false,
        meta: false,
      });
      runner.pointer({type: 'button', x: 50, y: 50, button: 0, down: true});
      runner.pointer({type: 'cancel'});
      await runner.waitForDeliveries();
      runner.frame(800, 600);
    } finally {
      runner.dispose();
      engine.dispose();
    }
  });
});

suite(
  'zenafx-web: Phase 2 vectors, images, overlays, and text extensions',
  () => {
    const MINIMAL_1X1_PNG = new Uint8Array([
      0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d,
      0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
      0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4, 0x89, 0x00, 0x00, 0x00,
      0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
      0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00,
      0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]);

    const writeColor = (w, r, g, b, a) => {
      w.f32(r);
      w.f32(g);
      w.f32(b);
      w.f32(a);
    };

    const writeDefaultOwnBox = (w, widthPx, heightPx) => {
      for (const len of [widthPx, heightPx, null, null, null, null]) {
        if (len === null) {
          w.u8(0);
        } else {
          w.u8(1);
          w.f32(len);
        }
      }
      w.u8(0); // aspect-ratio none
      w.f32(0); // grow
      w.f32(1); // shrink
      w.u8(0); // align-self none
      for (let i = 0; i < 8; i++) w.f32(0); // padding + margin
      w.u8(0); // position Relative
      for (let i = 0; i < 4; i++) w.u8(0); // inset all Auto
      w.u8(0); // overflow-x Clip
      w.u8(0); // overflow-y Clip
      w.f32(1.0); // scale
    };

    const writeColumnFlexLayout = (w) => {
      w.u8(0); // Flex
      w.u8(1); // Column
      w.u8(0); // Start
      w.u8(0); // Start
      w.u8(0); // NoWrap
      w.f32(8); // gap
    };

    const writeNodeCommonTail = (w) => {
      w.u8(0); // cursor Default
      w.u8(0); // focusable
      w.u8(0); // editable
      w.u8(0); // unselectable
      w.u8(0); // watched
      w.u8(0); // semantics none
      w.u16(0); // states
    };

    test('renders Vector, Image, Text spans/decorations/carets, text queries, and Overlay dismissals', async () => {
      const engine = await createEngine();
      try {
        const badImg = engine.coreCreateImage(new Uint8Array([1, 2, 3]));
        assert.equal(badImg.ok, false);
        assert.ok(badImg.error.length > 0);

        const goodImg = engine.coreCreateImage(MINIMAL_1X1_PNG);
        assert.equal(goodImg.ok, true);
        const imgId = goodImg.value;
        assert.deepEqual(engine.coreImageSize(imgId), {width: 1, height: 1});

        const w = new BinaryWriter();
        w.u32(10); // 10 RenderOps

        // 1. Create root box (id=1)
        w.u8(0);
        w.u32(1);
        writeDefaultOwnBox(w, 320, 240);
        writeColumnFlexLayout(w);
        w.u8(0); // Nothing
        writeNodeCommonTail(w);

        // 2. Create Vector node (id=2)
        w.u8(0);
        w.u32(2);
        writeDefaultOwnBox(w, 32, 32);
        writeColumnFlexLayout(w);
        w.u8(3); // Vector
        w.f32(0);
        w.f32(0);
        w.f32(24);
        w.f32(24);
        w.u32(1); // 1 layer
        w.u8(1); // PathData::Svg
        w.string('M 2 2 L 22 12 L 2 22 Z');
        w.u8(1); // fill: Some
        w.u8(0); // CurrentColor
        w.f32(1.0);
        w.u8(0); // stroke: None
        w.u8(0); // NonZero
        writeColor(w, 0.1, 0.4, 0.9, 1.0);
        w.f32(1.0);
        writeNodeCommonTail(w);

        // 3. Create Image node (id=3)
        w.u8(0);
        w.u32(3);
        writeDefaultOwnBox(w, 32, 32);
        writeColumnFlexLayout(w);
        w.u8(4); // Image
        w.u32(imgId);
        w.u8(0); // Contain
        w.f32(1.0); // opacity
        w.f32(4.0); // corner-radius
        w.u8(0); // corner-radii none
        writeNodeCommonTail(w);

        // 4. Create Text node (id=4): "let value = bogus;"
        w.u8(0);
        w.u32(4);
        writeDefaultOwnBox(w, 260, null);
        writeColumnFlexLayout(w);
        w.u8(2); // Text
        w.string('let value = bogus;');
        w.string('sans-serif');
        w.f32(16);
        w.u16(400);
        w.u8(0); // italic
        writeColor(w, 0.1, 0.1, 0.1, 1.0);
        w.u8(0); // decoration None
        w.f32(0); // letter_spacing
        w.u8(0); // Normal
        w.u8(0); // Clip
        writeNodeCommonTail(w);

        // 5. Create Overlay box (id=5)
        w.u8(0);
        w.u32(5);
        writeDefaultOwnBox(w, 120, 40);
        writeColumnFlexLayout(w);
        w.u8(1); // Fill
        w.u8(1);
        writeColor(w, 0.15, 0.18, 0.24, 1.0); // background
        for (let i = 0; i < 2; i++) w.u8(0); // border_color, border_colors
        w.f32(0); // border_width
        w.u8(0); // border_widths
        w.f32(6); // corner_radius
        w.u8(0); // corner_radii
        w.f32(1.0); // opacity
        w.u8(0); // shadow
        w.u8(0); // outline
        writeNodeCommonTail(w);

        // 6. SetChildren(1, [2, 3, 4])
        w.u8(3);
        w.u32(1);
        w.u32(3);
        w.u32(2);
        w.u32(3);
        w.u32(4);

        // 7. SetRoot(Some(1))
        w.u8(2);
        w.u8(1);
        w.u32(1);

        // 8. SetTextSpans(4, [span 0..3 bold purple])
        w.u8(15);
        w.u32(4);
        w.u32(1);
        w.u32(0);
        w.u32(3);
        w.u8(1);
        writeColor(w, 0.7, 0.2, 0.8, 1.0);
        w.u8(1);
        w.u16(700);
        w.u8(0); // italic none
        w.u8(0); // font_family none
        w.u8(0); // underline none
        w.u8(0); // strikethrough none

        // 9. SetTextDecorations(4, [wavy underline 12..17])
        w.u8(16);
        w.u32(4);
        w.u32(1);
        w.u32(12);
        w.u32(17);
        w.u8(1);
        writeColor(w, 0.9, 0.15, 0.15, 0.15); // bg
        w.u8(0); // border_color none
        w.f32(0);
        w.f32(2);
        w.u8(3); // Wavy
        w.u8(1);
        writeColor(w, 0.9, 0.1, 0.1, 1.0);
        w.u8(0); // BehindText

        // 10. SetOverlay(5, Some(Menu anchored to 2))
        w.u8(14);
        w.u32(5);
        w.u8(1);
        w.u8(3); // Menu
        w.u8(1); // anchor: Some
        w.u32(2); // target node 2
        w.u8(9); // RightStart
        w.f32(8);
        w.f32(0);
        w.u8(1); // flip
        w.u8(1); // shift
        w.u8(0); // modal false
        w.u8(0); // scrim none
        w.u8(1); // dismiss_on_outside
        w.u8(1); // dismiss_on_escape

        engine.coreApply(w.finish());
        const frame = engine.drawFrame(320, 240);
        assert.ok(frame.commandCount > 0);
        const info = engine.inspectFrame();
        assert.ok(info.commands.some((c) => c.type === 'vector'));
        assert.ok(
          info.commands.some((c) => c.type === 'image' && c.id === imgId),
        );
        assert.ok(info.commands.some((c) => c.type === 'decoration'));
        assert.ok(countDarkPixels(engine.rgbaPixels()) > 50);

        // Text geometry queries
        assert.deepEqual(engine.coreTextWordBounds(4, 13), {
          start: 12,
          end: 17,
        });
        const rangeRects = engine.coreTextRangeRects(4, 0, 3);
        assert.ok(rangeRects.length >= 1 && rangeRects[0].width > 5);
        const caretRect = engine.coreTextCaretRect(4, 4);
        assert.ok(caretRect !== null && caretRect.height > 8);
        const hitIdx = engine.coreTextIndexAt(
          4,
          rangeRects[0].x + 2,
          rangeRects[0].y + 4,
        );
        assert.ok(hitIdx <= 3);

        // Overlay dismissals: OutsideClick & Escape
        const clickOut = engine.corePointer({
          type: 'button',
          x: 300,
          y: 220,
          button: 0,
          down: true,
        });
        assert.ok(
          clickOut.events.some(
            (e) =>
              e.kind === 'overlayDismissed' && e.id === 5 && e.reason === 0,
          ),
        );
        const escRes = engine.coreNoticeKey({
          down: true,
          key: 'Escape',
          code: 'Escape',
          modifiers: {shift: false, control: false, alt: false, meta: false},
          repeat: false,
          text: null,
        });
        assert.ok(
          escRes.events.some(
            (e) =>
              e.kind === 'overlayDismissed' && e.id === 5 && e.reason === 1,
          ),
        );

        engine.coreDropImage(imgId);
        assert.equal(engine.coreImageSize(imgId), null);
      } finally {
        engine.dispose();
      }
    });

    test('Canonical ABI memory copiers preserve vector layers, text spans/decorations/carets, and overlay args', () => {
      const srcMem = new WebAssembly.Memory({initial: 1});
      const dstMem = new WebAssembly.Memory({initial: 1});
      let heapTop = 64;
      const dstRealloc = (_ptr, _oldSize, align, newSize) => {
        const a = Math.max(1, align);
        heapTop = (heapTop + a - 1) & ~(a - 1);
        const p = heapTop;
        heapTop += newSize;
        return p;
      };

      // Write 1 VectorLayer (svg) at srcPtr=64
      const sView = new DataView(srcMem.buffer);
      const svgBytes = new TextEncoder().encode('M 0 0 L 10 10 Z');
      new Uint8Array(srcMem.buffer, 256, svgBytes.length).set(svgBytes);
      sView.setUint8(64, 1); // Svg
      sView.setUint32(68, 256, true);
      sView.setUint32(72, svgBytes.length, true);
      sView.setUint8(76, 1); // fill: Some
      sView.setUint8(80, 0); // CurrentColor
      sView.setFloat32(84, 0.75, true);
      sView.setUint8(100, 0); // stroke: None
      sView.setUint8(132, 1); // EvenOdd
      const layers = copyVectorLayersTo(srcMem, 64, 1, dstMem, dstRealloc);
      assert.equal(layers.len, 1);
      const dView = new DataView(dstMem.buffer);
      const dPtr = dView.getUint32(layers.ptr + 4, true);
      const dLen = dView.getUint32(layers.ptr + 8, true);
      assert.equal(dLen, svgBytes.length);
      assert.equal(
        new TextDecoder().decode(new Uint8Array(dstMem.buffer, dPtr, dLen)),
        'M 0 0 L 10 10 Z',
      );
      assert.equal(dView.getUint8(layers.ptr + 68), 1);

      // Transcode show-overlay args
      sView.setUint32(512, 7, true); // node=7
      sView.setUint8(516, 1); // hasAnchorNode=true
      sView.setUint32(520, 3, true); // anchorNode=3
      sView.setUint8(524, 2); // Popover
      sView.setUint8(528, 1); // hasAnchorSpec=true
      sView.setUint32(532, 11, true); // target=11
      sView.setUint8(536, 9); // RightStart
      sView.setFloat32(540, 6.0, true);
      sView.setFloat32(544, -2.0, true);
      sView.setUint8(548, 1); // flip
      sView.setUint8(549, 0); // shift
      sView.setUint8(552, 1); // modal
      sView.setUint8(556, 0); // scrim none
      sView.setUint8(576, 1); // dismissOutside
      sView.setUint8(577, 1); // dismissEscape
      const tr = transcodeShowOverlayArgs(srcMem, 512, dstMem, dstRealloc);
      assert.equal(tr.node, 7);
      const ovView = new DataView(dstMem.buffer);
      assert.equal(ovView.getUint32(tr.ptr, true), 7);
      assert.equal(ovView.getUint8(tr.ptr + 4), 2);
      assert.equal(ovView.getUint8(tr.ptr + 8), 1);
      assert.equal(ovView.getUint32(tr.ptr + 12, true), 3);
      assert.equal(ovView.getUint32(tr.ptr + 16, true), 11);
      assert.equal(ovView.getUint8(tr.ptr + 20), 9);
      assert.equal(ovView.getFloat32(tr.ptr + 24, true), 6.0);
      assert.equal(ovView.getFloat32(tr.ptr + 28, true), -2.0);
      assert.equal(ovView.getUint8(tr.ptr + 36), 1);
      assert.equal(ovView.getUint8(tr.ptr + 60), 1);
      assert.equal(ovView.getUint8(tr.ptr + 61), 1);

      // Copy TextSpan / RangeDecoration / TextCaret arrays
      const ffBytes = new TextEncoder().encode('monospace');
      new Uint8Array(srcMem.buffer, 640, ffBytes.length).set(ffBytes);
      sView.setUint32(700, 1, true);
      sView.setUint32(704, 5, true);
      sView.setUint8(736, 1); // font-family Some
      sView.setUint32(740, 640, true);
      sView.setUint32(744, ffBytes.length, true);
      const spans = copyTextSpansTo(srcMem, 700, 1, dstMem, dstRealloc);
      assert.equal(spans.len, 1);
      const ffDstPtr = ovView.getUint32(spans.ptr + 40, true);
      const ffDstLen = ovView.getUint32(spans.ptr + 44, true);
      assert.equal(
        new TextDecoder().decode(
          new Uint8Array(dstMem.buffer, ffDstPtr, ffDstLen),
        ),
        'monospace',
      );
      const decos = copyRangeDecorationsTo(srcMem, 800, 1, dstMem, dstRealloc);
      assert.equal(decos.len, 1);
      const carets = copyTextCaretsTo(srcMem, 900, 1, dstMem, dstRealloc);
      assert.equal(carets.len, 1);
    });
  },
);

suite(
  'zenafx-web: DevTools inspectTree, inspectState, and captureScreenshot',
  () => {
    test('inspectTree exposes box-model stats, measurement overlay runs, and cropped PNG bytes', async () => {
      const {engine, runner} = await loadComponent('cards');
      try {
        runner.frame(800, 600);
        const tree = engine.inspectTree();
        assert.equal(tree.width, 800);
        assert.equal(tree.height, 600);
        assert.ok(tree.nodes.length >= 4);
        assert.ok(tree.stats.totalNodes >= 4);

        const cards = tree.nodes.filter(
          (n) =>
            n.parent !== null &&
            n.bounds !== null &&
            n.bounds.width > 120 &&
            n.bounds.height > 80 &&
            n.bounds.width < 700,
        );
        assert.ok(cards.length >= 2);
        const baseGlyphs = engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'glyphs').length;

        // Capture full and cropped PNG before inspect overlay.
        const fullPng = engine.captureScreenshot(null, 1.0);
        assert.deepEqual([...fullPng.slice(0, 4)], [0x89, 0x50, 0x4e, 0x47]);

        const target = cards[0];
        const cropPng = engine.captureScreenshot(target.id, 1.0);
        assert.deepEqual([...cropPng.slice(0, 4)], [0x89, 0x50, 0x4e, 0x47]);
        const ihdr = new DataView(cropPng.buffer, cropPng.byteOffset + 16, 8);
        const cropW = ihdr.getUint32(0, false);
        const cropH = ihdr.getUint32(4, false);
        assert.ok(
          Math.abs(cropW - target.bounds.width) <= 2 &&
            Math.abs(cropH - target.bounds.height) <= 2,
          `expected crop size ~${target.bounds.width}x${target.bounds.height}, got ${cropW}x${cropH}`,
        );

        // Measurement overlay renders box-model bands and pixel label glyphs.
        engine.setInspectState({
          selected: cards[0].id,
          hovered: cards[1].id,
          measure: true,
        });
        runner.frame(800, 600);
        const measuredGlyphs = engine
          .inspectFrame()
          .commands.filter((c) => c.type === 'glyphs').length;
        assert.ok(measuredGlyphs > baseGlyphs);
      } finally {
        runner.dispose();
        engine.dispose();
      }
    });

    test('supports OwnBox.scale transforms, core/platform node+text metrics, marks, traversal, and forced states', async () => {
      const writeBox = (w, widthPx, heightPx, scale = 1.0) => {
        for (const len of [widthPx, heightPx, null, null, null, null]) {
          if (len === null) {
            w.u8(0);
          } else {
            w.u8(1);
            w.f32(len);
          }
        }
        w.u8(0);
        w.f32(0);
        w.f32(1);
        w.u8(0);
        for (let i = 0; i < 8; i++) w.f32(0);
        w.u8(0);
        for (let i = 0; i < 4; i++) w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(scale);
      };
      const writeColFlex = (w) => {
        w.u8(0);
        w.u8(1);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(8);
      };
      const writeCommon = (w) => {
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.u16(0);
      };

      const engine = await createEngine();
      try {
        // 1. Test coreApply OwnBox.scale=2.0 + coreNodeMetrics + coreTextMetrics + PushTransform/PopTransform
        const w = new BinaryWriter();
        w.u32(4); // 4 ops: create root, create scaled text, set-children, set-root

        // create root(1)
        w.u8(0);
        w.u32(1);
        writeBox(w, 400, 240, 1.0);
        writeColFlex(w);
        w.u8(1); // BoxStyle
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.f32(1);
        w.u8(0);
        w.u8(0);
        writeCommon(w);

        // create scaled text(2) with scale=2.0
        w.u8(0);
        w.u32(2);
        writeBox(w, null, null, 2.0);
        writeColFlex(w);
        w.u8(2); // NodeStyle::Text
        w.string('Ag');
        w.string('system-ui');
        w.f32(18.0);
        w.u16(400);
        w.u8(0);
        w.f32(0);
        w.f32(0);
        w.f32(0);
        w.f32(1);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.u8(0);
        writeCommon(w);

        // set-children(1, [2])
        w.u8(3);
        w.u32(1);
        w.u32(1);
        w.u32(2);

        // set-root(some 1)
        w.u8(2);
        w.u8(1);
        w.u32(1);

        engine.coreApply(w.finish());
        engine.drawFrame(400, 240, [1, 1, 1, 1]);

        const frame = engine.inspectFrame();
        assert.ok(
          frame.commands.some(
            (c) => c.type === 'pushTransform' && Math.abs(c.scale - 2.0) < 1e-4,
          ),
        );
        assert.ok(frame.commands.some((c) => c.type === 'popTransform'));

        const nm = engine.coreNodeMetrics(2);
        assert.ok(nm !== null);
        assert.ok(Math.abs(nm.scale - 2.0) < 1e-4);
        assert.ok(
          Math.abs(nm.visualBounds.width - nm.designBounds.width * 2.0) < 0.1,
        );

        const tm = engine.coreTextMetrics(2);
        assert.ok(tm !== null);
        assert.ok(
          tm.width > 0 && tm.height > 0 && tm.ascent > 0 && tm.capHeight > 0,
        );
        assert.equal(engine.coreTextMetrics(1), null);
      } finally {
        engine.dispose();
      }

      // 2. Test PlatformRuntime query/mark/forced-state ABI
      const platformMod = await PlatformModule.compile(
        fs.readFileSync(platformWasmPath),
      );
      const eng2 = await createEngine();
      try {
        const plat = await platformMod.instantiate(eng2);
        const rootId = plat.root();
        const mem = new WebAssembly.Memory({initial: 2});
        let top = 256;
        const realloc = (_p, _o, align, sz) => {
          const a = Math.max(1, align);
          top = (top + a - 1) & ~(a - 1);
          const p = top;
          top += sz;
          return p;
        };
        const mBytes = new TextEncoder().encode('hero-root');
        new Uint8Array(mem.buffer, 64, mBytes.length).set(mBytes);
        assert.equal(
          plat.setMarkFromGuest(mem, rootId, 0, 64, mBytes.length),
          true,
        );
        plat.resolveLogicalToGuest(mem, rootId, 0, 128);
        const v = new DataView(mem.buffer);
        assert.equal(v.getUint8(128), 1);
        const resolvedRoot = v.getUint32(132, true);
        assert.equal(resolvedRoot, rootId);

        plat.findLogicalNodesFromGuest(
          mem,
          realloc,
          resolvedRoot,
          true,
          64,
          mBytes.length,
          160,
        );
        const listLen = v.getUint32(164, true);
        assert.equal(listLen, 1);

        plat.drawWithOwed(400, 300, [1, 1, 1, 1]);
        plat.logicalNodeMetricsToGuest(mem, resolvedRoot, false, 0, 192);
        assert.equal(v.getUint8(192), 1);
        assert.ok(Math.abs(v.getFloat32(196 + 104, true) - 1.0) < 1e-4);

        assert.equal(
          plat.setForcedStates(
            rootId,
            0,
            true,
            true,
            false,
            false,
            false,
            false,
            true,
          ),
          true,
        );
      } finally {
        eng2.dispose();
      }
    });

    test('tracks focus-visible modality across coreMoveFocus/corePointer/coreFocus and paints caret for empty editable text inside hidden overflow', async () => {
      const writeBox = (w, widthPx, heightPx, overflowX = 0) => {
        for (const len of [widthPx, heightPx, null, null, null, null]) {
          if (len === null) {
            w.u8(0);
          } else {
            w.u8(1);
            w.f32(len);
          }
        }
        w.u8(0);
        w.f32(0);
        w.f32(1);
        w.u8(0);
        for (let i = 0; i < 8; i++) w.f32(0);
        w.u8(0);
        for (let i = 0; i < 4; i++) w.u8(0);
        w.u8(overflowX);
        w.u8(0);
        w.f32(1.0);
      };
      const writeCommon = (w, focusable, editable) => {
        w.u8(0); // cursor: None
        w.u8(focusable ? 1 : 0);
        w.u8(editable ? 1 : 0);
        w.u8(0); // unselectable
        w.u8(0); // watched
        w.u8(0); // opt_semantics: None
        w.u16(0); // states
      };
      const engine = await createEngine();
      try {
        const w = new BinaryWriter();
        w.u32(8);

        // 1: container with Overflow::Hidden (1) on X
        w.u8(0);
        w.u32(1);
        writeBox(w, 300, 120, 1);
        w.u8(0);
        w.u8(1); // Column
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(4);
        w.u8(1); // BoxStyle
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.f32(1);
        w.u8(0);
        w.u8(0);
        writeCommon(w, false, false);

        // 2: focusable non-editable box
        w.u8(0);
        w.u32(2);
        writeBox(w, 120, 32, 0);
        w.u8(0);
        w.u8(1);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(0);
        w.u8(1);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.f32(1);
        w.u8(0);
        w.u8(0);
        writeCommon(w, true, false);

        // 3: empty editable Text inside Overflow::Hidden wrapper (node 1)
        w.u8(0);
        w.u32(3);
        writeBox(w, null, null, 0);
        w.u8(0);
        w.u8(1);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.f32(0);
        w.u8(2); // Text
        w.string('');
        w.string('system-ui');
        w.f32(14);
        w.u16(400);
        w.u8(0);
        w.f32(0);
        w.f32(0);
        w.f32(0);
        w.f32(1);
        w.u8(0);
        w.f32(0);
        w.u8(0);
        w.u8(0);
        writeCommon(w, true, true);

        // SetWatched(2, FOCUS(4) | FOCUS_VISIBLE(32))
        w.u8(11);
        w.u32(2);
        w.u8(36);

        // SetChildren(1, [2, 3])
        w.u8(3);
        w.u32(1);
        w.u32(2);
        w.u32(2);
        w.u32(3);

        // SetRoot(Some 1)
        w.u8(2);
        w.u8(1);
        w.u32(1);

        // SetTextCarets(3, [{ offset: 0, style: Bar(0), color: blue }])
        w.u8(17);
        w.u32(3);
        w.u32(1);
        w.u32(0);
        w.u8(0);
        w.f32(0.1);
        w.f32(0.3);
        w.f32(0.9);
        w.f32(1.0);

        // SetWatched(3, FOCUS | FOCUS_VISIBLE)
        w.u8(11);
        w.u32(3);
        w.u8(36);

        engine.coreApply(w.finish());
        engine.drawFrame(300, 120, [1, 1, 1, 1]);

        const mv = engine.coreMoveFocus(false);
        assert.ok(
          mv.events.some(
            (e) => e.kind === 'focusVisible' && e.focusVisible === true,
          ),
        );

        const clickOut = engine.corePointer({
          type: 'button',
          x: 20,
          y: 16,
          button: 0,
          down: true,
        });
        assert.ok(
          clickOut.events.some(
            (e) => e.kind === 'focusVisible' && e.focusVisible === false,
          ),
        );
        const asyncFocus = engine.coreFocus(2);
        assert.equal(asyncFocus.focusVisible, false);

        engine.coreNoticeKey({
          key: 'Tab',
          code: 'Tab',
          text: null,
          down: true,
          repeat: false,
          modifiers: {},
        });
        const kbFocus = engine.coreFocus(2);
        assert.equal(kbFocus.focusVisible, true);

        // Focus empty editable text inside Overflow::Hidden wrapper and verify caret quad emits.
        const edFocus = engine.coreFocus(3);
        assert.equal(edFocus.focusVisible, true);
        engine.drawFrame(300, 120, [1, 1, 1, 1]);
        const cmds = engine.inspectFrame().commands;
        const caret = cmds.find(
          (c) => c.type === 'quad' && c.w > 0.5 && c.w <= 3.0 && c.h > 8.0,
        );
        assert.ok(
          caret,
          'expected caret quad for focused empty text inside hidden overflow',
        );
      } finally {
        engine.dispose();
      }
    });
  },
);

suite('zenafx-web: browser bundle compatibility', () => {
  test('src/ modules contain no node: builtin imports', () => {
    const srcDir = path.join(pkgRoot, 'src');
    for (const name of fs.readdirSync(srcDir)) {
      if (!name.endsWith('.js')) continue;
      const content = fs.readFileSync(path.join(srcDir, name), 'utf8');
      assert.doesNotMatch(
        content,
        /['"]node:/,
        `packages/zenafx-web/src/${name} must stay browser-compatible (no node: imports)`,
      );
    }
  });
});
