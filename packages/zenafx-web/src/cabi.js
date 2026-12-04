/**
 * Component Model Canonical ABI reader/writer & memory-to-memory copier for
 * `zenafx:host/{scene,style,events}`, `zenafx:platform/runtime`, and
 * `zenafx:core/render`, plus binary encoding/decoding for the
 * `zenafx-web-engine` wasm32 module (`RenderCore`).
 */

const textDecoder = new TextDecoder('utf-8');
const textEncoder = new TextEncoder();

// Canonical ABI struct sizes (bytes)
export const CABI_NODE_DEF_SIZE = 492;
export const CABI_BINDING_SIZE = 8;
export const CABI_BINDING_UPDATE_SIZE = 248;
export const CABI_DELIVERY_SIZE = 28;
export const CABI_KEY_DELIVERY_SIZE = 44;
export const CABI_RENDER_OP_SIZE = 496;
export const CABI_NODE_SUMMARY_SIZE = 24;
export const CABI_CORE_EVENT_SIZE = 12;
export const CABI_NODE_SIZE_SIZE = 12;
export const CABI_NODE_SCROLL_SIZE = 20;
export const CABI_CONDITION_SIZE = 36;
export const CABI_DECLARATION_SIZE = 32;
export const CABI_RULE_SIZE = 16;
export const CABI_OPT_STYLE_VALUE_SIZE = 24;
export const CABI_WATCHER_UPDATE_SIZE = 32;
export const CABI_PLATFORM_DELIVERY_SIZE = 12;
export const CABI_PLATFORM_CALL_SIZE = 24;
export const CABI_PATH_CMD_SIZE = 28;
export const CABI_VECTOR_LAYER_SIZE = 72;
export const CABI_TEXT_SPAN_SIZE = 52;
export const CABI_RANGE_DECORATION_SIZE = 84;
export const CABI_TEXT_CARET_SIZE = 24;
export const CABI_OVERLAY_DISMISS_SIZE = 8;

/**
 * Growable little-endian binary writer matching `engine/src/codec.rs`.
 */
export class BinaryWriter {
  #buf;
  #view;
  #pos = 0;

  constructor(initialCapacity = 1024) {
    this.#buf = new Uint8Array(initialCapacity);
    this.#view = new DataView(this.#buf.buffer);
  }

  #ensure(extra) {
    const needed = this.#pos + extra;
    if (needed <= this.#buf.length) return;
    let next = this.#buf.length * 2;
    while (next < needed) next *= 2;
    const grown = new Uint8Array(next);
    grown.set(this.#buf.subarray(0, this.#pos));
    this.#buf = grown;
    this.#view = new DataView(this.#buf.buffer);
  }

  u8(v) {
    this.#ensure(1);
    this.#buf[this.#pos++] = v & 0xff;
  }

  u16(v) {
    this.#ensure(2);
    this.#view.setUint16(this.#pos, v, true);
    this.#pos += 2;
  }

  u32(v) {
    this.#ensure(4);
    this.#view.setUint32(this.#pos, v >>> 0, true);
    this.#pos += 4;
  }

  f32(v) {
    this.#ensure(4);
    this.#view.setFloat32(this.#pos, v, true);
    this.#pos += 4;
  }

  bytes(slice) {
    this.u32(slice.length);
    this.#ensure(slice.length);
    this.#buf.set(slice, this.#pos);
    this.#pos += slice.length;
  }

  string(s) {
    this.bytes(textEncoder.encode(s));
  }

  finish() {
    return this.#buf.subarray(0, this.#pos);
  }
}

/**
 * Little-endian binary reader matching `engine/src/codec.rs`.
 */
export class BinaryReader {
  #bytes;
  #view;
  #pos = 0;

  constructor(bytes) {
    this.#bytes = bytes;
    this.#view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  }

  u8() {
    return this.#bytes[this.#pos++];
  }

  u32() {
    const v = this.#view.getUint32(this.#pos, true);
    this.#pos += 4;
    return v;
  }

  f32() {
    const v = this.#view.getFloat32(this.#pos, true);
    this.#pos += 4;
    return v;
  }

  optU32() {
    return this.u8() !== 0 ? this.u32() : null;
  }
}

// ============================================================================
// Transcode `zenafx:core/render.apply(list<render-op>)` -> engine binary
// ============================================================================

const readStringBytes = (memBytes, view, offset) => {
  const ptr = view.getUint32(offset, true);
  const len = view.getUint32(offset + 4, true);
  return memBytes.subarray(ptr, ptr + len);
};

const copyColor = (view, offset, out) => {
  out.f32(view.getFloat32(offset, true));
  out.f32(view.getFloat32(offset + 4, true));
  out.f32(view.getFloat32(offset + 8, true));
  out.f32(view.getFloat32(offset + 12, true));
};

const copyOptColor = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    copyColor(view, offset + 4, out);
  }
};

const copyEdges = (view, offset, out) => {
  out.f32(view.getFloat32(offset, true));
  out.f32(view.getFloat32(offset + 4, true));
  out.f32(view.getFloat32(offset + 8, true));
  out.f32(view.getFloat32(offset + 12, true));
};

const copyOptEdges = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    copyEdges(view, offset + 4, out);
  }
};

const copyOptCorners = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    copyEdges(view, offset + 4, out);
  }
};

const copyOptBorderColors = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    copyOptColor(view, offset + 4, out);
    copyOptColor(view, offset + 24, out);
    copyOptColor(view, offset + 44, out);
    copyOptColor(view, offset + 64, out);
  }
};

const copyOptShadow = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.f32(view.getFloat32(offset + 4, true));
    out.f32(view.getFloat32(offset + 8, true));
    out.f32(view.getFloat32(offset + 12, true));
    out.f32(view.getFloat32(offset + 16, true));
    copyColor(view, offset + 20, out);
  }
};

const copyOptOutline = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.f32(view.getFloat32(offset + 4, true));
    copyColor(view, offset + 8, out);
    out.f32(view.getFloat32(offset + 24, true));
  }
};

const copyBoxStyle = (view, offset, out) => {
  copyOptColor(view, offset, out); // background 0..20
  copyOptColor(view, offset + 20, out); // border-color 20..40
  copyOptBorderColors(view, offset + 40, out); // border-colors 40..124
  out.f32(view.getFloat32(offset + 124, true)); // border-width
  copyOptEdges(view, offset + 128, out); // border-widths 128..148
  out.f32(view.getFloat32(offset + 148, true)); // corner-radius
  copyOptCorners(view, offset + 152, out); // corner-radii 152..172
  out.f32(view.getFloat32(offset + 172, true)); // opacity
  copyOptShadow(view, offset + 176, out); // shadow 176..212
  copyOptOutline(view, offset + 212, out); // outline 212..240
};

const copyTextStyle = (memBytes, view, offset, out) => {
  out.bytes(readStringBytes(memBytes, view, offset)); // family: 0..8
  out.f32(view.getFloat32(offset + 8, true)); // size
  out.u16(view.getUint16(offset + 12, true)); // weight
  out.u8(view.getUint8(offset + 14) ? 1 : 0); // italic
  copyColor(view, offset + 16, out); // color: 16..32
  out.u8(view.getUint8(offset + 32)); // decoration
  out.f32(view.getFloat32(offset + 36, true)); // letter-spacing
  out.u8(view.getUint8(offset + 40)); // white-space
  out.u8(view.getUint8(offset + 41)); // text-overflow
};

const copyLength = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 1 || tag === 2) {
    out.f32(view.getFloat32(offset + 4, true));
  }
};

const copyInset = (view, offset, out) => {
  copyLength(view, offset, out);
  copyLength(view, offset + 8, out);
  copyLength(view, offset + 16, out);
  copyLength(view, offset + 24, out);
};

const copyOptF32 = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.f32(view.getFloat32(offset + 4, true));
  }
};

const copyOptU8 = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.u8(view.getUint8(offset + 1));
  }
};

const copyOptBool = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.u8(view.getUint8(offset + 1) ? 1 : 0);
  }
};

const copyOptU16 = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.u16(view.getUint16(offset + 2, true));
  }
};

const copyOptString = (memBytes, view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (tag) {
    out.bytes(readStringBytes(memBytes, view, offset + 4));
  }
};

const copyRect = (view, offset, out) => {
  out.f32(view.getFloat32(offset, true));
  out.f32(view.getFloat32(offset + 4, true));
  out.f32(view.getFloat32(offset + 8, true));
  out.f32(view.getFloat32(offset + 12, true));
};

const copyPathCmd = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 0 || tag === 1) {
    out.f32(view.getFloat32(offset + 4, true));
    out.f32(view.getFloat32(offset + 8, true));
  } else if (tag === 2) {
    out.f32(view.getFloat32(offset + 4, true));
    out.f32(view.getFloat32(offset + 8, true));
    out.f32(view.getFloat32(offset + 12, true));
    out.f32(view.getFloat32(offset + 16, true));
  } else if (tag === 3) {
    out.f32(view.getFloat32(offset + 4, true));
    out.f32(view.getFloat32(offset + 8, true));
    out.f32(view.getFloat32(offset + 12, true));
    out.f32(view.getFloat32(offset + 16, true));
    out.f32(view.getFloat32(offset + 20, true));
    out.f32(view.getFloat32(offset + 24, true));
  }
};

const copyVectorPaint = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 0) {
    out.f32(view.getFloat32(offset + 4, true));
  } else if (tag === 1) {
    copyColor(view, offset + 4, out);
  }
};

const copyVectorLayer = (memBytes, view, offset, out) => {
  const pTag = view.getUint8(offset);
  out.u8(pTag);
  if (pTag === 0) {
    const ptr = view.getUint32(offset + 4, true);
    const len = view.getUint32(offset + 8, true);
    out.u32(len);
    for (let i = 0; i < len; i++) {
      copyPathCmd(view, ptr + i * CABI_PATH_CMD_SIZE, out);
    }
  } else {
    out.bytes(readStringBytes(memBytes, view, offset + 4));
  }
  const hasFill = view.getUint8(offset + 12) !== 0;
  out.u8(hasFill ? 1 : 0);
  if (hasFill) {
    copyVectorPaint(view, offset + 16, out);
  }
  const hasStroke = view.getUint8(offset + 36) !== 0;
  out.u8(hasStroke ? 1 : 0);
  if (hasStroke) {
    copyVectorPaint(view, offset + 40, out);
    out.f32(view.getFloat32(offset + 60, true));
    out.u8(view.getUint8(offset + 64));
    out.u8(view.getUint8(offset + 65));
  }
  out.u8(view.getUint8(offset + 68)); // fill-rule
};

const copyVectorGraphic = (memBytes, view, offset, out) => {
  copyRect(view, offset, out); // view-box 0..16
  const layersPtr = view.getUint32(offset + 16, true);
  const layersLen = view.getUint32(offset + 20, true);
  out.u32(layersLen);
  for (let i = 0; i < layersLen; i++) {
    copyVectorLayer(
      memBytes,
      view,
      layersPtr + i * CABI_VECTOR_LAYER_SIZE,
      out,
    );
  }
  copyColor(view, offset + 24, out); // color 24..40
  out.f32(view.getFloat32(offset + 40, true)); // opacity 40..44
};

const copyImageContent = (view, offset, out) => {
  out.u32(view.getUint32(offset, true)); // image 0..4
  out.u8(view.getUint8(offset + 4)); // fit
  out.f32(view.getFloat32(offset + 8, true)); // opacity
  out.f32(view.getFloat32(offset + 12, true)); // corner-radius
  copyOptCorners(view, offset + 16, out); // corner-radii 16..36
};

const copyBox = (view, offset, out) => {
  copyLength(view, offset, out); // width: 0..8
  copyLength(view, offset + 8, out); // height: 8..16
  copyLength(view, offset + 16, out); // min-width: 16..24
  copyLength(view, offset + 24, out); // max-width: 24..32
  copyLength(view, offset + 32, out); // min-height: 32..40
  copyLength(view, offset + 40, out); // max-height: 40..48
  copyOptF32(view, offset + 48, out); // aspect-ratio: 48..56
  out.f32(view.getFloat32(offset + 56, true)); // grow
  out.f32(view.getFloat32(offset + 60, true)); // shrink
  copyOptU8(view, offset + 64, out); // align-self: 64..66
  copyEdges(view, offset + 68, out); // padding: 68..84
  copyEdges(view, offset + 84, out); // margin: 84..100
  out.u8(view.getUint8(offset + 100)); // position
  copyInset(view, offset + 104, out); // inset: 104..136
  out.u8(view.getUint8(offset + 136)); // overflow-x
  out.u8(view.getUint8(offset + 137)); // overflow-y
  out.f32(view.getFloat32(offset + 140, true)); // scale
};

const copyLayout = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 0) {
    out.u8(view.getUint8(offset + 4)); // axis
    out.u8(view.getUint8(offset + 5)); // justify-content
    out.u8(view.getUint8(offset + 6)); // align-items
    out.u8(view.getUint8(offset + 7)); // wrap
    out.f32(view.getFloat32(offset + 8, true)); // gap
  } else if (tag === 1) {
    out.u8(view.getUint8(offset + 4)); // align
    const hasLineHeight = view.getUint8(offset + 8) !== 0;
    out.u8(hasLineHeight ? 1 : 0);
    if (hasLineHeight) {
      out.f32(view.getFloat32(offset + 12, true));
    }
  }
};

const copyNodeStyle = (memBytes, view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 1) {
    copyBoxStyle(view, offset + 4, out);
  } else if (tag === 2) {
    out.bytes(readStringBytes(memBytes, view, offset + 4));
    copyTextStyle(memBytes, view, offset + 12, out);
  } else if (tag === 3) {
    copyVectorGraphic(memBytes, view, offset + 4, out);
  } else if (tag === 4) {
    copyImageContent(view, offset + 4, out);
  }
};

const copyOptOverlaySpec = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (!tag) return;
  const s = offset + 4;
  out.u8(view.getUint8(s)); // tier
  const hasAnchor = view.getUint8(s + 4) !== 0;
  out.u8(hasAnchor ? 1 : 0);
  if (hasAnchor) {
    const a = s + 8;
    out.u32(view.getUint32(a, true)); // target
    out.u8(view.getUint8(a + 4)); // placement
    out.f32(view.getFloat32(a + 8, true)); // main-offset
    out.f32(view.getFloat32(a + 12, true)); // cross-offset
    out.u8(view.getUint8(a + 16) ? 1 : 0); // flip
    out.u8(view.getUint8(a + 17) ? 1 : 0); // shift
  }
  out.u8(view.getUint8(s + 28) ? 1 : 0); // modal
  copyOptColor(view, s + 32, out); // scrim-color
  out.u8(view.getUint8(s + 52) ? 1 : 0); // dismiss-on-outside
  out.u8(view.getUint8(s + 53) ? 1 : 0); // dismiss-on-escape
};

const copyTextSpan = (memBytes, view, offset, out) => {
  out.u32(view.getUint32(offset, true)); // start
  out.u32(view.getUint32(offset + 4, true)); // end
  copyOptColor(view, offset + 8, out); // color
  copyOptU16(view, offset + 28, out); // weight
  copyOptBool(view, offset + 32, out); // italic
  copyOptString(memBytes, view, offset + 36, out); // font-family
  copyOptBool(view, offset + 48, out); // underline
  copyOptBool(view, offset + 50, out); // strikethrough
};

const copyRangeDecoration = (view, offset, out) => {
  out.u32(view.getUint32(offset, true)); // start
  out.u32(view.getUint32(offset + 4, true)); // end
  copyOptColor(view, offset + 8, out); // background
  copyOptColor(view, offset + 28, out); // border-color
  out.f32(view.getFloat32(offset + 48, true)); // border-width
  out.f32(view.getFloat32(offset + 52, true)); // corner-radius
  out.u8(view.getUint8(offset + 56)); // underline-style
  copyOptColor(view, offset + 60, out); // underline-color
  out.u8(view.getUint8(offset + 80)); // layer
};

const copyTextCaret = (view, offset, out) => {
  out.u32(view.getUint32(offset, true)); // offset
  out.u8(view.getUint8(offset + 4)); // style
  copyColor(view, offset + 8, out); // color
};

const copyOptSemantics = (memBytes, view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag ? 1 : 0);
  if (!tag) return;
  const s = offset + 4;
  out.u8(view.getUint8(s)); // role
  copyOptString(memBytes, view, s + 4, out); // name
  copyOptString(memBytes, view, s + 16, out); // description
  copyOptU8(view, s + 28, out); // level
  out.u8(view.getUint8(s + 30)); // live
  copyOptF32(view, s + 32, out); // value-now
  copyOptF32(view, s + 40, out); // value-min
  copyOptF32(view, s + 48, out); // value-max
  copyOptString(memBytes, view, s + 56, out); // value-text
};

const copyRenderNodeDef = (memBytes, view, offset, out) => {
  copyBox(view, offset, out); // 0..144
  copyLayout(view, offset + 144, out); // 144..160
  copyNodeStyle(memBytes, view, offset + 160, out); // 160..404
  out.u8(view.getUint8(offset + 404)); // cursor
  out.u8(view.getUint8(offset + 405) ? 1 : 0); // focusable
  out.u8(view.getUint8(offset + 406) ? 1 : 0); // editable
  out.u8(view.getUint8(offset + 407) ? 1 : 0); // unselectable
  out.u8(view.getUint8(offset + 408)); // watched flags
  copyOptSemantics(memBytes, view, offset + 412, out); // semantics 412..484
  out.u16(view.getUint16(offset + 484, true)); // states (u16) 484..486
};

/**
 * Transcode `zenafx:core/render.apply(list<render-op>)` from platform linear
 * memory into the binary payload expected by `zenafx-web-engine`'s `core_apply`.
 *
 * @param {WebAssembly.Memory} platformMemory
 * @param {number} opsPtr
 * @param {number} opsLen
 * @returns {Uint8Array}
 */
export const transcodeRenderOps = (platformMemory, opsPtr, opsLen) => {
  const memBytes = new Uint8Array(platformMemory.buffer);
  const view = new DataView(platformMemory.buffer);
  const out = new BinaryWriter();

  out.u32(opsLen >>> 0);
  const base = opsPtr >>> 0;
  for (let i = 0; i < opsLen; i++) {
    const off = base + i * CABI_RENDER_OP_SIZE;
    const tag = view.getUint8(off);
    out.u8(tag);
    switch (tag) {
      case 0: // create(create-op { id @4, def @8 })
        out.u32(view.getUint32(off + 4, true));
        copyRenderNodeDef(memBytes, view, off + 8, out);
        break;
      case 1: // remove(id @4)
        out.u32(view.getUint32(off + 4, true));
        break;
      case 2: {
        // set-root(option<u32>: tag @4, val @8)
        const has = view.getUint8(off + 4) !== 0;
        out.u8(has ? 1 : 0);
        if (has) out.u32(view.getUint32(off + 8, true));
        break;
      }
      case 3: {
        // set-children(parent @4, ptr @8, len @12)
        out.u32(view.getUint32(off + 4, true));
        const cPtr = view.getUint32(off + 8, true);
        const cLen = view.getUint32(off + 12, true);
        out.u32(cLen);
        for (let j = 0; j < cLen; j++) {
          out.u32(view.getUint32(cPtr + j * 4, true));
        }
        break;
      }
      case 4: // set-box(id @4, box @8)
        out.u32(view.getUint32(off + 4, true));
        copyBox(view, off + 8, out);
        break;
      case 5: // set-layout(id @4, layout @8)
        out.u32(view.getUint32(off + 4, true));
        copyLayout(view, off + 8, out);
        break;
      case 6: // set-style(id @4, style @8)
        out.u32(view.getUint32(off + 4, true));
        copyNodeStyle(memBytes, view, off + 8, out);
        break;
      case 7: // set-content(id @4, content string @8..16)
        out.u32(view.getUint32(off + 4, true));
        out.bytes(readStringBytes(memBytes, view, off + 8));
        break;
      case 8: // set-text-style(id @4, style @8..40)
        out.u32(view.getUint32(off + 4, true));
        copyTextStyle(memBytes, view, off + 8, out);
        break;
      case 9: // set-cursor(id @4, cursor @8)
        out.u32(view.getUint32(off + 4, true));
        out.u8(view.getUint8(off + 8));
        break;
      case 10: // set-interaction(id @4, focusable @8, editable @9, unselectable @10)
        out.u32(view.getUint32(off + 4, true));
        out.u8(view.getUint8(off + 8) ? 1 : 0);
        out.u8(view.getUint8(off + 9) ? 1 : 0);
        out.u8(view.getUint8(off + 10) ? 1 : 0);
        break;
      case 11: // set-watched(id @4, watched @8)
        out.u32(view.getUint32(off + 4, true));
        out.u8(view.getUint8(off + 8));
        break;
      case 12: // set-semantics(id @4, semantics @8..80)
        out.u32(view.getUint32(off + 4, true));
        copyOptSemantics(memBytes, view, off + 8, out);
        break;
      case 13: // set-states(id @4, states u16 @8..10)
        out.u32(view.getUint32(off + 4, true));
        out.u16(view.getUint16(off + 8, true));
        break;
      case 14: // set-overlay(id @4, overlay: option<overlay-spec> @8..68)
        out.u32(view.getUint32(off + 4, true));
        copyOptOverlaySpec(view, off + 8, out);
        break;
      case 15: {
        // set-text-spans(id @4, ptr @8, len @12)
        out.u32(view.getUint32(off + 4, true));
        const sPtr = view.getUint32(off + 8, true);
        const sLen = view.getUint32(off + 12, true);
        out.u32(sLen);
        for (let j = 0; j < sLen; j++) {
          copyTextSpan(memBytes, view, sPtr + j * CABI_TEXT_SPAN_SIZE, out);
        }
        break;
      }
      case 16: {
        // set-text-decorations(id @4, ptr @8, len @12)
        out.u32(view.getUint32(off + 4, true));
        const dPtr = view.getUint32(off + 8, true);
        const dLen = view.getUint32(off + 12, true);
        out.u32(dLen);
        for (let j = 0; j < dLen; j++) {
          copyRangeDecoration(view, dPtr + j * CABI_RANGE_DECORATION_SIZE, out);
        }
        break;
      }
      case 17: {
        // set-text-carets(id @4, ptr @8, len @12)
        out.u32(view.getUint32(off + 4, true));
        const cPtr = view.getUint32(off + 8, true);
        const cLen = view.getUint32(off + 12, true);
        out.u32(cLen);
        for (let j = 0; j < cLen; j++) {
          copyTextCaret(view, cPtr + j * CABI_TEXT_CARET_SIZE, out);
        }
        break;
      }
      default:
        throw new Error(`Unknown render-op tag ${tag}`);
    }
  }

  return out.finish();
};

// ============================================================================
// Decode binary responses from `zenafx-web-engine` (`RenderCore`)
// ============================================================================

const readCoreEvents = (r) => {
  const count = r.u32();
  const events = new Array(count);
  for (let i = 0; i < count; i++) {
    const tag = r.u8();
    if (tag === 0) {
      events[i] = {kind: 'hover', target: r.optU32()};
    } else if (tag === 1) {
      events[i] = {kind: 'press', target: r.optU32()};
    } else if (tag === 2) {
      events[i] = {kind: 'focus', target: r.optU32()};
    } else if (tag === 3) {
      const n = r.u32();
      const sizes = new Array(n);
      for (let j = 0; j < n; j++) {
        sizes[j] = {id: r.u32(), width: r.f32(), height: r.f32()};
      }
      events[i] = {kind: 'sizes', sizes};
    } else if (tag === 4) {
      const n = r.u32();
      const scrolls = new Array(n);
      for (let j = 0; j < n; j++) {
        scrolls[j] = {
          id: r.u32(),
          scrollX: r.f32(),
          scrollY: r.f32(),
          reachX: r.f32(),
          reachY: r.f32(),
        };
      }
      events[i] = {kind: 'scroll', scrolls};
    } else if (tag === 5) {
      events[i] = {
        kind: 'env',
        prefersDark: r.u8() !== 0,
        prefersReducedMotion: r.u8() !== 0,
        prefersHighContrast: r.u8() !== 0,
        isMac: r.u8() !== 0,
        textScale: r.f32(),
      };
    } else if (tag === 6) {
      events[i] = {
        kind: 'overlayDismissed',
        id: r.u32(),
        reason: r.u8(),
      };
    } else if (tag === 7) {
      events[i] = {
        kind: 'focusVisible',
        focusVisible: r.u8() !== 0,
      };
    } else {
      throw new Error(`Unknown CoreEvent tag ${tag}`);
    }
  }
  return events;
};

export const decodeCoreEvents = (bytes) => {
  if (bytes.length === 0) return [];
  return readCoreEvents(new BinaryReader(bytes));
};

export const decodePointerOutcome = (bytes) => {
  const r = new BinaryReader(bytes);
  const wasCaptured = r.u8() !== 0;
  const needsRedraw = r.u8() !== 0;
  const target = r.optU32();
  const clickCount = r.u8();
  const modBits = r.u8();
  const modifiers = {
    shift: (modBits & 1) !== 0,
    control: (modBits & 2) !== 0,
    alt: (modBits & 4) !== 0,
    meta: (modBits & 8) !== 0,
  };
  const events = readCoreEvents(r);
  return {wasCaptured, needsRedraw, target, clickCount, modifiers, events};
};

export const decodeDrawOutcome = (bytes) => {
  if (bytes.length === 0) {
    return {events: [], drawHover: null, pointerPos: {x: 0, y: 0}};
  }
  const r = new BinaryReader(bytes);
  const events = readCoreEvents(r);
  const hasHover = r.u8() !== 0;
  const drawHover = hasHover ? {target: r.optU32()} : null;
  const x = r.f32();
  const y = r.f32();
  return {events, drawHover, pointerPos: {x, y}};
};

export const decodeNoticeKey = (bytes) => {
  const r = new BinaryReader(bytes);
  const defaultAction = r.u8();
  const focused = r.optU32();
  const dirty = r.u8() !== 0;
  const events = readCoreEvents(r);
  return {defaultAction, focused, dirty, events};
};

export const decodeU32 = (bytes) => {
  const r = new BinaryReader(bytes);
  return r.u32();
};

export const decodeSize = (bytes) => {
  const r = new BinaryReader(bytes);
  return {width: r.f32(), height: r.f32()};
};

export const decodeRect = (bytes) => {
  const r = new BinaryReader(bytes);
  return {x: r.f32(), y: r.f32(), width: r.f32(), height: r.f32()};
};

const readRectFrom = (r) => ({
  x: r.f32(),
  y: r.f32(),
  width: r.f32(),
  height: r.f32(),
});

const readEdgesFrom = (r) => ({
  top: r.f32(),
  right: r.f32(),
  bottom: r.f32(),
  left: r.f32(),
});

const readCornersFrom = (r) => ({
  topLeft: r.f32(),
  topRight: r.f32(),
  bottomRight: r.f32(),
  bottomLeft: r.f32(),
});

export const decodeRenderNodeMetrics = (bytes) => {
  const r = new BinaryReader(bytes);
  return {
    designBounds: readRectFrom(r),
    visualBounds: readRectFrom(r),
    margin: readEdgesFrom(r),
    padding: readEdgesFrom(r),
    borderWidths: readEdgesFrom(r),
    cornerRadii: readCornersFrom(r),
    axis: r.u8(),
    gap: r.f32(),
    scale: r.f32(),
  };
};

export const decodeTextMetrics = (bytes) => {
  const r = new BinaryReader(bytes);
  return {
    width: r.f32(),
    height: r.f32(),
    baseline: r.f32(),
    ascent: r.f32(),
    descent: r.f32(),
    capHeight: r.f32(),
    xHeight: r.f32(),
    lineHeight: r.f32(),
    firstLineX: r.f32(),
    firstLineY: r.f32(),
  };
};

export const writeOptRenderNodeMetrics = (view, retptr, m) => {
  if (m === null) {
    view.setUint8(retptr, 0);
    return;
  }
  view.setUint8(retptr, 1);
  const b = retptr + 4;
  const writeRect = (off, r) => {
    view.setFloat32(off, r.x, true);
    view.setFloat32(off + 4, r.y, true);
    view.setFloat32(off + 8, r.width, true);
    view.setFloat32(off + 12, r.height, true);
  };
  const writeEdges = (off, e) => {
    view.setFloat32(off, e.top, true);
    view.setFloat32(off + 4, e.right, true);
    view.setFloat32(off + 8, e.bottom, true);
    view.setFloat32(off + 12, e.left, true);
  };
  const writeCorners = (off, c) => {
    view.setFloat32(off, c.topLeft, true);
    view.setFloat32(off + 4, c.topRight, true);
    view.setFloat32(off + 8, c.bottomRight, true);
    view.setFloat32(off + 12, c.bottomLeft, true);
  };
  writeRect(b, m.designBounds);
  writeRect(b + 16, m.visualBounds);
  writeEdges(b + 32, m.margin);
  writeEdges(b + 48, m.padding);
  writeEdges(b + 64, m.borderWidths);
  writeCorners(b + 80, m.cornerRadii);
  view.setUint8(b + 96, m.axis & 0xff);
  view.setFloat32(b + 100, m.gap, true);
  view.setFloat32(b + 104, m.scale, true);
};

export const writeOptTextMetrics = (view, retptr, tm) => {
  if (tm === null) {
    view.setUint8(retptr, 0);
    return;
  }
  view.setUint8(retptr, 1);
  const b = retptr + 4;
  view.setFloat32(b, tm.width, true);
  view.setFloat32(b + 4, tm.height, true);
  view.setFloat32(b + 8, tm.baseline, true);
  view.setFloat32(b + 12, tm.ascent, true);
  view.setFloat32(b + 16, tm.descent, true);
  view.setFloat32(b + 20, tm.capHeight, true);
  view.setFloat32(b + 24, tm.xHeight, true);
  view.setFloat32(b + 28, tm.lineHeight, true);
  view.setFloat32(b + 32, tm.firstLineX, true);
  view.setFloat32(b + 36, tm.firstLineY, true);
};

export const snapshotNodeSummaries = (mem, retptr) => {
  const view = new DataView(mem.buffer);
  const memBytes = new Uint8Array(mem.buffer);
  const listPtr = view.getUint32(retptr, true);
  const listLen = view.getUint32(retptr + 4, true);
  const items = new Array(listLen);
  for (let i = 0; i < listLen; i++) {
    const o = listPtr + i * CABI_NODE_SUMMARY_SIZE;
    items[i] = {
      id: view.getUint32(o, true),
      markBytes: readStringBytes(memBytes, view, o + 4),
      kindBytes: readStringBytes(memBytes, view, o + 12),
      focusable: view.getUint8(o + 20) !== 0,
      isText: view.getUint8(o + 21) !== 0,
    };
  }
  return items;
};

export const writeNodeSummariesToGuest = (
  guestMem,
  guestRealloc,
  items,
  retptr,
) => {
  const count = items.length;
  const allocd = items.map((item) => {
    const allocSlice = (bytes) => {
      if (bytes.length === 0) return {ptr: 0, len: 0};
      const p = guestRealloc(0, 0, 1, bytes.length) >>> 0;
      new Uint8Array(guestMem.buffer, p, bytes.length).set(bytes);
      return {ptr: p, len: bytes.length};
    };
    return {
      mark: allocSlice(item.markBytes),
      kind: allocSlice(item.kindBytes),
    };
  });
  const listPtr =
    count > 0 ? guestRealloc(0, 0, 4, count * CABI_NODE_SUMMARY_SIZE) >>> 0 : 0;
  const view = new DataView(guestMem.buffer);
  for (let i = 0; i < count; i++) {
    const item = items[i];
    const s = allocd[i];
    const o = listPtr + i * CABI_NODE_SUMMARY_SIZE;
    view.setUint32(o, item.id >>> 0, true);
    view.setUint32(o + 4, s.mark.ptr >>> 0, true);
    view.setUint32(o + 8, s.mark.len >>> 0, true);
    view.setUint32(o + 12, s.kind.ptr >>> 0, true);
    view.setUint32(o + 16, s.kind.len >>> 0, true);
    view.setUint8(o + 20, item.focusable ? 1 : 0);
    view.setUint8(o + 21, item.isText ? 1 : 0);
    view.setUint16(o + 22, 0, true);
  }
  view.setUint32(retptr, listPtr, true);
  view.setUint32(retptr + 4, count >>> 0, true);
};

export const decodeRectList = (bytes) => {
  if (bytes.length === 0) return [];
  const r = new BinaryReader(bytes);
  const count = r.u32();
  const list = new Array(count);
  for (let i = 0; i < count; i++) {
    list[i] = {x: r.f32(), y: r.f32(), width: r.f32(), height: r.f32()};
  }
  return list;
};

export const decodeTextRange = (bytes) => {
  const r = new BinaryReader(bytes);
  return {start: r.u32(), end: r.u32()};
};

export const decodeU32List = (bytes) => {
  if (bytes.length === 0) return [];
  const r = new BinaryReader(bytes);
  const count = r.u32();
  const list = new Array(count);
  for (let i = 0; i < count; i++) {
    list[i] = r.u32();
  }
  return list;
};

// ============================================================================
// Write `list<core-event>` into `platform.wasm` linear memory
// ============================================================================

export const writeCoreEventsToPlatform = (mem, realloc, events) => {
  if (events.length === 0) return {ptr: 0, len: 0};

  // Pre-allocate inner lists first so later DataView writes aren't invalidated by memory.grow.
  const subLists = new Array(events.length);
  for (let i = 0; i < events.length; i++) {
    const ev = events[i];
    if (ev.kind === 'sizes') {
      const byteLen = ev.sizes.length * CABI_NODE_SIZE_SIZE;
      const p = byteLen > 0 ? realloc(0, 0, 4, byteLen) >>> 0 : 0;
      const v = new DataView(mem.buffer);
      for (let j = 0; j < ev.sizes.length; j++) {
        const s = ev.sizes[j];
        const o = p + j * CABI_NODE_SIZE_SIZE;
        v.setUint32(o, s.id >>> 0, true);
        v.setFloat32(o + 4, s.width, true);
        v.setFloat32(o + 8, s.height, true);
      }
      subLists[i] = {ptr: p, len: ev.sizes.length};
    } else if (ev.kind === 'scroll') {
      const byteLen = ev.scrolls.length * CABI_NODE_SCROLL_SIZE;
      const p = byteLen > 0 ? realloc(0, 0, 4, byteLen) >>> 0 : 0;
      const v = new DataView(mem.buffer);
      for (let j = 0; j < ev.scrolls.length; j++) {
        const s = ev.scrolls[j];
        const o = p + j * CABI_NODE_SCROLL_SIZE;
        v.setUint32(o, s.id >>> 0, true);
        v.setFloat32(o + 4, s.scrollX, true);
        v.setFloat32(o + 8, s.scrollY, true);
        v.setFloat32(o + 12, s.reachX, true);
        v.setFloat32(o + 16, s.reachY, true);
      }
      subLists[i] = {ptr: p, len: ev.scrolls.length};
    }
  }

  const listPtr = realloc(0, 0, 4, events.length * CABI_CORE_EVENT_SIZE) >>> 0;
  const view = new DataView(mem.buffer);
  for (let i = 0; i < events.length; i++) {
    const ev = events[i];
    const o = listPtr + i * CABI_CORE_EVENT_SIZE;
    if (ev.kind === 'hover' || ev.kind === 'press' || ev.kind === 'focus') {
      const tag = ev.kind === 'hover' ? 0 : ev.kind === 'press' ? 1 : 2;
      view.setUint32(o, tag, true);
      if (ev.target !== null) {
        view.setUint32(o + 4, 1, true);
        view.setUint32(o + 8, ev.target >>> 0, true);
      } else {
        view.setUint32(o + 4, 0, true);
        view.setUint32(o + 8, 0, true);
      }
    } else if (ev.kind === 'sizes') {
      view.setUint32(o, 3, true);
      view.setUint32(o + 4, subLists[i].ptr, true);
      view.setUint32(o + 8, subLists[i].len, true);
    } else if (ev.kind === 'scroll') {
      view.setUint32(o, 4, true);
      view.setUint32(o + 4, subLists[i].ptr, true);
      view.setUint32(o + 8, subLists[i].len, true);
    } else if (ev.kind === 'env') {
      view.setUint32(o, 5, true);
      view.setUint8(o + 4, ev.prefersDark ? 1 : 0);
      view.setUint8(o + 5, ev.prefersReducedMotion ? 1 : 0);
      view.setUint8(o + 6, ev.prefersHighContrast ? 1 : 0);
      view.setUint8(o + 7, ev.isMac ? 1 : 0);
      view.setFloat32(o + 8, ev.textScale, true);
    } else if (ev.kind === 'overlayDismissed') {
      view.setUint32(o, 6, true);
      view.setUint32(o + 4, ev.id >>> 0, true);
      view.setUint8(o + 8, ev.reason & 0xff);
    } else if (ev.kind === 'focusVisible') {
      view.setUint32(o, 7, true);
      view.setUint8(o + 4, ev.focusVisible ? 1 : 0);
    }
  }
  return {ptr: listPtr, len: events.length};
};

// ============================================================================
// Read returned lists/records from `platform.wasm` linear memory
// ============================================================================

export const readU32ListFromPlatform = (mem, retptr) => {
  const view = new DataView(mem.buffer);
  const ptr = view.getUint32(retptr, true);
  const len = view.getUint32(retptr + 4, true);
  const out = new Array(len);
  for (let i = 0; i < len; i++) {
    out[i] = view.getUint32(ptr + i * 4, true);
  }
  return out;
};

export const readOverlayDismissalsFromPlatform = (mem, retptr) => {
  const view = new DataView(mem.buffer);
  const ptr = view.getUint32(retptr, true);
  const len = view.getUint32(retptr + 4, true);
  const out = new Array(len);
  for (let i = 0; i < len; i++) {
    const o = ptr + i * CABI_OVERLAY_DISMISS_SIZE;
    out[i] = {
      node: view.getUint32(o, true),
      reason: view.getUint8(o + 4),
    };
  }
  return out;
};

export const readDeliveriesFromPlatform = (mem, retptr) => {
  const view = new DataView(mem.buffer);
  const listPtr = view.getUint32(retptr, true);
  const listLen = view.getUint32(retptr + 4, true);
  const deliveries = new Array(listLen);
  for (let i = 0; i < listLen; i++) {
    const dOff = listPtr + i * CABI_PLATFORM_DELIVERY_SIZE;
    const callsPtr = view.getUint32(dOff, true);
    const callsLen = view.getUint32(dOff + 4, true);
    const stopsWhenHandled = view.getUint8(dOff + 8) !== 0;
    const calls = new Array(callsLen);
    for (let j = 0; j < callsLen; j++) {
      const cOff = callsPtr + j * CABI_PLATFORM_CALL_SIZE;
      const listener = view.getUint32(cOff, true);
      const kind = view.getUint8(cOff + 4);
      const x = view.getFloat32(cOff + 8, true);
      const y = view.getFloat32(cOff + 12, true);
      const button = view.getUint8(cOff + 16);
      const modifiers = {
        shift: view.getUint8(cOff + 17) !== 0,
        control: view.getUint8(cOff + 18) !== 0,
        alt: view.getUint8(cOff + 19) !== 0,
        meta: view.getUint8(cOff + 20) !== 0,
      };
      const clickCount = view.getUint8(cOff + 21);
      calls[j] = {listener, event: {kind, x, y, button, modifiers, clickCount}};
    }
    deliveries[i] = {stopsWhenHandled, calls};
  }
  return deliveries;
};

/**
 * Snapshot a 24-byte `option<style-value>` from `mem` at `offset` into a
 * self-contained JS object (copying any text payload bytes out of linear memory).
 */
export const snapshotOptStyleValue = (mem, offset) => {
  const view = new DataView(mem.buffer);
  const raw = new Uint8Array(
    mem.buffer,
    offset,
    CABI_OPT_STYLE_VALUE_SIZE,
  ).slice();
  let textBytes = null;
  if (raw[0] !== 0 && raw[4] === 5) {
    const ptr = view.getUint32(offset + 8, true);
    const len = view.getUint32(offset + 12, true);
    textBytes = new Uint8Array(mem.buffer, ptr, len).slice();
  }
  return {raw, textBytes};
};

/**
 * Write a snapshotted `option<style-value>` into `dstMem` at `dstPtr`,
 * allocating any text payload via `dstRealloc`.
 */
export const writeSnapshottedOptStyleValue = (
  dstMem,
  dstRealloc,
  dstPtr,
  snap,
) => {
  let strPtr = 0;
  let strLen = 0;
  if (snap.textBytes !== null && snap.textBytes.length > 0) {
    strLen = snap.textBytes.length;
    strPtr = dstRealloc(0, 0, 1, strLen) >>> 0;
    new Uint8Array(dstMem.buffer, strPtr, strLen).set(snap.textBytes);
  }
  new Uint8Array(dstMem.buffer, dstPtr, CABI_OPT_STYLE_VALUE_SIZE).set(
    snap.raw,
  );
  if (snap.raw[0] !== 0 && snap.raw[4] === 5) {
    const view = new DataView(dstMem.buffer);
    view.setUint32(dstPtr + 8, strPtr, true);
    view.setUint32(dstPtr + 12, strLen, true);
  }
};

export const readWatcherUpdatesFromPlatform = (mem, retptr) => {
  const view = new DataView(mem.buffer);
  const listPtr = view.getUint32(retptr, true);
  const listLen = view.getUint32(retptr + 4, true);
  const updates = new Array(listLen);
  for (let i = 0; i < listLen; i++) {
    const off = listPtr + i * CABI_WATCHER_UPDATE_SIZE;
    const tag = view.getUint8(off);
    const watcher = view.getUint32(off + 4, true);
    if (tag === 0) {
      updates[i] = {
        kind: 'condition',
        watcher,
        holds: view.getUint8(off + 8) !== 0,
      };
    } else if (tag === 1) {
      updates[i] = {
        kind: 'property',
        watcher,
        value: snapshotOptStyleValue(mem, off + 8),
      };
    } else if (tag === 2) {
      updates[i] = {kind: 'ended', watcher};
    } else {
      throw new Error(`Unknown watcher-update tag ${tag}`);
    }
  }
  return updates;
};

// ============================================================================
// Memory-to-memory Canonical ABI copiers (`appMemory` <-> `platformMemory`)
// ============================================================================

const copyRawBytes = (srcMem, srcPtr, byteLen, align, dstMem, dstRealloc) => {
  if (byteLen === 0) return 0;
  const srcSlice = new Uint8Array(srcMem.buffer, srcPtr >>> 0, byteLen).slice();
  const dstPtr = dstRealloc(0, 0, align, byteLen) >>> 0;
  new Uint8Array(dstMem.buffer, dstPtr, byteLen).set(srcSlice);
  return dstPtr;
};

const copyStringSlice = (srcMem, srcPtr, srcLen, dstMem, dstRealloc) => {
  if (srcLen === 0) return {ptr: 0, len: 0};
  const ptr = copyRawBytes(srcMem, srcPtr, srcLen, 1, dstMem, dstRealloc);
  return {ptr, len: srcLen >>> 0};
};

export const copyU32ListTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const ptr = copyRawBytes(srcMem, srcPtr, count * 4, 4, dstMem, dstRealloc);
  return {ptr, len: count >>> 0};
};

const copyOptStr = (srcMem, srcView, optOff, dstMem, dstRealloc) => {
  if (srcView.getUint8(optOff) === 0) return null;
  const p = srcView.getUint32(optOff + 4, true);
  const l = srcView.getUint32(optOff + 8, true);
  return copyStringSlice(srcMem, p, l, dstMem, dstRealloc);
};

export const copyBytesTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const ptr = copyRawBytes(srcMem, srcPtr, count, 1, dstMem, dstRealloc);
  return {ptr, len: count >>> 0};
};

export const copyVectorLayersTo = (
  srcMem,
  srcPtr,
  count,
  dstMem,
  dstRealloc,
) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_VECTOR_LAYER_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_VECTOR_LAYER_SIZE;
    const pTag = srcView.getUint8(sOff);
    const p = srcView.getUint32(sOff + 4, true);
    const l = srcView.getUint32(sOff + 8, true);
    if (pTag === 0) {
      const cmdPtr =
        l > 0
          ? copyRawBytes(
              srcMem,
              p,
              l * CABI_PATH_CMD_SIZE,
              4,
              dstMem,
              dstRealloc,
            )
          : 0;
      patches.push({i, ptr: cmdPtr, len: l >>> 0});
    } else {
      const copied = copyStringSlice(srcMem, p, l, dstMem, dstRealloc);
      patches.push({i, ptr: copied.ptr, len: copied.len});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_VECTOR_LAYER_SIZE;
      dstView.setUint32(dOff + 4, p.ptr, true);
      dstView.setUint32(dOff + 8, p.len, true);
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

export const copyTextSpansTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_TEXT_SPAN_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_TEXT_SPAN_SIZE;
    // font-family: option<string> @36..48
    const ff = copyOptStr(srcMem, srcView, sOff + 36, dstMem, dstRealloc);
    if (ff) {
      patches.push({i, ff});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_TEXT_SPAN_SIZE;
      dstView.setUint32(dOff + 40, p.ff.ptr, true);
      dstView.setUint32(dOff + 44, p.ff.len, true);
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

export const copyRangeDecorationsTo = (
  srcMem,
  srcPtr,
  count,
  dstMem,
  dstRealloc,
) => {
  if (count === 0) return {ptr: 0, len: 0};
  const ptr = copyRawBytes(
    srcMem,
    srcPtr,
    count * CABI_RANGE_DECORATION_SIZE,
    4,
    dstMem,
    dstRealloc,
  );
  return {ptr, len: count >>> 0};
};

export const copyTextCaretsTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const ptr = copyRawBytes(
    srcMem,
    srcPtr,
    count * CABI_TEXT_CARET_SIZE,
    4,
    dstMem,
    dstRealloc,
  );
  return {ptr, len: count >>> 0};
};

export const transcodeShowOverlayArgs = (
  srcMem,
  srcPtr,
  dstMem,
  dstRealloc,
) => {
  const sView = new DataView(srcMem.buffer);
  const s = srcPtr >>> 0;
  const node = sView.getUint32(s, true);
  const hasAnchorNode = sView.getUint8(s + 4) !== 0;
  const anchorNode = hasAnchorNode ? sView.getUint32(s + 8, true) : 0;
  const tier = sView.getUint8(s + 12);
  const hasAnchorSpec = sView.getUint8(s + 16) !== 0;
  const hasAnchor = hasAnchorNode && hasAnchorSpec;
  const target = hasAnchor ? sView.getUint32(s + 20, true) : 0;
  const placement = hasAnchor ? sView.getUint8(s + 24) : 0;
  const mainOffset = hasAnchor ? sView.getFloat32(s + 28, true) : 0;
  const crossOffset = hasAnchor ? sView.getFloat32(s + 32, true) : 0;
  const flip = hasAnchor ? sView.getUint8(s + 36) : 0;
  const shift = hasAnchor ? sView.getUint8(s + 37) : 0;
  const modal = sView.getUint8(s + 40);
  const hasScrim = sView.getUint8(s + 44) !== 0;
  const scrimR = hasScrim ? sView.getFloat32(s + 48, true) : 0;
  const scrimG = hasScrim ? sView.getFloat32(s + 52, true) : 0;
  const scrimB = hasScrim ? sView.getFloat32(s + 56, true) : 0;
  const scrimA = hasScrim ? sView.getFloat32(s + 60, true) : 0;
  const dismissOnOutside = sView.getUint8(s + 64);
  const dismissOnEscape = sView.getUint8(s + 65);

  const dstPtr = dstRealloc(0, 0, 4, 64) >>> 0;
  const dView = new DataView(dstMem.buffer);
  dView.setUint32(dstPtr, node, true);
  dView.setUint8(dstPtr + 4, tier);
  dView.setUint8(dstPtr + 8, hasAnchor ? 1 : 0);
  if (hasAnchor) {
    dView.setUint32(dstPtr + 12, anchorNode, true);
    dView.setUint32(dstPtr + 16, target, true);
    dView.setUint8(dstPtr + 20, placement);
    dView.setFloat32(dstPtr + 24, mainOffset, true);
    dView.setFloat32(dstPtr + 28, crossOffset, true);
    dView.setUint8(dstPtr + 32, flip ? 1 : 0);
    dView.setUint8(dstPtr + 33, shift ? 1 : 0);
  }
  dView.setUint8(dstPtr + 36, modal ? 1 : 0);
  dView.setUint8(dstPtr + 40, hasScrim ? 1 : 0);
  if (hasScrim) {
    dView.setFloat32(dstPtr + 44, scrimR, true);
    dView.setFloat32(dstPtr + 48, scrimG, true);
    dView.setFloat32(dstPtr + 52, scrimB, true);
    dView.setFloat32(dstPtr + 56, scrimA, true);
  }
  dView.setUint8(dstPtr + 60, dismissOnOutside ? 1 : 0);
  dView.setUint8(dstPtr + 61, dismissOnEscape ? 1 : 0);
  return {node, ptr: dstPtr};
};

export const copyNodeDefsTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_NODE_DEF_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_NODE_DEF_SIZE;
    let content = null;
    let family = null;
    let vectorLayers = null;
    // node-style at +160; tag=2 is text, tag=3 is vector
    const styleTag = srcView.getUint8(sOff + 160);
    if (styleTag === 2) {
      const cPtr = srcView.getUint32(sOff + 164, true);
      const cLen = srcView.getUint32(sOff + 168, true);
      const fPtr = srcView.getUint32(sOff + 172, true);
      const fLen = srcView.getUint32(sOff + 176, true);
      content = copyStringSlice(srcMem, cPtr, cLen, dstMem, dstRealloc);
      family = copyStringSlice(srcMem, fPtr, fLen, dstMem, dstRealloc);
    } else if (styleTag === 3) {
      const lPtr = srcView.getUint32(sOff + 180, true);
      const lLen = srcView.getUint32(sOff + 184, true);
      vectorLayers = copyVectorLayersTo(srcMem, lPtr, lLen, dstMem, dstRealloc);
    }
    let semName = null;
    let semDesc = null;
    let semValText = null;
    // semantics: option<semantics> at +420
    if (srcView.getUint8(sOff + 420) !== 0) {
      const semOff = sOff + 424;
      semName = copyOptStr(srcMem, srcView, semOff + 4, dstMem, dstRealloc);
      semDesc = copyOptStr(srcMem, srcView, semOff + 16, dstMem, dstRealloc);
      semValText = copyOptStr(srcMem, srcView, semOff + 56, dstMem, dstRealloc);
    }
    if (content || family || vectorLayers || semName || semDesc || semValText) {
      patches.push({
        i,
        content,
        family,
        vectorLayers,
        semName,
        semDesc,
        semValText,
      });
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_NODE_DEF_SIZE;
      if (p.content) {
        dstView.setUint32(dOff + 164, p.content.ptr, true);
        dstView.setUint32(dOff + 168, p.content.len, true);
      }
      if (p.family) {
        dstView.setUint32(dOff + 172, p.family.ptr, true);
        dstView.setUint32(dOff + 176, p.family.len, true);
      }
      if (p.vectorLayers) {
        dstView.setUint32(dOff + 180, p.vectorLayers.ptr, true);
        dstView.setUint32(dOff + 184, p.vectorLayers.len, true);
      }
      const dSem = dOff + 424;
      if (p.semName) {
        dstView.setUint32(dSem + 8, p.semName.ptr, true);
        dstView.setUint32(dSem + 12, p.semName.len, true);
      }
      if (p.semDesc) {
        dstView.setUint32(dSem + 20, p.semDesc.ptr, true);
        dstView.setUint32(dSem + 24, p.semDesc.len, true);
      }
      if (p.semValText) {
        dstView.setUint32(dSem + 60, p.semValText.ptr, true);
        dstView.setUint32(dSem + 64, p.semValText.len, true);
      }
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

export const copyBindingsTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const ptr = copyRawBytes(
    srcMem,
    srcPtr,
    count * CABI_BINDING_SIZE,
    4,
    dstMem,
    dstRealloc,
  );
  return {ptr, len: count >>> 0};
};

export const copyBindingUpdatesTo = (
  srcMem,
  srcPtr,
  count,
  dstMem,
  dstRealloc,
) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_BINDING_UPDATE_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_BINDING_UPDATE_SIZE;
    const tag = srcView.getUint8(sOff + 4);
    // tag=0: content(string @8..16), tag=2: text-style(family string @8..16)
    if (tag === 0 || tag === 2) {
      const p = srcView.getUint32(sOff + 8, true);
      const l = srcView.getUint32(sOff + 12, true);
      const copied = copyStringSlice(srcMem, p, l, dstMem, dstRealloc);
      patches.push({i, kind: 'str', copied});
    } else if (tag === 5 && srcView.getUint8(sOff + 8) !== 0) {
      // tag=5: semantics(option<semantics> @8..80)
      const semOff = sOff + 12;
      const semName = copyOptStr(
        srcMem,
        srcView,
        semOff + 4,
        dstMem,
        dstRealloc,
      );
      const semDesc = copyOptStr(
        srcMem,
        srcView,
        semOff + 16,
        dstMem,
        dstRealloc,
      );
      const semValText = copyOptStr(
        srcMem,
        srcView,
        semOff + 56,
        dstMem,
        dstRealloc,
      );
      if (semName || semDesc || semValText) {
        patches.push({i, kind: 'sem', semName, semDesc, semValText});
      }
    } else if (tag === 6) {
      // tag=6: vector(vector-graphic @8), layers list at +24/+28
      const lPtr = srcView.getUint32(sOff + 24, true);
      const lLen = srcView.getUint32(sOff + 28, true);
      const copied = copyVectorLayersTo(srcMem, lPtr, lLen, dstMem, dstRealloc);
      patches.push({i, kind: 'vector', copied});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_BINDING_UPDATE_SIZE;
      if (p.kind === 'str') {
        dstView.setUint32(dOff + 8, p.copied.ptr, true);
        dstView.setUint32(dOff + 12, p.copied.len, true);
      } else if (p.kind === 'vector') {
        dstView.setUint32(dOff + 24, p.copied.ptr, true);
        dstView.setUint32(dOff + 28, p.copied.len, true);
      } else {
        const dSem = dOff + 12;
        if (p.semName) {
          dstView.setUint32(dSem + 8, p.semName.ptr, true);
          dstView.setUint32(dSem + 12, p.semName.len, true);
        }
        if (p.semDesc) {
          dstView.setUint32(dSem + 20, p.semDesc.ptr, true);
          dstView.setUint32(dSem + 24, p.semDesc.len, true);
        }
        if (p.semValText) {
          dstView.setUint32(dSem + 60, p.semValText.ptr, true);
          dstView.setUint32(dSem + 64, p.semValText.len, true);
        }
      }
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

export const copyConditionsTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_CONDITION_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_CONDITION_SIZE;
    const tag = srcView.getUint8(sOff);
    // tag=4: all(list<u32> @4..12), tag=5: any(list<u32> @4..12)
    if (tag === 4 || tag === 5) {
      const p = srcView.getUint32(sOff + 4, true);
      const l = srcView.getUint32(sOff + 8, true);
      const copied = copyU32ListTo(srcMem, p, l, dstMem, dstRealloc);
      patches.push({i, copied});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_CONDITION_SIZE;
      dstView.setUint32(dOff + 4, p.copied.ptr, true);
      dstView.setUint32(dOff + 8, p.copied.len, true);
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

export const copyDeclarationsTo = (
  srcMem,
  srcPtr,
  count,
  dstMem,
  dstRealloc,
) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_DECLARATION_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_DECLARATION_SIZE;
    // value: style-value @8; tag=5 is text(string @12..20)
    if (srcView.getUint8(sOff + 8) === 5) {
      const p = srcView.getUint32(sOff + 12, true);
      const l = srcView.getUint32(sOff + 16, true);
      const copied = copyStringSlice(srcMem, p, l, dstMem, dstRealloc);
      patches.push({i, copied});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_DECLARATION_SIZE;
      dstView.setUint32(dOff + 12, p.copied.ptr, true);
      dstView.setUint32(dOff + 16, p.copied.len, true);
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

export const copyRulesTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_RULE_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_RULE_SIZE;
    // then: list<declaration> @8..16
    const p = srcView.getUint32(sOff + 8, true);
    const l = srcView.getUint32(sOff + 12, true);
    const copied = copyDeclarationsTo(srcMem, p, l, dstMem, dstRealloc);
    patches.push({i, copied});
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_RULE_SIZE;
      dstView.setUint32(dOff + 8, p.copied.ptr, true);
      dstView.setUint32(dOff + 12, p.copied.len, true);
    }
  }
  return {ptr: dstPtr, len: count >>> 0};
};

// ============================================================================
// Write deliveries into app guest linear memory
// ============================================================================

export const writeDelivery = (guestMemory, ptr, event, replyHandle) => {
  const view = new DataView(guestMemory.buffer);
  view.setUint8(ptr, event.kind & 0xff);
  view.setUint8(ptr + 1, 0);
  view.setUint16(ptr + 2, 0, true);
  view.setFloat32(ptr + 4, event.x, true);
  view.setFloat32(ptr + 8, event.y, true);
  view.setUint8(ptr + 12, event.button & 0xff);
  const m = event.modifiers ?? {};
  view.setUint8(ptr + 13, m.shift ? 1 : 0);
  view.setUint8(ptr + 14, m.control ? 1 : 0);
  view.setUint8(ptr + 15, m.alt ? 1 : 0);
  view.setUint8(ptr + 16, m.meta ? 1 : 0);
  view.setUint8(ptr + 17, (event.clickCount ?? 0) & 0xff);
  view.setUint16(ptr + 18, 0, true);
  if (replyHandle !== null) {
    view.setUint8(ptr + 20, 1);
    view.setUint8(ptr + 21, 0);
    view.setUint16(ptr + 22, 0, true);
    view.setUint32(ptr + 24, replyHandle >>> 0, true);
  } else {
    view.setUint32(ptr + 20, 0, true);
    view.setUint32(ptr + 24, 0, true);
  }
};

export const writeKeyDelivery = (
  guestMemory,
  guestRealloc,
  ptr,
  event,
  replyHandle,
) => {
  const allocStr = (str) => {
    const bytes = textEncoder.encode(str);
    if (bytes.length === 0) return {ptr: 0, len: 0};
    const p = guestRealloc(0, 0, 1, bytes.length) >>> 0;
    new Uint8Array(guestMemory.buffer, p, bytes.length).set(bytes);
    return {ptr: p, len: bytes.length};
  };

  const keySlice = allocStr(event.key ?? '');
  const codeSlice = allocStr(event.code ?? '');
  const hasText = event.text !== null && event.text !== undefined;
  const textSlice = hasText ? allocStr(event.text) : {ptr: 0, len: 0};

  const view = new DataView(guestMemory.buffer);
  view.setUint32(ptr, event.down ? 1 : 0, true);
  view.setUint32(ptr + 4, keySlice.ptr, true);
  view.setUint32(ptr + 8, keySlice.len, true);
  view.setUint32(ptr + 12, codeSlice.ptr, true);
  view.setUint32(ptr + 16, codeSlice.len, true);
  const m = event.modifiers ?? {};
  view.setUint8(ptr + 20, m.shift ? 1 : 0);
  view.setUint8(ptr + 21, m.control ? 1 : 0);
  view.setUint8(ptr + 22, m.alt ? 1 : 0);
  view.setUint8(ptr + 23, m.meta ? 1 : 0);
  view.setUint32(ptr + 24, event.repeat ? 1 : 0, true);
  view.setUint32(ptr + 28, hasText ? 1 : 0, true);
  view.setUint32(ptr + 32, textSlice.ptr, true);
  view.setUint32(ptr + 36, textSlice.len, true);
  view.setUint32(ptr + 40, replyHandle >>> 0, true);
};

export const encodeKeyEvent = (event) => {
  const out = new BinaryWriter(64);
  out.u8(event.down ? 1 : 0);
  out.string(event.key ?? '');
  out.string(event.code ?? '');
  const m = event.modifiers ?? {};
  const bits =
    (m.shift ? 1 : 0) |
    (m.control ? 2 : 0) |
    (m.alt ? 4 : 0) |
    (m.meta ? 8 : 0);
  out.u8(bits);
  out.u8(event.repeat ? 1 : 0);
  if (event.text !== null && event.text !== undefined) {
    out.u8(1);
    out.string(event.text);
  } else {
    out.u8(0);
  }
  return out.finish();
};

export const decodeUtf8 = (bytes) => textDecoder.decode(bytes);
