/**
 * Component Model Canonical ABI reader/writer & memory-to-memory copier for
 * `zenafx:host/{scene,style,events}`, `zenafx:platform/runtime`, and
 * `zenafx:core/render`, plus binary encoding/decoding for the
 * `zenafx-web-engine` wasm32 module (`RenderCore`).
 */

const textDecoder = new TextDecoder('utf-8');
const textEncoder = new TextEncoder();

// Canonical ABI struct sizes (bytes)
export const CABI_NODE_DEF_SIZE = 132;
export const CABI_BINDING_SIZE = 8;
export const CABI_BINDING_UPDATE_SIZE = 60;
export const CABI_DELIVERY_SIZE = 24;
export const CABI_KEY_DELIVERY_SIZE = 44;
export const CABI_RENDER_OP_SIZE = 132;
export const CABI_CORE_EVENT_SIZE = 12;
export const CABI_NODE_SIZE_SIZE = 12;
export const CABI_NODE_SCROLL_SIZE = 20;
export const CABI_CONDITION_SIZE = 36;
export const CABI_DECLARATION_SIZE = 32;
export const CABI_RULE_SIZE = 16;
export const CABI_OPT_STYLE_VALUE_SIZE = 24;
export const CABI_WATCHER_UPDATE_SIZE = 32;
export const CABI_PLATFORM_DELIVERY_SIZE = 12;
export const CABI_PLATFORM_CALL_SIZE = 20;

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

const copyBoxStyle = (view, offset, out) => {
  copyOptColor(view, offset, out); // 0..20
  copyOptColor(view, offset + 20, out); // 20..40
  out.f32(view.getFloat32(offset + 40, true)); // border-width
  out.f32(view.getFloat32(offset + 44, true)); // corner-radius
  out.f32(view.getFloat32(offset + 48, true)); // opacity
};

const copyTextStyle = (memBytes, view, offset, out) => {
  out.bytes(readStringBytes(memBytes, view, offset)); // family: 0..8
  out.f32(view.getFloat32(offset + 8, true)); // size
  out.u16(view.getUint16(offset + 12, true)); // weight
  out.u8(view.getUint8(offset + 14) ? 1 : 0); // italic
  copyColor(view, offset + 16, out); // color: 16..32
};

const copyLength = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 1 || tag === 2) {
    out.f32(view.getFloat32(offset + 4, true));
  }
};

const copyBox = (view, offset, out) => {
  copyLength(view, offset, out); // width: 0..8
  copyLength(view, offset + 8, out); // height: 8..16
  out.f32(view.getFloat32(offset + 16, true)); // grow
  out.f32(view.getFloat32(offset + 20, true)); // shrink
  out.f32(view.getFloat32(offset + 24, true)); // top
  out.f32(view.getFloat32(offset + 28, true)); // right
  out.f32(view.getFloat32(offset + 32, true)); // bottom
  out.f32(view.getFloat32(offset + 36, true)); // left
  out.u8(view.getUint8(offset + 40)); // overflow-x
  out.u8(view.getUint8(offset + 41)); // overflow-y
};

const copyLayout = (view, offset, out) => {
  const tag = view.getUint8(offset);
  out.u8(tag);
  if (tag === 0) {
    out.u8(view.getUint8(offset + 4)); // axis
    out.u8(view.getUint8(offset + 5)); // justify-content
    out.u8(view.getUint8(offset + 6)); // align-items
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
  }
};

const copyRenderNodeDef = (memBytes, view, offset, out) => {
  copyBox(view, offset, out); // 0..44
  copyLayout(view, offset + 44, out); // 44..60
  copyNodeStyle(memBytes, view, offset + 60, out); // 60..116
  out.u8(view.getUint8(offset + 116)); // cursor
  out.u8(view.getUint8(offset + 117) ? 1 : 0); // focusable
  out.u8(view.getUint8(offset + 118) ? 1 : 0); // editable
  out.u8(view.getUint8(offset + 119) ? 1 : 0); // unselectable
  out.u8(view.getUint8(offset + 120)); // watched flags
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
  const events = readCoreEvents(r);
  return {wasCaptured, needsRedraw, target, events};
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
  return {defaultAction, focused};
};

export const decodeRect = (bytes) => {
  const r = new BinaryReader(bytes);
  return {x: r.f32(), y: r.f32(), width: r.f32(), height: r.f32()};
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
      calls[j] = {listener, event: {kind, x, y, button}};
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

export const copyNodeDefsTo = (srcMem, srcPtr, count, dstMem, dstRealloc) => {
  if (count === 0) return {ptr: 0, len: 0};
  const byteLen = count * CABI_NODE_DEF_SIZE;
  const dstPtr = copyRawBytes(srcMem, srcPtr, byteLen, 4, dstMem, dstRealloc);

  const srcView = new DataView(srcMem.buffer);
  const patches = [];
  for (let i = 0; i < count; i++) {
    const sOff = (srcPtr >>> 0) + i * CABI_NODE_DEF_SIZE;
    // node-style at +60; tag=2 is text: content string @64, family string @72
    if (srcView.getUint8(sOff + 60) === 2) {
      const cPtr = srcView.getUint32(sOff + 64, true);
      const cLen = srcView.getUint32(sOff + 68, true);
      const fPtr = srcView.getUint32(sOff + 72, true);
      const fLen = srcView.getUint32(sOff + 76, true);
      const content = copyStringSlice(srcMem, cPtr, cLen, dstMem, dstRealloc);
      const family = copyStringSlice(srcMem, fPtr, fLen, dstMem, dstRealloc);
      patches.push({i, content, family});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_NODE_DEF_SIZE;
      dstView.setUint32(dOff + 64, p.content.ptr, true);
      dstView.setUint32(dOff + 68, p.content.len, true);
      dstView.setUint32(dOff + 72, p.family.ptr, true);
      dstView.setUint32(dOff + 76, p.family.len, true);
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
      patches.push({i, copied});
    }
  }
  if (patches.length > 0) {
    const dstView = new DataView(dstMem.buffer);
    for (const p of patches) {
      const dOff = dstPtr + p.i * CABI_BINDING_UPDATE_SIZE;
      dstView.setUint32(dOff + 8, p.copied.ptr, true);
      dstView.setUint32(dOff + 12, p.copied.len, true);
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
  view.setUint8(ptr + 13, 0);
  view.setUint16(ptr + 14, 0, true);
  if (replyHandle !== null) {
    view.setUint8(ptr + 16, 1);
    view.setUint8(ptr + 17, 0);
    view.setUint16(ptr + 18, 0, true);
    view.setUint32(ptr + 20, replyHandle >>> 0, true);
  } else {
    view.setUint32(ptr + 16, 0, true);
    view.setUint32(ptr + 20, 0, true);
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
