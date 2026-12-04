/**
 * JS host adapter for the ZenaFX platform component (`platform.wasm` —
 * `zenafx:platform@0.1.0` over `zenafx:core/render@0.1.0`).
 *
 * Mirrors `packages/zenafx/src/loader/platform.rs`: instantiates the compiled
 * Zena platform component directly in V8/browser WasmGC, binds its
 * `zenafx:core/render@0.1.0` imports to `RenderEngine` (`RenderCore`), and
 * exposes synchronous methods for `ZenaFxComponentRunner`.
 */

import {extractCoreModules} from './component-parser.js';
import {
  copyBindingsTo,
  copyBindingUpdatesTo,
  copyBytesTo,
  copyConditionsTo,
  copyDeclarationsTo,
  copyNodeDefsTo,
  copyRangeDecorationsTo,
  copyRulesTo,
  copyTextCaretsTo,
  copyTextSpansTo,
  copyU32ListTo,
  readDeliveriesFromPlatform,
  readOverlayDismissalsFromPlatform,
  readU32ListFromPlatform,
  readWatcherUpdatesFromPlatform,
  snapshotOptStyleValue,
  snapshotNodeSummaries,
  transcodeRenderOps,
  transcodeShowOverlayArgs,
  writeCoreEventsToPlatform,
  writeNodeSummariesToGuest,
  writeOptRenderNodeMetrics,
  writeOptTextMetrics,
  writeSnapshottedOptStyleValue,
} from './cabi.js';

const textEncoder = new TextEncoder();

/**
 * A compiled `platform.wasm` component, reusable across many scene instances.
 */
export class PlatformModule {
  #runtimeModule;
  #platformModule;

  constructor(runtimeModule, platformModule) {
    this.#runtimeModule = runtimeModule;
    this.#platformModule = platformModule;
  }

  /**
   * Compile `platform.wasm` component bytes once.
   * @param {Uint8Array | ArrayBuffer} componentBytes
   */
  static async compile(componentBytes) {
    const rawModules = extractCoreModules(componentBytes);
    if (rawModules.length === 0) {
      throw new Error(
        'Platform component contains no embedded core Wasm modules',
      );
    }
    const compiled = await Promise.all(
      rawModules.map((m) => WebAssembly.compile(m)),
    );
    let runtimeModule = null;
    let platformModule = null;
    for (const mod of compiled) {
      const exports = WebAssembly.Module.exports(mod);
      const exportNames = new Set(exports.map((e) => e.name));
      const imports = WebAssembly.Module.imports(mod);
      if (
        exportNames.has('memory') &&
        exportNames.has('realloc') &&
        imports.length === 0 &&
        runtimeModule === null
      ) {
        runtimeModule = mod;
      } else {
        platformModule = mod;
      }
    }
    if (platformModule === null) {
      platformModule = compiled[compiled.length - 1];
    }
    return new PlatformModule(runtimeModule, platformModule);
  }

  /**
   * Instantiate a fresh platform component connected to `engine` (`RenderCore`).
   * @param {import('./engine-bridge.js').RenderEngine} engine
   */
  async instantiate(engine) {
    /** @type {Record<string, any>} */
    const runtimeExports = {};
    /** @type {WebAssembly.Memory | null} */
    let memory = null;
    /** @type {any} */
    let realloc = null;

    if (this.#runtimeModule !== null) {
      const rtInst = await WebAssembly.instantiate(this.#runtimeModule, {});
      Object.assign(runtimeExports, rtInst.exports);
      memory = /** @type {WebAssembly.Memory} */ (rtInst.exports.memory);
      realloc = rtInst.exports.realloc;
    }

    const coreImpl = {
      apply: (opsPtr, opsLen) => {
        const payload = transcodeRenderOps(memory, opsPtr, opsLen);
        engine.coreApply(payload);
      },
      selection: (rid, retptr) => {
        const sel = engine.coreSelection(rid);
        const view = new DataView(memory.buffer);
        if (sel === null) {
          view.setUint32(retptr, 0, true);
          view.setUint32(retptr + 4, 0, true);
          view.setUint32(retptr + 8, 0, true);
        } else {
          view.setUint32(retptr, 1, true);
          view.setUint32(retptr + 4, sel.anchor >>> 0, true);
          view.setUint32(retptr + 8, sel.focus >>> 0, true);
        }
      },
      select: (rid, anchor, focus) => {
        engine.coreSelect(rid, anchor, focus);
      },
      'set-scroll': (rid, x, y) => {
        engine.coreSetScroll(rid, x, y);
      },
      bounds: (rid, retptr) => {
        const rect = engine.coreBounds(rid);
        const view = new DataView(memory.buffer);
        if (rect === null) {
          view.setUint32(retptr, 0, true);
        } else {
          view.setUint32(retptr, 1, true);
          view.setFloat32(retptr + 4, rect.x, true);
          view.setFloat32(retptr + 8, rect.y, true);
          view.setFloat32(retptr + 12, rect.width, true);
          view.setFloat32(retptr + 16, rect.height, true);
        }
      },
      'capture-pointer': (hasId, rid) => {
        engine.coreCapturePointer(hasId !== 0 ? rid : null);
      },
      focus: (hasId, rid) => {
        const res = engine.coreFocus(hasId !== 0 ? rid : null);
        return res.focusVisible ? 1 : 0;
      },
      'create-image': (bytesPtr, bytesLen, retptr) => {
        const slice =
          bytesLen > 0
            ? new Uint8Array(
                memory.buffer,
                bytesPtr >>> 0,
                bytesLen >>> 0,
              ).slice()
            : new Uint8Array(0);
        const res = engine.coreCreateImage(slice);
        if (res.ok) {
          const view = new DataView(memory.buffer);
          view.setUint8(retptr, 0);
          view.setUint32(retptr + 4, res.value >>> 0, true);
        } else {
          const errBytes = textEncoder.encode(res.error);
          const errPtr =
            errBytes.length > 0 ? realloc(0, 0, 1, errBytes.length) >>> 0 : 0;
          if (errBytes.length > 0) {
            new Uint8Array(memory.buffer, errPtr, errBytes.length).set(
              errBytes,
            );
          }
          const view = new DataView(memory.buffer);
          view.setUint8(retptr, 1);
          view.setUint32(retptr + 4, errPtr, true);
          view.setUint32(retptr + 8, errBytes.length, true);
        }
      },
      'drop-image': (id) => {
        engine.coreDropImage(id >>> 0);
      },
      'image-size': (id, retptr) => {
        const sz = engine.coreImageSize(id >>> 0);
        const view = new DataView(memory.buffer);
        if (sz === null) {
          view.setUint8(retptr, 0);
        } else {
          view.setUint8(retptr, 1);
          view.setFloat32(retptr + 4, sz.width, true);
          view.setFloat32(retptr + 8, sz.height, true);
        }
      },
      'text-index-at': (rid, x, y) => engine.coreTextIndexAt(rid >>> 0, x, y),
      'text-caret-rect': (rid, offset, retptr) => {
        const rect = engine.coreTextCaretRect(rid >>> 0, offset >>> 0);
        const view = new DataView(memory.buffer);
        if (rect === null) {
          view.setUint8(retptr, 0);
        } else {
          view.setUint8(retptr, 1);
          view.setFloat32(retptr + 4, rect.x, true);
          view.setFloat32(retptr + 8, rect.y, true);
          view.setFloat32(retptr + 12, rect.width, true);
          view.setFloat32(retptr + 16, rect.height, true);
        }
      },
      'text-range-rects': (rid, start, end, retptr) => {
        const rects = engine.coreTextRangeRects(
          rid >>> 0,
          start >>> 0,
          end >>> 0,
        );
        const byteLen = rects.length * 16;
        const listPtr = byteLen > 0 ? realloc(0, 0, 4, byteLen) >>> 0 : 0;
        const view = new DataView(memory.buffer);
        for (let i = 0; i < rects.length; i++) {
          const r = rects[i];
          const o = listPtr + i * 16;
          view.setFloat32(o, r.x, true);
          view.setFloat32(o + 4, r.y, true);
          view.setFloat32(o + 8, r.width, true);
          view.setFloat32(o + 12, r.height, true);
        }
        view.setUint32(retptr, listPtr, true);
        view.setUint32(retptr + 4, rects.length, true);
      },
      'text-move-line': (rid, offset, delta, hasPref, prefX) =>
        engine.coreTextMoveLine(
          rid >>> 0,
          offset >>> 0,
          delta | 0,
          hasPref !== 0 ? prefX : null,
        ),
      'text-word-bounds': (rid, offset, retptr) => {
        const range = engine.coreTextWordBounds(rid >>> 0, offset >>> 0);
        const view = new DataView(memory.buffer);
        view.setUint32(retptr, range.start >>> 0, true);
        view.setUint32(retptr + 4, range.end >>> 0, true);
      },
      'get-node-metrics': (rid, retptr) => {
        const metrics = engine.coreNodeMetrics(rid >>> 0);
        const view = new DataView(memory.buffer);
        writeOptRenderNodeMetrics(view, retptr, metrics);
      },
      'get-text-metrics': (rid, retptr) => {
        const metrics = engine.coreTextMetrics(rid >>> 0);
        const view = new DataView(memory.buffer);
        writeOptTextMetrics(view, retptr, metrics);
      },
    };

    const imports = {};
    const ensureNs = (ns) => {
      if (!imports[ns]) imports[ns] = {};
      return imports[ns];
    };

    for (const desc of WebAssembly.Module.imports(this.#platformModule)) {
      const ns = ensureNs(desc.module);
      if (desc.module === 'zena:runtime') {
        ns[desc.name] = runtimeExports[desc.name];
      } else if (desc.module === 'zenafx:core/render@0.1.0') {
        if (!(desc.name in coreImpl)) {
          throw new Error(
            `Unsupported zenafx:core/render import '${desc.name}'`,
          );
        }
        ns[desc.name] = coreImpl[desc.name];
      } else if (desc.module === 'canon') {
        // Platform component is purely synchronous; provide harmless stubs for
        // unused stdlib async runtime imports.
        ns[desc.name] = desc.name.startsWith('future.new#')
          ? () => 0n
          : () => 0;
      } else {
        throw new Error(
          `Platform component requested unexpected import '${desc.module}'.'${desc.name}'`,
        );
      }
    }

    const inst = await WebAssembly.instantiate(this.#platformModule, imports);
    return new PlatformRuntime(engine, inst.exports, memory, realloc);
  }
}

/**
 * One live ZenaFX platform component instance running synchronously over
 * `RenderEngine` (`RenderCore`).
 */
export class PlatformRuntime {
  #engine;
  #exports;
  #memory;
  #realloc;

  constructor(engine, exports, memory, realloc) {
    this.#engine = engine;
    this.#exports = exports;
    this.#memory = memory;
    this.#realloc = realloc;
  }

  #postReturn(retptr) {
    if (this.#exports.cabi_post_return) {
      this.#exports.cabi_post_return(retptr);
    }
  }

  root() {
    return this.#exports.root() >>> 0;
  }

  createNode() {
    return this.#exports.createNode() >>> 0;
  }

  dropNode(id) {
    return this.#exports.dropNode(id >>> 0) !== 0;
  }

  renderFromGuest(
    guestMemory,
    node,
    templateTag,
    templateId,
    nodesPtr,
    nodesLen,
    bindingsPtr,
    bindingsLen,
    holesPtr,
    holesLen,
  ) {
    let pNodes = {ptr: 0, len: 0};
    let pBindings = {ptr: 0, len: 0};
    if (templateTag === 1) {
      pNodes = copyNodeDefsTo(
        guestMemory,
        nodesPtr,
        nodesLen,
        this.#memory,
        this.#realloc,
      );
      pBindings = copyBindingsTo(
        guestMemory,
        bindingsPtr,
        bindingsLen,
        this.#memory,
        this.#realloc,
      );
    }
    const pUpdates = copyBindingUpdatesTo(
      guestMemory,
      holesPtr,
      holesLen,
      this.#memory,
      this.#realloc,
    );
    this.#exports.render_export_sync$componentLift(
      node >>> 0,
      templateTag >>> 0,
      templateId >>> 0,
      pNodes.ptr,
      pNodes.len,
      pBindings.ptr,
      pBindings.len,
      pUpdates.ptr,
      pUpdates.len,
    );
  }

  content(node, slot, count) {
    const retptr = this.#exports.content_export_sync$componentLift(
      node >>> 0,
      slot >>> 0,
      count >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const has = view.getUint8(retptr) !== 0;
    let ids = null;
    if (has) {
      const ptr = view.getUint32(retptr + 4, true);
      const len = view.getUint32(retptr + 8, true);
      ids = new Array(len);
      for (let i = 0; i < len; i++) {
        ids[i] = view.getUint32(ptr + i * 4, true);
      }
    }
    this.#postReturn(retptr);
    return ids;
  }

  setSlotFromGuest(guestMemory, node, slot, listPtr, listLen) {
    const copied = copyU32ListTo(
      guestMemory,
      listPtr,
      listLen,
      this.#memory,
      this.#realloc,
    );
    return (
      this.#exports.setSlot_export_sync$componentLift(
        node >>> 0,
        slot >>> 0,
        copied.ptr,
        copied.len,
      ) !== 0
    );
  }

  listenPointer(node, target, listenerId, kind, scope, phase) {
    return (
      this.#exports.listenPointer_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        listenerId >>> 0,
        kind >>> 0,
        scope >>> 0,
        phase >>> 0,
      ) !== 0
    );
  }

  listenKeys(node, target, listenerId, phase) {
    return (
      this.#exports.listenKeys_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        listenerId >>> 0,
        phase >>> 0,
      ) !== 0
    );
  }

  unlisten(listenerId) {
    this.#exports.unlisten(listenerId >>> 0);
  }

  selection(node, target) {
    const retptr = this.#exports.selection_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const has = view.getUint8(retptr) !== 0;
    const sel = has
      ? {
          anchor: view.getUint32(retptr + 4, true),
          focus: view.getUint32(retptr + 8, true),
        }
      : null;
    this.#postReturn(retptr);
    return sel;
  }

  select(node, target, anchor, focus) {
    return (
      this.#exports.select_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        anchor >>> 0,
        focus >>> 0,
      ) !== 0
    );
  }

  setScroll(node, target, x, y) {
    return this.#exports.setScroll(node >>> 0, target >>> 0, x, y) !== 0;
  }

  focus(node, target) {
    return this.#exports.focus(node >>> 0, target >>> 0) !== 0;
  }

  blur() {
    this.#exports.blur();
  }

  createImageFromGuest(guestMemory, guestRealloc, bytesPtr, bytesLen, retptr) {
    const copied = copyBytesTo(
      guestMemory,
      bytesPtr,
      bytesLen,
      this.#memory,
      this.#realloc,
    );
    const pRet = this.#exports.createImage_export_sync$componentLift(
      copied.ptr,
      copied.len,
    );
    const pView = new DataView(this.#memory.buffer);
    const tag = pView.getUint8(pRet);
    if (tag === 0) {
      const id = pView.getUint32(pRet + 4, true);
      this.#postReturn(pRet);
      const gView = new DataView(guestMemory.buffer);
      gView.setUint8(retptr, 0);
      gView.setUint32(retptr + 4, id, true);
    } else {
      const errPtr = pView.getUint32(pRet + 4, true);
      const errLen = pView.getUint32(pRet + 8, true);
      const errSlice =
        errLen > 0
          ? new Uint8Array(this.#memory.buffer, errPtr, errLen).slice()
          : new Uint8Array(0);
      this.#postReturn(pRet);
      const gErrPtr =
        errSlice.length > 0 ? guestRealloc(0, 0, 1, errSlice.length) >>> 0 : 0;
      if (errSlice.length > 0) {
        new Uint8Array(guestMemory.buffer, gErrPtr, errSlice.length).set(
          errSlice,
        );
      }
      const gView = new DataView(guestMemory.buffer);
      gView.setUint8(retptr, 1);
      gView.setUint32(retptr + 4, gErrPtr, true);
      gView.setUint32(retptr + 8, errSlice.length, true);
    }
  }

  dropImage(id) {
    this.#exports.dropImage(id >>> 0);
  }

  imageSize(id) {
    const retptr = this.#exports.imageSize_export_sync$componentLift(id >>> 0);
    const view = new DataView(this.#memory.buffer);
    const has = view.getUint8(retptr) !== 0;
    const sz = has
      ? {
          width: view.getFloat32(retptr + 4, true),
          height: view.getFloat32(retptr + 8, true),
        }
      : null;
    this.#postReturn(retptr);
    return sz;
  }

  showOverlayFromGuest(guestMemory, argsPtr) {
    const {node, ptr} = transcodeShowOverlayArgs(
      guestMemory,
      argsPtr,
      this.#memory,
      this.#realloc,
    );
    const ok = this.#exports.showOverlay_export_sync$componentLift(ptr) !== 0;
    return {node, ok};
  }

  hideOverlay(node) {
    return this.#exports.hideOverlay(node >>> 0) !== 0;
  }

  takeOverlayDismissals() {
    const retptr =
      this.#exports.takeOverlayDismissals_export_sync$componentLift();
    const dismissals = readOverlayDismissalsFromPlatform(this.#memory, retptr);
    this.#postReturn(retptr);
    return dismissals;
  }

  setTextSpansFromGuest(guestMemory, node, target, spansPtr, spansLen) {
    const spans = copyTextSpansTo(
      guestMemory,
      spansPtr,
      spansLen,
      this.#memory,
      this.#realloc,
    );
    return (
      this.#exports.setTextSpans_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        spans.ptr,
        spans.len,
      ) !== 0
    );
  }

  setTextDecorationsFromGuest(guestMemory, node, target, decosPtr, decosLen) {
    const decos = copyRangeDecorationsTo(
      guestMemory,
      decosPtr,
      decosLen,
      this.#memory,
      this.#realloc,
    );
    return (
      this.#exports.setTextDecorations_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        decos.ptr,
        decos.len,
      ) !== 0
    );
  }

  setTextCaretsFromGuest(guestMemory, node, target, caretsPtr, caretsLen) {
    const carets = copyTextCaretsTo(
      guestMemory,
      caretsPtr,
      caretsLen,
      this.#memory,
      this.#realloc,
    );
    return (
      this.#exports.setTextCarets_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        carets.ptr,
        carets.len,
      ) !== 0
    );
  }

  textIndexAt(node, target, x, y) {
    return this.#exports.textIndexAt(node >>> 0, target >>> 0, x, y) >>> 0;
  }

  textCaretRect(node, target, offset) {
    const retptr = this.#exports.textCaretRect_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
      offset >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const has = view.getUint8(retptr) !== 0;
    const rect = has
      ? {
          x: view.getFloat32(retptr + 4, true),
          y: view.getFloat32(retptr + 8, true),
          width: view.getFloat32(retptr + 12, true),
          height: view.getFloat32(retptr + 16, true),
        }
      : null;
    this.#postReturn(retptr);
    return rect;
  }

  textRangeRects(node, target, start, end) {
    const retptr = this.#exports.textRangeRects_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
      start >>> 0,
      end >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const ptr = view.getUint32(retptr, true);
    const len = view.getUint32(retptr + 4, true);
    const rects = new Array(len);
    for (let i = 0; i < len; i++) {
      const o = ptr + i * 16;
      rects[i] = {
        x: view.getFloat32(o, true),
        y: view.getFloat32(o + 4, true),
        width: view.getFloat32(o + 8, true),
        height: view.getFloat32(o + 12, true),
      };
    }
    this.#postReturn(retptr);
    return rects;
  }

  textMoveLine(node, target, offset, delta, hasPref, prefX) {
    return (
      this.#exports.textMoveLine_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        offset >>> 0,
        delta | 0,
        hasPref ? 1 : 0,
        prefX,
      ) >>> 0
    );
  }

  textWordBounds(node, target, offset) {
    const retptr = this.#exports.textWordBounds_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
      offset >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const range = {
      start: view.getUint32(retptr, true),
      end: view.getUint32(retptr + 4, true),
    };
    this.#postReturn(retptr);
    return range;
  }

  setMarkFromGuest(guestMemory, node, target, markPtr, markLen) {
    let p = 0;
    const len = markLen >>> 0;
    if (len > 0) {
      p = this.#realloc(0, 0, 1, len) >>> 0;
      new Uint8Array(this.#memory.buffer, p, len).set(
        new Uint8Array(guestMemory.buffer, markPtr >>> 0, len),
      );
    }
    return (
      this.#exports.setMark$componentExport(
        node >>> 0,
        target >>> 0,
        p,
        len,
      ) !== 0
    );
  }

  resolveLogicalToGuest(guestMemory, node, target, retptr) {
    const pRet = this.#exports.resolveLogical_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
    );
    const srcView = new DataView(this.#memory.buffer);
    const has = srcView.getUint8(pRet) !== 0;
    const id = has ? srcView.getUint32(pRet + 4, true) : 0;
    this.#postReturn(pRet);
    const dstView = new DataView(guestMemory.buffer);
    if (has) {
      dstView.setUint8(retptr, 1);
      dstView.setUint32(retptr + 4, id >>> 0, true);
    } else {
      dstView.setUint8(retptr, 0);
      dstView.setUint32(retptr + 4, 0, true);
    }
  }

  logicalChildrenToGuest(guestMemory, guestRealloc, id, retptr) {
    const pRet = this.#exports.logicalChildren_export_sync$componentLift(
      id >>> 0,
    );
    const items = snapshotNodeSummaries(this.#memory, pRet);
    this.#postReturn(pRet);
    writeNodeSummariesToGuest(guestMemory, guestRealloc, items, retptr);
  }

  findLogicalNodesFromGuest(
    guestMemory,
    guestRealloc,
    root,
    hasMark,
    markPtr,
    markLen,
    retptr,
  ) {
    let p = 0;
    const len = markLen >>> 0;
    if (hasMark && len > 0) {
      p = this.#realloc(0, 0, 1, len) >>> 0;
      new Uint8Array(this.#memory.buffer, p, len).set(
        new Uint8Array(guestMemory.buffer, markPtr >>> 0, len),
      );
    }
    const pRet = this.#exports.findLogicalNodes_export_sync$componentLift(
      root >>> 0,
      hasMark ? 1 : 0,
      p,
      len,
    );
    const items = snapshotNodeSummaries(this.#memory, pRet);
    this.#postReturn(pRet);
    writeNodeSummariesToGuest(guestMemory, guestRealloc, items, retptr);
  }

  logicalNodeMetricsToGuest(guestMemory, id, hasRel, rel, retptr) {
    const pRet = this.#exports.logicalNodeMetrics_export_sync$componentLift(
      id >>> 0,
      hasRel ? 1 : 0,
      rel >>> 0,
    );
    new Uint8Array(guestMemory.buffer, retptr >>> 0, 112).set(
      new Uint8Array(this.#memory.buffer, pRet >>> 0, 112),
    );
    this.#postReturn(pRet);
  }

  logicalTextMetricsToGuest(guestMemory, id, retptr) {
    const pRet = this.#exports.logicalTextMetrics_export_sync$componentLift(
      id >>> 0,
    );
    new Uint8Array(guestMemory.buffer, retptr >>> 0, 44).set(
      new Uint8Array(this.#memory.buffer, pRet >>> 0, 44),
    );
    this.#postReturn(pRet);
  }

  // --------------------------------------------------------------------------
  // Style engine operations (`zenafx:host/style@0.1.0`)
  // --------------------------------------------------------------------------

  defineProperty(kind, inherits) {
    return (
      this.#exports.defineProperty_export_sync$componentLift(
        kind >>> 0,
        inherits ? 1 : 0,
      ) >>> 0
    );
  }

  defineAttribute(kind) {
    return (
      this.#exports.defineAttribute_export_sync$componentLift(kind >>> 0) >>> 0
    );
  }

  defineStylesheetFromGuest(
    guestMemory,
    id,
    condsPtr,
    condsLen,
    rulesPtr,
    rulesLen,
  ) {
    const conds = copyConditionsTo(
      guestMemory,
      condsPtr,
      condsLen,
      this.#memory,
      this.#realloc,
    );
    const rules = copyRulesTo(
      guestMemory,
      rulesPtr,
      rulesLen,
      this.#memory,
      this.#realloc,
    );
    this.#exports.defineStylesheet_export_sync$componentLift(
      id >>> 0,
      conds.ptr,
      conds.len,
      rules.ptr,
      rules.len,
    );
  }

  attachStylesheet(node, target, sheet, reach) {
    return (
      this.#exports.attachStylesheet_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        sheet >>> 0,
        reach >>> 0,
      ) !== 0
    );
  }

  detachStylesheet(node, target, sheet) {
    return (
      this.#exports.detachStylesheet(node >>> 0, target >>> 0, sheet >>> 0) !==
      0
    );
  }

  setFlag(node, target, key, value) {
    return (
      this.#exports.setFlag(
        node >>> 0,
        target >>> 0,
        key >>> 0,
        value ? 1 : 0,
      ) !== 0
    );
  }

  setState(node, target, state, value) {
    return (
      this.#exports.setState_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        state >>> 0,
        value ? 1 : 0,
      ) !== 0
    );
  }

  setForcedStates(
    node,
    target,
    hasHovered,
    hovered,
    hasPressed,
    pressed,
    hasFocused,
    focused,
    subtree,
  ) {
    return (
      this.#exports.setForcedStates_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        hasHovered ? 1 : 0,
        hovered ? 1 : 0,
        hasPressed ? 1 : 0,
        pressed ? 1 : 0,
        hasFocused ? 1 : 0,
        focused ? 1 : 0,
        subtree ? 1 : 0,
      ) !== 0
    );
  }

  setNumber(node, target, key, hasVal, val) {
    return (
      this.#exports.setNumber_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        key >>> 0,
        hasVal ? 1 : 0,
        val,
      ) !== 0
    );
  }

  setDeclarationsFromGuest(guestMemory, node, target, declsPtr, declsLen) {
    const decls = copyDeclarationsTo(
      guestMemory,
      declsPtr,
      declsLen,
      this.#memory,
      this.#realloc,
    );
    return (
      this.#exports.setDeclarations_export_sync$componentLift(
        node >>> 0,
        target >>> 0,
        decls.ptr,
        decls.len,
      ) !== 0
    );
  }

  setScopeOwner(node, owner) {
    return this.#exports.setScopeOwner(node >>> 0, owner >>> 0) !== 0;
  }

  resolvedPropertyToGuest(
    guestMemory,
    guestRealloc,
    node,
    target,
    keyTag,
    keyVal,
    retptr,
  ) {
    const pRet = this.#exports.resolvedProperty_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
      keyTag >>> 0,
      keyVal >>> 0,
    );
    const snap = snapshotOptStyleValue(this.#memory, pRet);
    this.#postReturn(pRet);
    writeSnapshottedOptStyleValue(guestMemory, guestRealloc, retptr, snap);
  }

  watchConditionFromGuest(
    guestMemory,
    node,
    target,
    watcherId,
    condsPtr,
    condsLen,
    root,
  ) {
    const conds = copyConditionsTo(
      guestMemory,
      condsPtr,
      condsLen,
      this.#memory,
      this.#realloc,
    );
    const retptr = this.#exports.watchCondition_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
      watcherId >>> 0,
      conds.ptr,
      conds.len,
      root >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const has = view.getUint8(retptr) !== 0;
    const holds = has ? view.getUint8(retptr + 1) !== 0 : null;
    this.#postReturn(retptr);
    return holds;
  }

  watchProperty(node, target, watcherId, keyTag, keyVal) {
    const retptr = this.#exports.watchProperty_export_sync$componentLift(
      node >>> 0,
      target >>> 0,
      watcherId >>> 0,
      keyTag >>> 0,
      keyVal >>> 0,
    );
    const snap = snapshotOptStyleValue(this.#memory, retptr);
    this.#postReturn(retptr);
    return snap;
  }

  unwatch(watcherId) {
    this.#exports.unwatch(watcherId >>> 0);
  }

  takeEndedListeners() {
    const retptr = this.#exports.takeEndedListeners_export_sync$componentLift();
    const list = readU32ListFromPlatform(this.#memory, retptr);
    this.#postReturn(retptr);
    return list;
  }

  takeWatcherUpdates() {
    const retptr = this.#exports.takeWatcherUpdates_export_sync$componentLift();
    const updates = readWatcherUpdatesFromPlatform(this.#memory, retptr);
    this.#postReturn(retptr);
    return updates;
  }

  // --------------------------------------------------------------------------
  // Frame & input orchestration (matching Rust `PlatformRuntime`)
  // --------------------------------------------------------------------------

  onCoreEvents(events) {
    if (events.length === 0) return false;
    const {ptr, len} = writeCoreEventsToPlatform(
      this.#memory,
      this.#realloc,
      events,
    );
    return this.#exports.onCoreEvents_export_sync$componentLift(ptr, len) !== 0;
  }

  routePointer(
    kind,
    target,
    x,
    y,
    button,
    modifiers = {shift: false, control: false, alt: false, meta: false},
    clickCount = 0,
    captured = false,
  ) {
    const retptr = this.#exports.routePointer_export_sync$componentLift(
      kind >>> 0,
      target !== null ? 1 : 0,
      target ?? 0,
      x,
      y,
      button >>> 0,
      modifiers.shift ? 1 : 0,
      modifiers.control ? 1 : 0,
      modifiers.alt ? 1 : 0,
      modifiers.meta ? 1 : 0,
      clickCount >>> 0,
      captured ? 1 : 0,
    );
    const deliveries = readDeliveriesFromPlatform(this.#memory, retptr);
    this.#postReturn(retptr);
    return deliveries;
  }

  routeKey(focused) {
    const retptr = this.#exports.routeKey_export_sync$componentLift(
      focused !== null ? 1 : 0,
      focused ?? 0,
    );
    const listeners = readU32ListFromPlatform(this.#memory, retptr);
    this.#postReturn(retptr);
    return listeners;
  }

  captureTarget(listenerId) {
    const retptr = this.#exports.captureTarget_export_sync$componentLift(
      listenerId >>> 0,
    );
    const view = new DataView(this.#memory.buffer);
    const has = view.getUint8(retptr) !== 0;
    const rid = has ? view.getUint32(retptr + 4, true) : null;
    this.#postReturn(retptr);
    return rid;
  }

  drawWithOwed(width, height, bg) {
    let result = this.#engine.drawFrame(width, height, bg);
    const drawHover = result.drawHover;
    const pos = result.pointerPos;
    if (result.events.length > 0 && this.onCoreEvents(result.events)) {
      result = this.#engine.drawFrame(width, height, bg);
    }
    const owed =
      drawHover !== null
        ? this.routePointer(
            3 /* Enter */,
            drawHover.target,
            pos.x,
            pos.y,
            0,
            {shift: false, control: false, alt: false, meta: false},
            0,
            false,
          )
        : [];
    return {result, owed};
  }

  setModifiers(modifiers) {
    this.#engine.coreSetModifiers(modifiers);
  }

  setEnv(env) {
    const {events, dirty} = this.#engine.coreSetEnv(env);
    const restyled = this.onCoreEvents(events);
    return restyled || dirty;
  }

  pointer(input, nowMs = performance.now()) {
    if (input.modifiers) {
      this.#engine.coreSetModifiers(input.modifiers);
    }
    const {wasCaptured, needsRedraw, target, clickCount, modifiers, events} =
      this.#engine.corePointer(input, nowMs);
    const restyled = this.onCoreEvents(events);
    if (input.type === 'wheel') {
      return {deliveries: [], dirty: needsRedraw || restyled};
    }
    let kind;
    let x = 0;
    let y = 0;
    let button = 0;
    if (input.type === 'moved') {
      kind = 2; // Move
      x = input.x;
      y = input.y;
    } else if (input.type === 'button') {
      kind = input.down ? 0 /* Down */ : 1; /* Up */
      x = input.x;
      y = input.y;
      button = input.button;
    } else if (input.type === 'cancel') {
      kind = 5; // Cancel
    } else {
      kind = 4; // Leave
    }
    const deliveries = this.routePointer(
      kind,
      target,
      x,
      y,
      button,
      modifiers,
      clickCount,
      wasCaptured,
    );
    return {deliveries, dirty: needsRedraw || restyled};
  }

  captureListener(listenerId) {
    const target = this.captureTarget(listenerId);
    const {events, dirty} = this.#engine.coreCapturePointer(target);
    const restyled = this.onCoreEvents(events);
    return restyled || dirty || this.#engine.isDirty();
  }

  noticeAndRouteKey(event) {
    const {
      defaultAction,
      focused,
      dirty: keyDirty,
      events,
    } = this.#engine.coreNoticeKey(event);
    const restyled = this.onCoreEvents(events);
    const listeners = this.routeKey(focused);
    let dirty = restyled || keyDirty || this.#engine.isDirty();
    if (listeners.length === 0 && defaultAction !== 0) {
      dirty = this.actOnKeyDefault(defaultAction) || dirty;
    }
    return {defaultAction, dirty, listeners};
  }

  actOnKeyDefault(action) {
    if (action === 1 || action === 2) {
      const {events, dirty} = this.#engine.coreMoveFocus(action === 2);
      const restyled = this.onCoreEvents(events);
      return restyled || dirty || this.#engine.isDirty();
    }
    if (action === 3) {
      return this.#engine.coreSelectAllText();
    }
    return false;
  }
}
