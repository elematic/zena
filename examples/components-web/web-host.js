// Minimal JS host shim for the demos targeting plain Firefox Nightly
// (`hello-dom` and `dom-app`).
//
// Plain Firefox Nightly supports the initial Component Model JS-API: calling
// native DOM methods (`createElement`, `getElementById`, `setAttribute`,
// `removeAttribute`, `append`, `remove`, `classList.add`) works directly with
// no JS wrappers.
//
// Two features from the full web preview build are not yet in plain Nightly:
//   1. Automatic `globalThis` binding (`{ builtins: ['js/global'] }`), so we
//      pass the native DOM constructors, `getDocument`, and `log` explicitly.
//   2. WIT `get()`/`set()` property accessors, so the few DOM properties that
//      have no method equivalent are aliased as methods on their prototypes
//      below (`getBody`, `setTitle`, `getClassList`, `setTextContent`,
//      `getChildElementCount`, `getFirstElementChild`).
//
// The other demos (`hello-dom-native`, `hello-dom-zero-js`, `zero-js`,
// `templates`) target the full web preview build and need none of this file.

export const Document = globalThis.Document;
export const DomTokenList = globalThis.DOMTokenList;
export const Element = globalThis.Element;
export const HtmlElement = globalThis.HTMLElement;

export const getDocument = () => document;
export const log = (msg) => console.log(msg);

const getDescriptor = (ctor, name) => {
  let proto = ctor.prototype;
  while (proto) {
    const desc = Object.getOwnPropertyDescriptor(proto, name);
    if (desc) {
      return desc;
    }
    proto = Object.getPrototypeOf(proto);
  }
  return undefined;
};

Document.prototype.getBody = getDescriptor(Document, 'body').get;
Document.prototype.setTitle = getDescriptor(Document, 'title').set;
Element.prototype.getClassList = getDescriptor(Element, 'classList').get;
Element.prototype.setTextContent = getDescriptor(
  globalThis.Node,
  'textContent',
).set;
Element.prototype.getChildElementCount = getDescriptor(
  Element,
  'childElementCount',
).get;
Element.prototype.getFirstElementChild = getDescriptor(
  Element,
  'firstElementChild',
).get;
