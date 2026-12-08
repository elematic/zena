/**
 * Browser `<canvas>` surface for ZenaFX (`ZenaFxCanvasSurface`).
 *
 * Implements the web bottom layer corresponding to `packages/zenafx/src/ui/surface.rs`:
 * - Demand-driven redraw via `requestAnimationFrame` (stays completely idle
 *   when nothing is dirty, matching native `ControlFlow::Wait`).
 * - Supports both Canvas 2D (`putImageData`) and WebGPU (`writeTexture` +
 *   fullscreen WGSL blit) presentation backends.
 * - Handles `ResizeObserver`, `devicePixelRatio`, and pointer/wheel input.
 */

import {ZenaFxAriaBridge} from './aria-bridge.js';
import {ZenaFxComponentRunner} from './component-runner.js';

const WEBGPU_BLIT_WGSL = /* wgsl */ `
struct VsOut {
  @builtin(position) pos: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) idx: u32) -> VsOut {
  var positions = array<vec2<f32>, 3>(
    vec2<f32>(-1.0, -3.0),
    vec2<f32>(3.0, 1.0),
    vec2<f32>(-1.0, 1.0),
  );
  var uvs = array<vec2<f32>, 3>(
    vec2<f32>(0.0, 2.0),
    vec2<f32>(2.0, 0.0),
    vec2<f32>(0.0, 0.0),
  );
  var out: VsOut;
  out.pos = vec4<f32>(positions[idx], 0.0, 1.0);
  out.uv = uvs[idx];
  return out;
}

@group(0) @binding(0) var frameSampler: sampler;
@group(0) @binding(1) var frameTexture: texture_2d<f32>;

@fragment
fn fs(in: VsOut) -> @location(0) vec4<f32> {
  return textureSample(frameTexture, frameSampler, in.uv);
}
`;

/**
 * WebGPU texture presenter: uploads Vello CPU's premultiplied RGBA8 framebuffer
 * directly from Wasm linear memory to a `GPUTexture` and blits to the canvas.
 */
class WebGpuPresenter {
  #device;
  #context;
  #pipeline;
  #sampler;
  #texture = null;
  #bindGroup = null;
  #texWidth = 0;
  #texHeight = 0;

  constructor(device, context, format) {
    this.#device = device;
    this.#context = context;
    const shader = device.createShaderModule({code: WEBGPU_BLIT_WGSL});
    this.#pipeline = device.createRenderPipeline({
      layout: 'auto',
      vertex: {module: shader, entryPoint: 'vs'},
      fragment: {
        module: shader,
        entryPoint: 'fs',
        targets: [{format}],
      },
      primitive: {topology: 'triangle-list'},
    });
    this.#sampler = device.createSampler({
      magFilter: 'nearest',
      minFilter: 'nearest',
    });
  }

  static async create(canvas) {
    if (typeof navigator === 'undefined' || !navigator.gpu) {
      return null;
    }
    try {
      const adapter = await navigator.gpu.requestAdapter();
      if (!adapter) {
        console.warn(
          '[zenafx-web] WebGPU: no adapter available; falling back to Canvas 2D',
        );
        return null;
      }
      const device = await adapter.requestDevice();
      const context = canvas.getContext('webgpu');
      if (!context) {
        console.warn(
          '[zenafx-web] WebGPU: canvas.getContext("webgpu") returned null (canvas may already have a 2d context); falling back to Canvas 2D',
        );
        device.destroy?.();
        return null;
      }
      const format = navigator.gpu.getPreferredCanvasFormat();
      context.configure({device, format, alphaMode: 'premultiplied'});
      return new WebGpuPresenter(device, context, format);
    } catch (err) {
      console.warn(
        '[zenafx-web] WebGPU initialization failed; falling back to Canvas 2D:',
        err,
      );
      return null;
    }
  }

  #ensureTexture(width, height) {
    if (
      this.#texWidth === width &&
      this.#texHeight === height &&
      this.#texture
    ) {
      return false;
    }
    this.#texture?.destroy();
    this.#texture = this.#device.createTexture({
      size: [width, height, 1],
      format: 'rgba8unorm',
      usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST,
    });
    this.#bindGroup = this.#device.createBindGroup({
      layout: this.#pipeline.getBindGroupLayout(0),
      entries: [
        {binding: 0, resource: this.#sampler},
        {binding: 1, resource: this.#texture.createView()},
      ],
    });
    this.#texWidth = width;
    this.#texHeight = height;
    return true;
  }

  present(engine, width, height, damage = null, forceFull = false) {
    const recreated = this.#ensureTexture(width, height);
    if (!recreated && !forceFull && damage === null) {
      return false;
    }
    const bytes = engine.premulPixels();
    let dx = 0;
    let dy = 0;
    let dw = width;
    let dh = height;
    if (!recreated && !forceFull && damage) {
      dx = Math.max(0, Math.min(width, damage.x));
      dy = Math.max(0, Math.min(height, damage.y));
      dw = Math.max(0, Math.min(width - dx, damage.width));
      dh = Math.max(0, Math.min(height - dy, damage.height));
      if (dw === 0 || dh === 0) {
        return false;
      }
    }
    const bytesPerRow = width * 4;
    const offset = (dy * width + dx) * 4;
    this.#device.queue.writeTexture(
      {texture: this.#texture, origin: {x: dx, y: dy, z: 0}},
      bytes,
      {offset, bytesPerRow, rowsPerImage: height},
      {width: dw, height: dh, depthOrArrayLayers: 1},
    );
    const encoder = this.#device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: this.#context.getCurrentTexture().createView(),
          loadOp: 'clear',
          storeOp: 'store',
          clearValue: {r: 1, g: 1, b: 1, a: 1},
        },
      ],
    });
    pass.setPipeline(this.#pipeline);
    pass.setBindGroup(0, this.#bindGroup);
    pass.draw(3);
    pass.end();
    this.#device.queue.submit([encoder.finish()]);
    return true;
  }

  dispose() {
    this.#texture?.destroy();
    this.#texture = null;
    this.#bindGroup = null;
    this.#context?.unconfigure?.();
    this.#device?.destroy?.();
  }
}

/**
 * Canvas 2D presenter: blits unpremultiplied RGBA8 pixels via `putImageData`.
 */
class Canvas2dPresenter {
  #ctx;
  #imageData = null;
  #lastWidth = 0;
  #lastHeight = 0;

  constructor(canvas) {
    const ctx = canvas.getContext('2d', {alpha: false});
    if (!ctx) {
      throw new Error('Could not acquire 2D canvas context');
    }
    this.#ctx = ctx;
  }

  present(engine, width, height, damage = null, forceFull = false) {
    const resized = width !== this.#lastWidth || height !== this.#lastHeight;
    const full = resized || forceFull;
    if (!full && damage === null) {
      return false;
    }
    const pixels = engine.rgbaPixels();
    const canZeroCopy =
      typeof ImageData === 'function' &&
      (typeof SharedArrayBuffer === 'undefined' ||
        !(pixels.buffer instanceof SharedArrayBuffer));
    let img;
    if (canZeroCopy) {
      img = new ImageData(pixels, width, height);
    } else {
      if (
        !this.#imageData ||
        this.#imageData.width !== width ||
        this.#imageData.height !== height
      ) {
        this.#imageData = this.#ctx.createImageData(width, height);
      }
      this.#imageData.data.set(pixels);
      img = this.#imageData;
    }
    if (!full && damage) {
      const dx = Math.max(0, Math.min(width, damage.x));
      const dy = Math.max(0, Math.min(height, damage.y));
      const dw = Math.max(0, Math.min(width - dx, damage.width));
      const dh = Math.max(0, Math.min(height - dy, damage.height));
      if (dw === 0 || dh === 0) {
        return false;
      }
      this.#ctx.putImageData(img, 0, 0, dx, dy, dw, dh);
    } else {
      this.#ctx.putImageData(img, 0, 0);
    }
    this.#lastWidth = width;
    this.#lastHeight = height;
    return true;
  }

  dispose() {}
}

/**
 * Interactive browser surface connecting an HTML `<canvas>` to a `RenderEngine`
 * and optional `ZenaFxComponentRunner`.
 */
export class ZenaFxCanvasSurface {
  #canvas;
  #engine;
  /** @type {ZenaFxComponentRunner | null} */
  #runner = null;
  #presenter;
  #backendName;
  #onFrame;
  #background;
  /** @type {ZenaFxAriaBridge | null} */
  #aria = null;

  #rafId = 0;
  #frames = 0;
  #disposed = false;
  #presentedOnce = false;
  #shownCursor = 'default';
  #resizeObserver = null;
  #abortController = new AbortController();
  #ariaSyncDelayMs;
  #ariaTimer = null;
  #ariaPending = false;
  #ariaForceDirty = true;
  #lastAriaKey = '';

  constructor(canvas, engine, presenter, backendName, options = {}) {
    this.#canvas = canvas;
    this.#engine = engine;
    this.#presenter = presenter;
    this.#backendName = backendName;
    this.#onFrame = options.onFrame ?? (() => {});
    this.#background = options.background ?? {r: 1, g: 1, b: 1, a: 1};
    this.#ariaSyncDelayMs =
      typeof options.ariaSyncDelayMs === 'number'
        ? options.ariaSyncDelayMs
        : 120;

    const doc = options.document ?? globalThis.document ?? null;
    if (options.aria !== false && (doc || options.ariaRoot)) {
      this.#aria = new ZenaFxAriaBridge({
        document: doc,
        root: options.ariaRoot,
        onClick: (nodeId) => {
          if (!this.#runner) return;
          this.#ariaForceDirty = true;
          if (this.#runner.clickNode(nodeId)) {
            this.requestRedraw();
          }
        },
        onFocus: (nodeId) => {
          if (!this.#runner) return;
          this.#ariaForceDirty = true;
          if (this.#runner.focusNode(nodeId)) {
            this.requestRedraw();
          }
        },
        onSetValue: (nodeId, value) => {
          if (!this.#runner) return;
          this.#ariaForceDirty = true;
          if (this.#runner.setNodeValue(nodeId, value)) {
            this.requestRedraw();
          }
        },
        onScrollIntoView: (nodeId) => {
          if (!this.#runner) return;
          this.#ariaForceDirty = true;
          if (this.#runner.scrollNodeIntoView(nodeId)) {
            this.requestRedraw();
          }
        },
      });
      this.#aria.attachAfter(canvas);
    }

    this.#bindEvents();
  }

  /**
   * Create a surface attached to `canvas`.
   *
   * Defaults to WebGPU when available, falling back automatically to Canvas 2D.
   * Pass `{backend: 'canvas2d'}` to force Canvas 2D.
   *
   * Note: per the HTML Canvas spec, a `<canvas>` element permanently locks its
   * context type on the first `getContext()` call. Pass a freshly created
   * `<canvas>` element when switching between `'canvas2d'` and `'webgpu'`.
   *
   * @param {HTMLCanvasElement} canvas
   * @param {import('./engine-bridge.js').RenderEngine} engine
   * @param {{backend?: 'canvas2d' | 'webgpu', onFrame?: (stats: any) => void, background?: {r: number, g: number, b: number, a: number}, ariaSyncDelayMs?: number}} [options]
   */
  static async create(canvas, engine, options = {}) {
    let presenter = null;
    let backendName = 'canvas2d';
    if (options.backend !== 'canvas2d') {
      presenter = await WebGpuPresenter.create(canvas);
      if (presenter) {
        backendName = 'webgpu';
      }
    }
    if (!presenter) {
      presenter = new Canvas2dPresenter(canvas);
      backendName = 'canvas2d';
    }
    return new ZenaFxCanvasSurface(
      canvas,
      engine,
      presenter,
      backendName,
      options,
    );
  }

  get backend() {
    return this.#backendName;
  }

  get frames() {
    return this.#frames;
  }

  get runner() {
    return this.#runner;
  }

  get aria() {
    return this.#aria;
  }

  /**
   * Load an unmodified ZenaFX `.wasm` component onto this surface.
   * @param {Uint8Array | ArrayBuffer} componentBytes
   * @param {ConstructorParameters<typeof ZenaFxComponentRunner>[1]} [runnerOptions]
   */
  async loadComponent(componentBytes, runnerOptions = {}) {
    this.#clearAriaTimer();
    this.#ariaForceDirty = true;
    this.#lastAriaKey = '';
    this.#presentedOnce = false;
    this.#runner?.dispose();
    this.#syncCanvasSize();
    let memoryClipboard = null;
    const clipboard = {
      read: () => memoryClipboard,
      write: (text) => {
        memoryClipboard = text;
        if (
          typeof navigator !== 'undefined' &&
          navigator.clipboard &&
          typeof navigator.clipboard.writeText === 'function'
        ) {
          navigator.clipboard.writeText(text).catch(() => {});
        }
      },
    };
    const runner = new ZenaFxComponentRunner(this.#engine, {
      ...runnerOptions,
      clipboard: runnerOptions.clipboard ?? clipboard,
      onWake: () => {
        runnerOptions.onWake?.();
        this.#syncCursor();
        this.requestRedraw();
      },
    });
    this.#runner = runner;
    await runner.load(componentBytes);
    this.#syncMediaEnv();
    this.#syncCursor();
    this.requestRedraw();
    return runner;
  }

  #syncMediaEnv() {
    if (!this.#runner || typeof window === 'undefined' || !window.matchMedia) {
      return;
    }
    const platform =
      typeof navigator !== 'undefined'
        ? (navigator.userAgentData?.platform ?? navigator.platform ?? '')
        : '';
    const isMac = /mac/i.test(platform);
    const dark = window.matchMedia('(prefers-color-scheme: dark)');
    const motion = window.matchMedia('(prefers-reduced-motion: reduce)');
    const contrast = window.matchMedia('(prefers-contrast: more)');
    const pushEnv = () => {
      if (!this.#runner || this.#disposed) return;
      const dirty = this.#runner.setEnv({
        prefersDark: Boolean(dark.matches),
        prefersReducedMotion: Boolean(motion.matches),
        prefersHighContrast: Boolean(contrast.matches),
        isMac,
        textScale: 1.0,
      });
      if (dirty) {
        this.requestRedraw();
      }
    };
    pushEnv();
    const {signal} = this.#abortController;
    dark.addEventListener?.('change', pushEnv, {signal});
    motion.addEventListener?.('change', pushEnv, {signal});
    contrast.addEventListener?.('change', pushEnv, {signal});
  }

  /**
   * Show the built-in Rust "Hello, world" scene (no guest component).
   * @param {string} [message]
   */
  loadHelloDemo(message) {
    this.#clearAriaTimer();
    this.#presentedOnce = false;
    this.#runner?.dispose();
    this.#runner = null;
    this.#syncCanvasSize();
    this.#engine.loadHelloDemo(message);
    this.requestRedraw();
  }

  /**
   * Schedule one frame on the next animation frame (coalesced).
   */
  requestRedraw() {
    if (this.#disposed || this.#rafId !== 0) return;
    this.#rafId = requestAnimationFrame(() => {
      this.#rafId = 0;
      this.#renderFrame();
    });
  }

  #syncCanvasSize() {
    const dpr = Math.max(1, window.devicePixelRatio || 1);
    const rect = this.#canvas.getBoundingClientRect();
    const logicalW = Math.max(1, Math.round(rect.width));
    const logicalH = Math.max(1, Math.round(rect.height));
    const physW = Math.max(1, Math.round(logicalW * dpr));
    const physH = Math.max(1, Math.round(logicalH * dpr));
    let resized = false;
    if (this.#canvas.width !== physW || this.#canvas.height !== physH) {
      this.#canvas.width = physW;
      this.#canvas.height = physH;
      resized = true;
    }
    this.#engine.setScale(dpr);
    return {
      width: logicalW,
      height: logicalH,
      physWidth: physW,
      physHeight: physH,
      scale: dpr,
      resized,
    };
  }

  #renderFrame() {
    if (this.#disposed) return;
    const {width, height, physWidth, physHeight, scale, resized} =
      this.#syncCanvasSize();
    const t0 = performance.now();
    const result = this.#runner
      ? this.#runner.frame(width, height, this.#background)
      : this.#engine.drawFrame(width, height, this.#background);
    const damage = this.#engine.damageRect();
    const forceFull = resized || !this.#presentedOnce;
    const presented = this.#presenter.present(
      this.#engine,
      physWidth,
      physHeight,
      damage,
      forceFull,
    );
    if (presented) {
      this.#presentedOnce = true;
    }
    this.#syncCursor();
    const solves = this.#engine.solves();
    const nodes = this.#engine.nodeCount();
    const guestEntries = this.#runner?.guestEntries ?? 0;
    const eventsDelivered = this.#runner?.eventsDelivered ?? 0;
    this.#scheduleAriaSync(solves, nodes, guestEntries, eventsDelivered);
    const elapsedMs = performance.now() - t0;
    this.#frames += 1;

    this.#onFrame({
      frames: this.#frames,
      width: result.width,
      height: result.height,
      scale,
      commandCount: result.commandCount,
      solves,
      nodes,
      guestEntries,
      eventsDelivered,
      presented,
      frameTimeMs: elapsedMs,
      backend: this.#backendName,
    });

    if (this.#engine.isDirty()) {
      this.requestRedraw();
    }
  }

  #canvasCoords(event) {
    const rect = this.#canvas.getBoundingClientRect();
    const dpr = this.#canvas.width / Math.max(1, rect.width);
    return {
      x: event.clientX - rect.left,
      y: event.clientY - rect.top,
      dpr,
    };
  }

  #syncCursor() {
    const next = this.#engine.cursor();
    if (next !== this.#shownCursor) {
      this.#shownCursor = next;
      if (this.#canvas.style) {
        this.#canvas.style.cursor = next;
      }
    }
  }

  #clearAriaTimer() {
    if (this.#ariaTimer !== null) {
      clearTimeout(this.#ariaTimer);
      this.#ariaTimer = null;
    }
    this.#ariaPending = false;
  }

  #scheduleAriaSync(solves, nodes, guestEntries, eventsDelivered) {
    if (!this.#aria || !this.#runner) return;
    const key = `${solves}:${nodes}:${guestEntries}:${eventsDelivered}`;
    if (!this.#ariaForceDirty && key === this.#lastAriaKey) {
      return;
    }
    this.#lastAriaKey = key;
    this.#ariaForceDirty = false;
    if (this.#ariaSyncDelayMs <= 0) {
      this.#syncAria(1);
      return;
    }
    this.#ariaPending = true;
    if (this.#ariaTimer !== null) {
      clearTimeout(this.#ariaTimer);
    }
    this.#ariaTimer = setTimeout(() => {
      this.#ariaTimer = null;
      this.#ariaPending = false;
      if (!this.#disposed) {
        this.#syncAria(1);
      }
    }, this.#ariaSyncDelayMs);
  }

  /**
   * Immediately run any pending debounced ARIA mirror synchronization.
   */
  flushAria() {
    if (!this.#aria || !this.#runner || this.#disposed) return;
    const wasPending = this.#ariaPending || this.#ariaForceDirty;
    this.#clearAriaTimer();
    this.#ariaForceDirty = false;
    if (wasPending) {
      this.#syncAria(1);
    }
  }

  #syncAria(scale) {
    if (!this.#aria || !this.#runner) return;
    this.#aria.sync(this.#engine.inspectA11y(), scale);
  }

  #bindEvents() {
    const {signal} = this.#abortController;
    const canvas = this.#canvas;

    // Make the canvas focusable so keyboard shortcuts, Tab focus traversal,
    // text editing, and clipboard paste reach it when clicked.
    if (typeof canvas.tabIndex === 'number' && canvas.tabIndex < 0) {
      canvas.tabIndex = 0;
    } else if (canvas.tabIndex === undefined) {
      canvas.tabIndex = 0;
    }
    if (canvas.style) {
      canvas.style.outline = 'none';
    }

    if (typeof ResizeObserver !== 'undefined') {
      this.#resizeObserver = new ResizeObserver(() => {
        this.#syncCanvasSize();
        this.requestRedraw();
      });
      this.#resizeObserver.observe(canvas);
    }

    const pointerMods = (e) => ({
      shift: Boolean(e.shiftKey),
      control: Boolean(e.ctrlKey),
      alt: Boolean(e.altKey),
      meta: Boolean(e.metaKey),
    });

    canvas.addEventListener(
      'pointermove',
      (e) => {
        if (!this.#runner) return;
        const {x, y} = this.#canvasCoords(e);
        const dirty = this.#runner.pointer({
          type: 'moved',
          x,
          y,
          modifiers: pointerMods(e),
        });
        this.#syncCursor();
        if (dirty) {
          this.requestRedraw();
        }
      },
      {signal},
    );

    canvas.addEventListener(
      'pointerdown',
      (e) => {
        if (!this.#runner) return;
        canvas.focus?.({preventScroll: true});
        if (e.button === 0 && e.pointerId !== undefined) {
          try {
            canvas.setPointerCapture?.(e.pointerId);
          } catch {
            // ignore synthetic events without an active pointer
          }
        }
        const {x, y} = this.#canvasCoords(e);
        const dirty = this.#runner.pointer({
          type: 'button',
          x,
          y,
          button: e.button,
          down: true,
          modifiers: pointerMods(e),
        });
        this.#syncCursor();
        if (dirty) {
          this.requestRedraw();
        }
      },
      {signal},
    );

    canvas.addEventListener(
      'pointerup',
      (e) => {
        if (!this.#runner) return;
        if (
          e.button === 0 &&
          e.pointerId !== undefined &&
          canvas.hasPointerCapture?.(e.pointerId)
        ) {
          try {
            canvas.releasePointerCapture?.(e.pointerId);
          } catch {
            // ignore
          }
        }
        const {x, y} = this.#canvasCoords(e);
        const dirty = this.#runner.pointer({
          type: 'button',
          x,
          y,
          button: e.button,
          down: false,
          modifiers: pointerMods(e),
        });
        this.#syncCursor();
        if (dirty) {
          this.requestRedraw();
        }
      },
      {signal},
    );

    canvas.addEventListener(
      'pointercancel',
      () => {
        if (!this.#runner) return;
        const dirty = this.#runner.pointer({type: 'cancel'});
        this.#syncCursor();
        if (dirty) {
          this.requestRedraw();
        }
      },
      {signal},
    );

    canvas.addEventListener(
      'pointerleave',
      () => {
        if (!this.#runner) return;
        const dirty = this.#runner.pointer({type: 'left'});
        this.#syncCursor();
        if (dirty) {
          this.requestRedraw();
        }
      },
      {signal},
    );

    canvas.addEventListener(
      'wheel',
      (e) => {
        if (!this.#runner) return;
        e.preventDefault();
        const {x, y} = this.#canvasCoords(e);
        const rect = this.#canvas.getBoundingClientRect();
        // DOM deltaMode: 0 = pixel, 1 = line (~48px), 2 = page
        const mult =
          e.deltaMode === 1
            ? 48
            : e.deltaMode === 2
              ? Math.max(1, rect.height)
              : 1;
        const dirty = this.#runner.pointer({
          type: 'wheel',
          x,
          y,
          dx: e.deltaX * mult,
          dy: e.deltaY * mult,
          modifiers: pointerMods(e),
        });
        this.#syncCursor();
        if (dirty) {
          this.requestRedraw();
        }
      },
      {signal, passive: false},
    );

    const toKeyEvent = (e, down) => {
      const modifiers = {
        shift: Boolean(e.shiftKey),
        control: Boolean(e.ctrlKey),
        alt: Boolean(e.altKey),
        meta: Boolean(e.metaKey),
      };
      const key = e.key ?? '';
      // Printable text typed by this press (matching native `typed()`).
      const text =
        down &&
        !modifiers.control &&
        !modifiers.meta &&
        key.length === 1 &&
        key.charCodeAt(0) >= 0x20
          ? key
          : null;
      return {
        down,
        key,
        code: e.code ?? '',
        modifiers,
        repeat: Boolean(e.repeat),
        text,
      };
    };

    const isBrowserClipboardPaste = (ev) =>
      ev.down &&
      (ev.modifiers.control || ev.modifiers.meta) &&
      !ev.modifiers.alt &&
      ev.key.toLowerCase() === 'v';

    const shouldPreventBrowserDefault = (ev) => {
      if (!ev.down) return false;
      if (isBrowserClipboardPaste(ev)) {
        // Let the browser fire the native `paste` event so we receive the real
        // system clipboard synchronously in `clipboardData`.
        return false;
      }
      if (
        (ev.modifiers.control || ev.modifiers.meta) &&
        !ev.modifiers.alt &&
        ['a', 'c', 'x'].includes(ev.key.toLowerCase())
      ) {
        return true;
      }
      return (
        ev.key === 'Tab' ||
        ev.key === ' ' ||
        ev.key === 'Enter' ||
        ev.key === 'Backspace' ||
        ev.key === 'Delete' ||
        ev.key === 'Home' ||
        ev.key === 'End' ||
        ev.key.startsWith('Arrow')
      );
    };

    const handleKeyDown = (e, fromAriaMirror = false) => {
      if (!this.#runner) return;
      if (fromAriaMirror) {
        const tag = e.target?.tagName?.toLowerCase?.();
        if (
          (tag === 'button' || tag === 'a') &&
          (e.key === 'Enter' || e.key === ' ')
        ) {
          return;
        }
      }
      const ev = toKeyEvent(e, true);
      if (shouldPreventBrowserDefault(ev)) {
        e.preventDefault();
      }
      // In browsers, let the native `paste` event deliver system clipboard text
      // so pasting from external apps works without extra permissions.
      const skipClipboardPaste =
        typeof ClipboardEvent !== 'undefined' && isBrowserClipboardPaste(ev);
      const dirty = this.#runner.key(ev, {skipClipboardPaste});
      this.#syncCursor();
      if (dirty) {
        this.#ariaForceDirty = true;
        this.requestRedraw();
      }
    };

    const handleKeyUp = (e) => {
      if (!this.#runner) return;
      const ev = toKeyEvent(e, false);
      const dirty = this.#runner.key(ev);
      this.#syncCursor();
      if (dirty) {
        this.requestRedraw();
      }
    };

    const handlePaste = (e) => {
      if (!this.#runner) return;
      const text =
        e.clipboardData?.getData('text/plain') || this.#runner.clipboard.read();
      if (!text) return;
      e.preventDefault();
      const dirty = this.#runner.pasteText(text);
      this.#syncCursor();
      if (dirty) {
        this.requestRedraw();
      }
    };

    canvas.addEventListener('keydown', (e) => handleKeyDown(e, false), {
      signal,
    });
    canvas.addEventListener('keyup', handleKeyUp, {signal});
    canvas.addEventListener('paste', handlePaste, {signal});

    if (this.#aria?.root) {
      this.#aria.root.addEventListener?.(
        'keydown',
        (e) => handleKeyDown(e, true),
        {signal},
      );
      this.#aria.root.addEventListener?.('keyup', handleKeyUp, {signal});
      this.#aria.root.addEventListener?.('paste', handlePaste, {signal});
    }
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    if (this.#rafId !== 0) {
      cancelAnimationFrame(this.#rafId);
      this.#rafId = 0;
    }
    this.#clearAriaTimer();
    this.#abortController.abort();
    this.#resizeObserver?.disconnect();
    this.#aria?.dispose();
    this.#runner?.dispose();
    this.#presenter.dispose();
  }
}
