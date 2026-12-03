/**
 * Web ARIA mirror DOM bridge for ZenaFX.
 *
 * Projects a lightweight hidden ARIA DOM synchronized from `RenderEngine`
 * semantic snapshots (`engine.inspectA11y()`) so browser screen readers and
 * keyboard users can inspect and activate widgets rendered on `<canvas>`, and
 * forwards DOM `click`, `focus`, and `input` actions back to
 * `ZenaFxComponentRunner`.
 */

let nextBridgeId = 1;

const INTERACTIVE_ROLES = new Set([
  'button',
  'link',
  'checkbox',
  'radio',
  'switch',
  'slider',
  'textbox',
  'searchbox',
  'spinbutton',
  'combobox',
  'listbox',
  'option',
  'menuitem',
  'menuitemcheckbox',
  'menuitemradio',
  'tab',
  'treeitem',
]);

const setOrRemoveAttr = (el, name, value) => {
  if (value === null || value === undefined || value === '') {
    el.removeAttribute?.(name);
  } else {
    el.setAttribute?.(name, String(value));
  }
};

const tagSpecForNode = (node) => {
  switch (node.role) {
    case 'button':
      return {tag: 'button', type: 'button', implicitRole: 'button'};
    case 'link':
      return {tag: 'a', type: null, implicitRole: 'link'};
    case 'textbox':
      return {tag: 'input', type: 'text', implicitRole: 'textbox'};
    case 'searchbox':
      return {tag: 'input', type: 'search', implicitRole: 'searchbox'};
    case 'checkbox':
      return {tag: 'input', type: 'checkbox', implicitRole: 'checkbox'};
    case 'radio':
      return {tag: 'input', type: 'radio', implicitRole: 'radio'};
    case 'slider':
      return {tag: 'input', type: 'range', implicitRole: 'slider'};
    case 'heading': {
      const lvl =
        typeof node.level === 'number' && node.level >= 1 && node.level <= 6
          ? node.level
          : 2;
      return {tag: `h${lvl}`, type: null, implicitRole: 'heading'};
    }
    case 'list':
      return {tag: 'ul', type: null, implicitRole: 'list'};
    case 'listitem':
      return {tag: 'li', type: null, implicitRole: 'listitem'};
    default:
      if (node.editable) {
        return {tag: 'input', type: 'text', implicitRole: 'textbox'};
      }
      if (node.kind === 'text' && !node.role) {
        return {tag: 'span', type: null, implicitRole: null};
      }
      return {tag: 'div', type: null, implicitRole: null};
  }
};

const isProjectedNode = (node, referencedIds) => {
  if (referencedIds.has(node.id)) return true;
  if (node.focusable || node.editable) return true;
  if (node.live && node.live !== 'off') return true;
  if (Array.isArray(node.states) && node.states.length > 0) return true;
  if (node.name !== null && node.name !== undefined && node.name !== '') {
    return true;
  }
  if (
    node.description !== null &&
    node.description !== undefined &&
    node.description !== ''
  ) {
    return true;
  }
  if (
    (node.valueText !== null && node.valueText !== undefined) ||
    (node.valueNow !== null && node.valueNow !== undefined)
  ) {
    return true;
  }
  if (node.role && node.role !== 'none' && node.role !== 'generic') {
    return true;
  }
  if (node.text !== null && node.text !== undefined && node.text !== '') {
    return true;
  }
  return false;
};

const reconcileChildren = (parentEl, desiredChildren) => {
  if (!parentEl) return;
  const current = parentEl.childNodes ? [...parentEl.childNodes] : [];
  let matches = current.length === desiredChildren.length;
  if (matches) {
    for (let i = 0; i < desiredChildren.length; i++) {
      if (current[i] !== desiredChildren[i]) {
        matches = false;
        break;
      }
    }
  }
  if (matches) return;

  const desiredSet = new Set(desiredChildren);
  for (const existing of current) {
    if (!desiredSet.has(existing)) {
      existing.remove?.();
      if (existing.parentNode === parentEl) {
        parentEl.removeChild?.(existing);
      }
    }
  }

  for (let i = 0; i < desiredChildren.length; i++) {
    const target = desiredChildren[i];
    const atIndex = parentEl.childNodes?.[i] ?? null;
    if (atIndex !== target) {
      if (typeof parentEl.insertBefore === 'function') {
        parentEl.insertBefore(target, atIndex);
      } else {
        parentEl.appendChild?.(target);
      }
    }
  }
};

/**
 * Synchronizes a hidden ARIA mirror DOM subtree from ZenaFX semantic trees
 * and forwards assistive-technology DOM events back to host callbacks.
 */
export class ZenaFxAriaBridge {
  #document;
  #root;
  #ownsRoot = false;
  #prefix;
  #onClick;
  #onFocus;
  #onSetValue;
  #onScrollIntoView;

  /** @type {Map<number, {el: any, tag: string, type: string | null, abort: AbortController}>} */
  #entries = new Map();
  #focusedNodeId = null;
  #syncingFocus = false;
  #disposed = false;

  /**
   * @param {{
   *   document?: any,
   *   root?: any,
   *   prefix?: string,
   *   onClick?: (nodeId: number) => void,
   *   onFocus?: (nodeId: number) => void,
   *   onSetValue?: (nodeId: number, value: string) => void,
   *   onScrollIntoView?: (nodeId: number) => void,
   * }} [options]
   */
  constructor(options = {}) {
    this.#document = options.document ?? globalThis.document ?? null;
    this.#prefix = options.prefix ?? `zfx-a11y-${nextBridgeId++}`;
    this.#onClick = options.onClick ?? (() => {});
    this.#onFocus = options.onFocus ?? (() => {});
    this.#onSetValue = options.onSetValue ?? (() => {});
    this.#onScrollIntoView = options.onScrollIntoView ?? (() => {});

    if (options.root) {
      this.#root = options.root;
    } else if (this.#document?.createElement) {
      const el = this.#document.createElement('div');
      el.className = 'zenafx-aria-mirror';
      if (el.style) {
        el.style.position = 'absolute';
        el.style.left = '0';
        el.style.top = '0';
        el.style.width = '1px';
        el.style.height = '1px';
        el.style.overflow = 'hidden';
        el.style.clipPath = 'inset(50%)';
        el.style.whiteSpace = 'nowrap';
        el.style.border = '0';
        el.style.padding = '0';
        el.style.margin = '-1px';
      }
      this.#root = el;
      this.#ownsRoot = true;
    } else {
      this.#root = null;
    }
  }

  get root() {
    return this.#root;
  }

  get nodeCount() {
    return this.#entries.size;
  }

  get focusedNodeId() {
    return this.#focusedNodeId;
  }

  elementFor(nodeId) {
    return this.#entries.get(nodeId)?.el ?? null;
  }

  domIdFor(nodeId) {
    return `${this.#prefix}-${nodeId}`;
  }

  /**
   * Attach the mirror container next to `canvas` when the bridge created it.
   * @param {any} canvas
   */
  attachAfter(canvas) {
    if (!this.#ownsRoot || !this.#root || !canvas?.parentNode) return;
    if (this.#root.parentNode === canvas.parentNode) return;
    if (typeof canvas.parentNode.insertBefore === 'function') {
      canvas.parentNode.insertBefore(this.#root, canvas.nextSibling ?? null);
    } else {
      canvas.parentNode.appendChild?.(this.#root);
    }
  }

  /**
   * Synchronize the mirror DOM against an `inspectA11y()` snapshot.
   * @param {{focused: number | null, nodes: Array<any>}} snapshot
   * @param {number} [scale]
   */
  sync(snapshot, scale = 1) {
    if (this.#disposed || !this.#root || !this.#document?.createElement) {
      return;
    }
    const rawNodes = Array.isArray(snapshot?.nodes) ? snapshot.nodes : [];
    const nodeMap = new Map();
    for (const n of rawNodes) {
      if (!nodeMap.has(n.id)) {
        nodeMap.set(n.id, n);
      }
    }

    const referencedIds = new Set();
    for (const n of nodeMap.values()) {
      for (const rel of [n.labelledBy, n.describedBy, n.controls]) {
        if (Array.isArray(rel)) {
          for (const id of rel) referencedIds.add(id);
        }
      }
      if (n.activeDescendant !== null && n.activeDescendant !== undefined) {
        referencedIds.add(n.activeDescendant);
      }
    }

    const keptIds = new Set();
    for (const n of nodeMap.values()) {
      if (isProjectedNode(n, referencedIds)) {
        keptIds.add(n.id);
      }
    }

    // Walk from top-level roots and collect projected children per kept node,
    // flattening skipped wrapper containers.
    const visited = new Set();
    /** @type {Map<number, number[]>} */
    const projectedChildren = new Map();
    /** @type {number[]} */
    const rootChildIds = [];

    const visit = (id, nearestKeptParent) => {
      if (visited.has(id)) return;
      const node = nodeMap.get(id);
      if (!node) return;
      visited.add(id);

      const isKept = keptIds.has(id);
      let nextParent = nearestKeptParent;
      if (isKept) {
        projectedChildren.set(id, []);
        if (nearestKeptParent === null) {
          rootChildIds.push(id);
        } else {
          projectedChildren.get(nearestKeptParent).push(id);
        }
        nextParent = id;
      }

      if (Array.isArray(node.children)) {
        for (const cid of node.children) {
          visit(cid, nextParent);
        }
      }
    };

    for (const n of rawNodes) {
      const hasLiveParent = n.parent !== null && nodeMap.has(n.parent);
      if (!hasLiveParent) {
        visit(n.id, null);
      }
    }

    // Remove DOM nodes that are no longer projected.
    for (const [id, entry] of [...this.#entries.entries()]) {
      if (!keptIds.has(id)) {
        entry.abort.abort();
        entry.el.remove?.();
        if (entry.el.parentNode) {
          entry.el.parentNode.removeChild?.(entry.el);
        }
        this.#entries.delete(id);
      }
    }

    const invScale = scale > 0 ? 1 / scale : 1;

    // Create/update elements for all projected nodes.
    for (const id of projectedChildren.keys()) {
      const node = nodeMap.get(id);
      const spec = tagSpecForNode(node);
      const childIds = projectedChildren.get(id) ?? [];
      const el = this.#ensureElement(id, spec);
      this.#updateElement(el, spec, node, childIds, nodeMap, keptIds, invScale);
    }

    // Reconcile DOM hierarchy bottom-up / parent-wise.
    for (const [parentId, childIds] of projectedChildren.entries()) {
      const parentEl = this.#entries.get(parentId)?.el;
      if (!parentEl) continue;
      const childEls = childIds
        .map((cid) => this.#entries.get(cid)?.el)
        .filter(Boolean);
      reconcileChildren(parentEl, childEls);
    }
    const topEls = rootChildIds
      .map((cid) => this.#entries.get(cid)?.el)
      .filter(Boolean);
    reconcileChildren(this.#root, topEls);

    // Sync focused state marker and activeElement when focus lives in mirror.
    const nextFocused =
      snapshot?.focused !== null &&
      snapshot?.focused !== undefined &&
      keptIds.has(snapshot.focused)
        ? snapshot.focused
        : null;
    if (this.#focusedNodeId !== nextFocused) {
      if (this.#focusedNodeId !== null) {
        const prevEl = this.#entries.get(this.#focusedNodeId)?.el;
        prevEl?.removeAttribute?.('data-zenafx-focused');
      }
      this.#focusedNodeId = nextFocused;
    }
    if (nextFocused !== null) {
      const nextEl = this.#entries.get(nextFocused)?.el;
      nextEl?.setAttribute?.('data-zenafx-focused', 'true');
      const active = this.#document.activeElement;
      const focusInsideMirror =
        active && (active === this.#root || this.#root.contains?.(active));
      if (focusInsideMirror && active !== nextEl && nextEl?.focus) {
        this.#syncingFocus = true;
        try {
          nextEl.focus({preventScroll: true});
        } finally {
          this.#syncingFocus = false;
        }
      }
    }
  }

  #ensureElement(nodeId, spec) {
    const existing = this.#entries.get(nodeId);
    if (existing && existing.tag === spec.tag && existing.type === spec.type) {
      return existing.el;
    }
    if (existing) {
      existing.abort.abort();
      existing.el.remove?.();
      if (existing.el.parentNode) {
        existing.el.parentNode.removeChild?.(existing.el);
      }
      this.#entries.delete(nodeId);
    }

    const el = this.#document.createElement(spec.tag);
    if (spec.type !== null) {
      el.type = spec.type;
      el.setAttribute?.('type', spec.type);
    }
    if (spec.tag === 'a') {
      el.setAttribute?.('href', '#');
    }

    const abort = new AbortController();
    const {signal} = abort;
    el.addEventListener?.(
      'click',
      (e) => {
        if (e?.target && e.target !== el) return;
        e?.stopPropagation?.();
        if (spec.tag === 'a') {
          e?.preventDefault?.();
        }
        this.#onClick(nodeId);
      },
      {signal},
    );
    el.addEventListener?.(
      'focus',
      () => {
        if (this.#syncingFocus) return;
        this.#onFocus(nodeId);
      },
      {signal},
    );
    if (spec.tag === 'input') {
      el.addEventListener?.(
        'input',
        (e) => {
          e?.stopPropagation?.();
          if (spec.type === 'checkbox' || spec.type === 'radio') {
            this.#onClick(nodeId);
          } else {
            this.#onSetValue(nodeId, String(el.value ?? ''));
          }
        },
        {signal},
      );
    }

    this.#entries.set(nodeId, {el, tag: spec.tag, type: spec.type, abort});
    return el;
  }

  #updateElement(el, spec, node, childIds, nodeMap, keptIds, invScale) {
    el.id = this.domIdFor(node.id);
    el.setAttribute?.('data-zenafx-id', String(node.id));

    const effectiveRole = node.role ?? (node.editable ? 'textbox' : null);
    if (effectiveRole && effectiveRole !== spec.implicitRole) {
      setOrRemoveAttr(el, 'role', effectiveRole);
    } else if (effectiveRole === null && spec.implicitRole === null) {
      el.removeAttribute?.('role');
    } else {
      el.removeAttribute?.('role');
    }

    const states = new Set(Array.isArray(node.states) ? node.states : []);
    const disabled = states.has('disabled');

    setOrRemoveAttr(el, 'aria-label', node.name);
    setOrRemoveAttr(el, 'aria-description', node.description);
    setOrRemoveAttr(
      el,
      'aria-level',
      node.level !== null &&
        node.level !== undefined &&
        spec.implicitRole !== 'heading'
        ? node.level
        : null,
    );
    setOrRemoveAttr(
      el,
      'aria-live',
      node.live && node.live !== 'off' ? node.live : null,
    );
    setOrRemoveAttr(el, 'aria-valuenow', node.valueNow);
    setOrRemoveAttr(el, 'aria-valuemin', node.valueMin);
    setOrRemoveAttr(el, 'aria-valuemax', node.valueMax);
    setOrRemoveAttr(el, 'aria-valuetext', node.valueText);

    if (states.has('mixed')) {
      setOrRemoveAttr(el, 'aria-checked', 'mixed');
      if (spec.tag === 'input') {
        el.indeterminate = true;
        el.checked = false;
      }
    } else if (states.has('checked')) {
      setOrRemoveAttr(el, 'aria-checked', 'true');
      if (spec.tag === 'input') {
        el.indeterminate = false;
        el.checked = true;
      }
    } else if (
      node.role === 'checkbox' ||
      node.role === 'switch' ||
      node.role === 'radio' ||
      node.role === 'menuitemcheckbox' ||
      node.role === 'menuitemradio'
    ) {
      setOrRemoveAttr(el, 'aria-checked', 'false');
      if (spec.tag === 'input') {
        el.indeterminate = false;
        el.checked = false;
      }
    } else {
      el.removeAttribute?.('aria-checked');
    }

    setOrRemoveAttr(
      el,
      'aria-selected',
      states.has('selected') ? 'true' : null,
    );
    setOrRemoveAttr(
      el,
      'aria-expanded',
      states.has('expanded') ? 'true' : null,
    );
    setOrRemoveAttr(el, 'aria-disabled', disabled ? 'true' : null);
    setOrRemoveAttr(el, 'aria-invalid', states.has('invalid') ? 'true' : null);
    setOrRemoveAttr(
      el,
      'aria-readonly',
      states.has('readonly') ? 'true' : null,
    );
    setOrRemoveAttr(el, 'aria-modal', states.has('modal') ? 'true' : null);
    setOrRemoveAttr(el, 'aria-busy', states.has('busy') ? 'true' : null);

    if (spec.tag === 'button' || spec.tag === 'input') {
      el.disabled = disabled;
    }
    if (spec.tag === 'input') {
      el.readOnly = states.has('readonly');
    }

    const joinIds = (ids) => {
      if (!Array.isArray(ids) || ids.length === 0) return null;
      const live = ids
        .filter((id) => keptIds.has(id))
        .map((id) => this.domIdFor(id));
      return live.length > 0 ? live.join(' ') : null;
    };
    setOrRemoveAttr(el, 'aria-labelledby', joinIds(node.labelledBy));
    setOrRemoveAttr(el, 'aria-describedby', joinIds(node.describedBy));
    setOrRemoveAttr(el, 'aria-controls', joinIds(node.controls));
    setOrRemoveAttr(
      el,
      'aria-activedescendant',
      node.activeDescendant !== null &&
        node.activeDescendant !== undefined &&
        keptIds.has(node.activeDescendant)
        ? this.domIdFor(node.activeDescendant)
        : null,
    );

    const isInteractive =
      node.focusable ||
      (node.role !== null && INTERACTIVE_ROLES.has(node.role));
    if (disabled) {
      el.tabIndex = -1;
      el.removeAttribute?.('tabindex');
    } else if (isInteractive) {
      el.tabIndex = 0;
    } else {
      el.removeAttribute?.('tabindex');
    }

    if (spec.tag === 'input') {
      if (spec.type === 'range') {
        if (node.valueMin !== null && node.valueMin !== undefined) {
          el.min = String(node.valueMin);
        }
        if (node.valueMax !== null && node.valueMax !== undefined) {
          el.max = String(node.valueMax);
        }
        if (node.valueNow !== null && node.valueNow !== undefined) {
          el.value = String(node.valueNow);
        }
      } else if (spec.type === 'text' || spec.type === 'search') {
        let val = node.valueText ?? node.text ?? null;
        if (val === null && Array.isArray(node.children)) {
          for (const cid of node.children) {
            const child = nodeMap.get(cid);
            if (
              child?.editable &&
              child.text !== null &&
              child.text !== undefined
            ) {
              val = child.text;
              break;
            }
          }
        }
        if (val !== null && el.value !== val) {
          el.value = val;
        }
      }
    } else if (childIds.length === 0) {
      const text = node.text ?? (node.role === 'label' ? node.valueText : null);
      if (text !== null && text !== undefined) {
        if (el.textContent !== text) {
          el.textContent = text;
        }
      } else if (el.textContent) {
        el.textContent = '';
      }
    }

    if (el.style && node.bounds) {
      el.style.position = 'absolute';
      el.style.left = `${(node.bounds.x * invScale).toFixed(1)}px`;
      el.style.top = `${(node.bounds.y * invScale).toFixed(1)}px`;
      el.style.width = `${Math.max(1, node.bounds.w * invScale).toFixed(1)}px`;
      el.style.height = `${Math.max(1, node.bounds.h * invScale).toFixed(1)}px`;
    }
  }

  /**
   * Request that the host scroll `nodeId` into view.
   * @param {number} nodeId
   */
  scrollIntoView(nodeId) {
    this.#onScrollIntoView(nodeId);
  }

  dispose() {
    if (this.#disposed) return;
    this.#disposed = true;
    for (const entry of this.#entries.values()) {
      entry.abort.abort();
      entry.el.remove?.();
      if (entry.el.parentNode) {
        entry.el.parentNode.removeChild?.(entry.el);
      }
    }
    this.#entries.clear();
    if (this.#ownsRoot && this.#root) {
      this.#root.remove?.();
      if (this.#root.parentNode) {
        this.#root.parentNode.removeChild?.(this.#root);
      }
    }
    this.#focusedNodeId = null;
  }
}
