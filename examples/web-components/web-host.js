// Minimal host bindings for Firefox Nightly's current Component Model prototype
// (mirrors component-demos/host/web-host.js for flat world-level imports while
// instance types 0x42 and get/set accessors are still landing).

export const Document = globalThis.Document;
export const DomTokenList = globalThis.DOMTokenList;
export const Element = globalThis.Element;
export const HtmlElement = globalThis.HTMLElement;
export const Window = globalThis.Window;

export const getWindow = () => globalThis;
export const log = (msg) => console.log(msg);

const getPropertyDescriptor = (ctor, name) => {
  let proto = ctor.prototype;
  while (proto) {
    const descriptor = Object.getOwnPropertyDescriptor(proto, name);
    if (descriptor) {
      return descriptor;
    }
    proto = Object.getPrototypeOf(proto);
  }
  return undefined;
};

Window.prototype.getDocument = () => window.document;

const body = getPropertyDescriptor(Document, 'body');
Document.prototype.getBody = body.get;

const title = getPropertyDescriptor(Document, 'title');
Document.prototype.getTitle = title.get;
Document.prototype.setTitle = title.set;

const classList = getPropertyDescriptor(Element, 'classList');
Element.prototype.getClassList = classList.get;

const id = getPropertyDescriptor(Element, 'id');
Element.prototype.getId = id.get;
Element.prototype.setId = id.set;

const className = getPropertyDescriptor(Element, 'className');
Element.prototype.getClassName = className.get;
Element.prototype.setClassName = className.set;

const textContent = getPropertyDescriptor(globalThis.Node, 'textContent');
Element.prototype.getTextContent = textContent.get;
Element.prototype.setTextContent = textContent.set;

const childElementCount = getPropertyDescriptor(Element, 'childElementCount');
Element.prototype.getChildElementCount = childElementCount.get;

const firstElementChild = getPropertyDescriptor(Element, 'firstElementChild');
Element.prototype.getFirstElementChild = firstElementChild.get;
