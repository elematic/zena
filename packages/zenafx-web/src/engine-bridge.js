/**
 * JS wrapper around the compiled `zenafx_web_engine.wasm` native core
 * (`zenafx-render::core::RenderCore`: flat render tree, Taffy layout, Parley
 * text shaping, Vello CPU rasterization).
 */

import {
  decodeCoreEvents,
  decodeDrawOutcome,
  decodeNoticeKey,
  decodePointerOutcome,
  decodeRect,
  decodeRectList,
  decodeRenderNodeMetrics,
  decodeSize,
  decodeTextMetrics,
  decodeTextRange,
  decodeU32,
  decodeU32List,
  decodeUtf8,
  encodeKeyEvent,
} from './cabi.js';
import {PlatformModule} from './platform-runtime.js';

const textEncoder = new TextEncoder();

/** Pointer input kind tags matching `engine/src/lib.rs`. */
export const PointerInputKind = {
  Moved: 0,
  Button: 1,
  Wheel: 2,
  Left: 3,
  Cancel: 4,
};

/** CSS cursor keywords in the exact order of `zenafx_render::scene::Cursor::ALL`. */
export const CURSOR_CSS_NAMES = [
  'default',
  'context-menu',
  'help',
  'pointer',
  'progress',
  'wait',
  'cell',
  'crosshair',
  'text',
  'vertical-text',
  'alias',
  'copy',
  'move',
  'no-drop',
  'not-allowed',
  'grab',
  'grabbing',
  'e-resize',
  'n-resize',
  'ne-resize',
  'nw-resize',
  's-resize',
  'se-resize',
  'sw-resize',
  'w-resize',
  'ew-resize',
  'ns-resize',
  'nesw-resize',
  'nwse-resize',
  'col-resize',
  'row-resize',
  'all-scroll',
  'zoom-in',
  'zoom-out',
];

/**
 * A compiled `zenafx_web_engine.wasm` module (and optional compiled
 * `platform.wasm` module), reusable across many engine instances.
 */
export class RenderEngineModule {
  #module;
  /** @type {PlatformModule | null} */
  #platformModule;

  /**
   * @param {WebAssembly.Module} module
   * @param {PlatformModule | null} [platformModule]
   */
  constructor(module, platformModule = null) {
    this.#module = module;
    this.#platformModule = platformModule;
  }

  /**
   * Compile `zenafx_web_engine.wasm` (and optionally `platform.wasm`) from bytes.
   * @param {Uint8Array | ArrayBuffer} bytes
   * @param {Uint8Array | ArrayBuffer | PlatformModule | null} [platform]
   */
  static async compile(bytes, platform = null) {
    const mod = await WebAssembly.compile(bytes);
    let platformModule = null;
    if (platform instanceof PlatformModule) {
      platformModule = platform;
    } else if (platform !== null && platform !== undefined) {
      platformModule = await PlatformModule.compile(platform);
    }
    return new RenderEngineModule(mod, platformModule);
  }

  /**
   * Instantiate a fresh isolated rendering engine instance.
   */
  async instantiate() {
    const instance = await WebAssembly.instantiate(this.#module, {});
    return new RenderEngine(instance, this.#platformModule);
  }
}

/**
 * One live ZenaFX native core instance backed by `zenafx_web_engine.wasm`.
 */
export class RenderEngine {
  #exports;
  #memory;
  #handle;
  /** @type {PlatformModule | null} */
  #platformModule;
  #disposed = false;

  /**
   * @param {WebAssembly.Instance} instance
   * @param {PlatformModule | null} [platformModule]
   */
  constructor(instance, platformModule = null) {
    this.#exports = /** @type {any} */ (instance.exports);
    this.#memory = /** @type {WebAssembly.Memory} */ (this.#exports.memory);
    this.#handle = this.#exports.engine_new();
    this.#platformModule = platformModule;
  }

  get platformModule() {
    return this.#platformModule;
  }

  #copyIn(bytes) {
    const ptr = this.#exports.alloc(bytes.length);
    new Uint8Array(this.#memory.buffer, ptr, bytes.length).set(bytes);
    return ptr;
  }

  #readOutBytes() {
    const ptr = this.#exports.engine_out_ptr(this.#handle);
    const len = this.#exports.engine_out_len(this.#handle);
    if (len === 0) return new Uint8Array(0);
    return new Uint8Array(this.#memory.buffer, ptr, len).slice();
  }

  registerFont(fontBytes) {
    const ptr = this.#copyIn(fontBytes);
    try {
      return this.#exports.engine_register_font(
        this.#handle,
        ptr,
        fontBytes.length,
      );
    } finally {
      this.#exports.dealloc(ptr, fontBytes.length);
    }
  }

  registerMonospaceFont(fontBytes) {
    const ptr = this.#copyIn(fontBytes);
    try {
      return this.#exports.engine_register_monospace_font(
        this.#handle,
        ptr,
        fontBytes.length,
      );
    } finally {
      this.#exports.dealloc(ptr, fontBytes.length);
    }
  }

  setScale(scale) {
    this.#exports.engine_set_scale(this.#handle, scale);
  }

  loadHelloDemo(message = 'Hello from ZenaFX on the Web!') {
    const bytes = textEncoder.encode(message);
    const ptr = this.#copyIn(bytes);
    try {
      this.#exports.engine_load_hello_demo(this.#handle, ptr, bytes.length);
    } finally {
      this.#exports.dealloc(ptr, bytes.length);
    }
  }

  // --------------------------------------------------------------------------
  // `zenafx:core/render@0.1.0` primitives
  // --------------------------------------------------------------------------

  coreApply(encodedOps) {
    const ptr = this.#copyIn(encodedOps);
    try {
      const ok = this.#exports.core_apply(this.#handle, ptr, encodedOps.length);
      if (!ok) {
        throw new Error('zenafx-web-engine failed to decode RenderOp batch');
      }
    } finally {
      this.#exports.dealloc(ptr, encodedOps.length);
    }
  }

  coreSelection(renderId) {
    const ok = this.#exports.core_selection(this.#handle, renderId >>> 0);
    if (!ok) return null;
    const [anchor, focus] = decodeU32List(this.#readOutBytes());
    return {anchor, focus};
  }

  coreSelect(renderId, anchor, focus) {
    this.#exports.core_select(
      this.#handle,
      renderId >>> 0,
      anchor >>> 0,
      focus >>> 0,
    );
  }

  coreSetScroll(renderId, x, y) {
    this.#exports.core_set_scroll(this.#handle, renderId >>> 0, x, y);
  }

  coreBounds(renderId) {
    const ok = this.#exports.core_bounds(this.#handle, renderId >>> 0);
    if (!ok) return null;
    return decodeRect(this.#readOutBytes());
  }

  coreNodeMetrics(renderId) {
    const ok = this.#exports.core_node_metrics(this.#handle, renderId >>> 0);
    if (!ok) return null;
    return decodeRenderNodeMetrics(this.#readOutBytes());
  }

  coreTextMetrics(renderId) {
    const ok = this.#exports.core_text_metrics(this.#handle, renderId >>> 0);
    if (!ok) return null;
    return decodeTextMetrics(this.#readOutBytes());
  }

  coreCreateImage(bytes) {
    const u8 = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
    const ptr = u8.length > 0 ? this.#copyIn(u8) : 0;
    try {
      const ok =
        this.#exports.core_create_image(this.#handle, ptr, u8.length) !== 0;
      const out = this.#readOutBytes();
      if (ok) {
        return {ok: true, value: decodeU32(out)};
      }
      return {ok: false, error: decodeUtf8(out)};
    } finally {
      if (ptr !== 0) {
        this.#exports.dealloc(ptr, u8.length);
      }
    }
  }

  coreDropImage(imageId) {
    this.#exports.core_drop_image(this.#handle, imageId >>> 0);
  }

  coreImageSize(imageId) {
    const ok = this.#exports.core_image_size(this.#handle, imageId >>> 0);
    if (!ok) return null;
    return decodeSize(this.#readOutBytes());
  }

  coreTextIndexAt(renderId, x, y) {
    return (
      this.#exports.core_text_index_at(this.#handle, renderId >>> 0, x, y) >>> 0
    );
  }

  coreTextCaretRect(renderId, offset) {
    const ok = this.#exports.core_text_caret_rect(
      this.#handle,
      renderId >>> 0,
      offset >>> 0,
    );
    if (!ok) return null;
    return decodeRect(this.#readOutBytes());
  }

  coreTextRangeRects(renderId, start, end) {
    const ok = this.#exports.core_text_range_rects(
      this.#handle,
      renderId >>> 0,
      start >>> 0,
      end >>> 0,
    );
    if (!ok) return [];
    return decodeRectList(this.#readOutBytes());
  }

  coreTextMoveLine(renderId, offset, delta, preferredX) {
    return (
      this.#exports.core_text_move_line(
        this.#handle,
        renderId >>> 0,
        offset >>> 0,
        delta | 0,
        preferredX !== null && preferredX !== undefined ? 1 : 0,
        preferredX ?? 0,
      ) >>> 0
    );
  }

  coreTextWordBounds(renderId, offset) {
    const ok = this.#exports.core_text_word_bounds(
      this.#handle,
      renderId >>> 0,
      offset >>> 0,
    );
    if (!ok) return {start: 0, end: 0};
    return decodeTextRange(this.#readOutBytes());
  }

  coreCapturePointer(renderId) {
    const dirty =
      this.#exports.core_capture_pointer(
        this.#handle,
        renderId !== null ? 1 : 0,
        renderId ?? 0,
      ) !== 0;
    const events = decodeCoreEvents(this.#readOutBytes());
    return {events, dirty};
  }

  coreFocus(renderId) {
    const flags = this.#exports.core_focus(
      this.#handle,
      renderId !== null ? 1 : 0,
      renderId ?? 0,
    );
    const events = decodeCoreEvents(this.#readOutBytes());
    return {
      events,
      dirty: (flags & 1) !== 0,
      focusVisible: (flags & 2) !== 0,
    };
  }

  coreHitTest(x, y) {
    const ok = this.#exports.core_hit_test(this.#handle, x, y);
    if (!ok) return null;
    return decodeU32(this.#readOutBytes());
  }

  coreScrollIntoView(renderId) {
    return (
      this.#exports.core_scroll_into_view(this.#handle, renderId >>> 0) !== 0
    );
  }

  corePointer(input, nowMs = performance.now()) {
    let ok = 0;
    if (input.type === 'moved') {
      ok = this.#exports.core_pointer(
        this.#handle,
        PointerInputKind.Moved,
        input.x,
        input.y,
        0,
        0,
        nowMs,
      );
    } else if (input.type === 'button') {
      ok = this.#exports.core_pointer(
        this.#handle,
        PointerInputKind.Button,
        input.x,
        input.y,
        input.button,
        input.down ? 1 : 0,
        nowMs,
      );
    } else if (input.type === 'wheel') {
      ok = this.#exports.core_pointer(
        this.#handle,
        PointerInputKind.Wheel,
        input.x,
        input.y,
        input.dx,
        input.dy,
        nowMs,
      );
    } else if (input.type === 'cancel') {
      ok = this.#exports.core_pointer(
        this.#handle,
        PointerInputKind.Cancel,
        0,
        0,
        0,
        0,
        nowMs,
      );
    } else {
      ok = this.#exports.core_pointer(
        this.#handle,
        PointerInputKind.Left,
        0,
        0,
        0,
        0,
        nowMs,
      );
    }
    if (!ok) {
      throw new Error('zenafx-web-engine core_pointer failed');
    }
    return decodePointerOutcome(this.#readOutBytes());
  }

  coreSetModifiers(mods = {}) {
    const bits =
      (mods.shift ? 1 : 0) |
      (mods.control ? 2 : 0) |
      (mods.alt ? 4 : 0) |
      (mods.meta ? 8 : 0);
    this.#exports.core_set_modifiers(this.#handle, bits);
  }

  coreSetEnv(env = {}) {
    const dirty =
      this.#exports.core_set_env(
        this.#handle,
        env.prefersDark ? 1 : 0,
        env.prefersReducedMotion ? 1 : 0,
        env.prefersHighContrast ? 1 : 0,
        env.isMac ? 1 : 0,
        env.textScale ?? 1.0,
      ) !== 0;
    const events = decodeCoreEvents(this.#readOutBytes());
    return {events, dirty};
  }

  coreNoticeKey(event) {
    const encoded = encodeKeyEvent(event);
    const ptr = this.#copyIn(encoded);
    try {
      const ok = this.#exports.core_notice_key(
        this.#handle,
        ptr,
        encoded.length,
      );
      if (!ok) {
        throw new Error('zenafx-web-engine failed to decode key event');
      }
      return decodeNoticeKey(this.#readOutBytes());
    } finally {
      this.#exports.dealloc(ptr, encoded.length);
    }
  }

  coreMoveFocus(backwards) {
    const dirty =
      this.#exports.core_move_focus(this.#handle, backwards ? 1 : 0) !== 0;
    const events = decodeCoreEvents(this.#readOutBytes());
    return {events, dirty};
  }

  coreSelectAllText() {
    return this.#exports.core_select_all_text(this.#handle) !== 0;
  }

  cursor() {
    const idx = this.#exports.core_cursor(this.#handle) >>> 0;
    return CURSOR_CSS_NAMES[idx] ?? 'default';
  }

  selectedText() {
    const ok = this.#exports.core_selected_text(this.#handle);
    if (!ok) return null;
    return decodeUtf8(this.#readOutBytes());
  }

  isDirty() {
    return this.#exports.core_is_dirty(this.#handle) !== 0;
  }

  solves() {
    return this.#exports.core_solves(this.#handle) >>> 0;
  }

  nodeCount() {
    return this.#exports.core_node_count(this.#handle) >>> 0;
  }

  drawFrame(width, height, bg = {r: 1, g: 1, b: 1, a: 1}) {
    const w = Math.max(1, Math.min(65535, Math.floor(width)));
    const h = Math.max(1, Math.min(65535, Math.floor(height)));
    const commandCount = this.#exports.engine_draw_frame(
      this.#handle,
      w,
      h,
      bg.r,
      bg.g,
      bg.b,
      bg.a,
    );
    const outcome = decodeDrawOutcome(this.#readOutBytes());
    return {
      width: w,
      height: h,
      commandCount: commandCount >>> 0,
      events: outcome.events,
      drawHover: outcome.drawHover,
      pointerPos: outcome.pointerPos,
    };
  }

  rgbaPixels() {
    const ptr = this.#exports.engine_rgba_ptr(this.#handle);
    const len = this.#exports.engine_rgba_len(this.#handle);
    return new Uint8ClampedArray(this.#memory.buffer, ptr, len);
  }

  premulPixels() {
    const ptr = this.#exports.engine_premul_ptr(this.#handle);
    const len = this.#exports.engine_premul_len(this.#handle);
    return new Uint8Array(this.#memory.buffer, ptr, len);
  }

  /**
   * Physical-pixel bounding box modified by the most recent `drawFrame`, or
   * `null` on a clean cache hit (no pixels changed).
   * @returns {{x: number, y: number, width: number, height: number} | null}
   */
  damageRect() {
    const width = this.#exports.engine_damage_w(this.#handle) >>> 0;
    const height = this.#exports.engine_damage_h(this.#handle) >>> 0;
    if (width === 0 || height === 0) {
      return null;
    }
    return {
      x: this.#exports.engine_damage_x(this.#handle) >>> 0,
      y: this.#exports.engine_damage_y(this.#handle) >>> 0,
      width,
      height,
    };
  }

  inspectFrame() {
    this.#exports.engine_inspect_frame_json(this.#handle);
    return JSON.parse(decodeUtf8(this.#readOutBytes()));
  }

  inspectTree() {
    this.#exports.engine_inspect_tree_json(this.#handle);
    return JSON.parse(decodeUtf8(this.#readOutBytes()));
  }

  inspectA11y() {
    this.#exports.engine_inspect_a11y_json(this.#handle);
    return JSON.parse(decodeUtf8(this.#readOutBytes()));
  }

  setInspectState({hovered = null, selected = null, measure = false} = {}) {
    return (
      this.#exports.core_set_inspect_state(
        this.#handle,
        hovered !== null ? 1 : 0,
        hovered ?? 0,
        selected !== null ? 1 : 0,
        selected ?? 0,
        measure ? 1 : 0,
      ) !== 0
    );
  }

  captureScreenshot(nodeId = null, scale = 1.0) {
    const len = this.#exports.engine_capture_screenshot_png(
      this.#handle,
      nodeId !== null ? 1 : 0,
      nodeId ?? 0,
      scale,
    );
    if (!len) {
      throw new Error(
        nodeId !== null
          ? `Failed to capture screenshot for node ${nodeId}`
          : 'Failed to capture viewport screenshot',
      );
    }
    return this.#readOutBytes();
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    this.#exports.engine_drop(this.#handle);
  }
}
