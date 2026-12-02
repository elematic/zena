import {hoverTooltip, EditorView} from '@codemirror/view';
import {customElement} from 'lit/decorators.js';
import {CodeMirrorExtensionElement} from 'codemirror-elements/lib/cm-extension-element.js';
import {zena} from './zena-language.js';

export {zenaLanguage, zena, type ZenaState} from './zena-language.js';

/**
 * `<cm-lang-zena>` custom element for CodeMirror.
 * When placed inside `<cm-editor>`, it declaratively provides Zena syntax highlighting.
 */
@customElement('cm-lang-zena')
export class CodeMirrorLangZena extends CodeMirrorExtensionElement {
  constructor() {
    super();
    this.setExtensions([
      zena(),
      EditorView.theme({
        '&': {
          height: '100%',
          display: 'flex',
          flexDirection: 'column',
          flex: '1 1 0%',
          minHeight: '0',
        },
        '.cm-scroller': {
          height: '100%',
          flex: '1 1 0%',
          minHeight: '0',
          overflow: 'auto',
        },
      }),
    ]);
  }
}

/** Type information for a source offset, as the language service reports it. */
export interface ZenaHoverInfo {
  /** Rendered declaration, e.g. `let greet: (name: String) => String`. */
  label: string;
  /** The type alone, shown when there is no label. */
  type: string;
  /** Doc comment attached to the declaration, if any. */
  doc: string;
}

/**
 * Answers "what is at this offset?" for `<cm-hover-zena>`.
 *
 * Structurally what `ZenaLanguageService.hover()` returns, but the editor
 * never talks to the compiler directly — in a browser it lives in a worker,
 * which is why this is async and injected.
 */
export type ZenaHoverProvider = (
  offset: number,
) => Promise<ZenaHoverInfo | null> | ZenaHoverInfo | null;

/**
 * `<cm-hover-zena>` custom element for CodeMirror.
 *
 * When placed inside `<cm-editor>`, it shows type signatures and doc comments
 * on hover. Inert until given a `hoverProvider`:
 *
 * ```js
 * editor.querySelector('cm-hover-zena').hoverProvider =
 *   (offset) => service.hover('main.zena', offset);
 * ```
 */
@customElement('cm-hover-zena')
export class CodeMirrorHoverZena extends CodeMirrorExtensionElement {
  #hoverProvider?: ZenaHoverProvider;

  set hoverProvider(provider: ZenaHoverProvider | undefined) {
    this.#hoverProvider = provider;
    this.updateHoverExtension();
  }

  get hoverProvider(): ZenaHoverProvider | undefined {
    return this.#hoverProvider;
  }

  updateHoverExtension() {
    const provider = this.#hoverProvider;
    if (!provider) return;

    const hoverExtension = hoverTooltip(async (view, pos) => {
      const line = view.state.doc.lineAt(pos);
      const lineText = line.text;
      const linePos = pos - line.from;
      if (
        linePos < 0 ||
        linePos >= lineText.length ||
        !/[a-zA-Z0-9_$#]/.test(lineText[linePos])
      ) {
        return null;
      }
      var start = linePos;
      while (start > 0 && /[a-zA-Z0-9_$#]/.test(lineText[start - 1])) {
        start--;
      }
      var end = linePos;
      while (end < lineText.length && /[a-zA-Z0-9_$#]/.test(lineText[end])) {
        end++;
      }
      const tokenFrom = line.from + start;
      const tokenTo = line.from + end;

      const hoverData = await provider(pos);
      if (!hoverData || (!hoverData.label && !hoverData.type)) {
        return null;
      }
      return {
        pos: tokenFrom,
        end: tokenTo,
        above: true,
        create() {
          const dom = document.createElement('div');
          dom.className = 'cm-zena-hover-tooltip';

          if (hoverData.doc) {
            const docEl = document.createElement('div');
            docEl.className = 'cm-zena-hover-doc';
            docEl.textContent = hoverData.doc;
            dom.appendChild(docEl);
          }

          const labelEl = document.createElement('div');
          labelEl.className = 'cm-zena-hover-label';
          labelEl.textContent = hoverData.label || hoverData.type;
          dom.appendChild(labelEl);

          return {dom};
        },
      };
    });

    this.setExtensions([hoverExtension]);
  }
}

declare global {
  interface HTMLElementTagNameMap {
    'cm-lang-zena': CodeMirrorLangZena;
    'cm-hover-zena': CodeMirrorHoverZena;
  }
}
