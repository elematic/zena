import * as webHost from '../web-host.js';

const errorBox = document.querySelector('#error');

const showError = (msg) => {
  errorBox.hidden = false;
  errorBox.textContent = msg;
};

if (!WebAssembly.Component) {
  showError(
    'No native component support. In Firefox Nightly, enable ' +
      'javascript.options.wasm_components in about:config.',
  );
  throw new Error('No component support');
}

const url = new URL('./dom-app.wasm', import.meta.url);
const res = await fetch(url);
if (!res.ok) {
  showError(
    `Failed to load ${url.pathname} (${res.status}). Build dom-app.wasm first (see README.md).`,
  );
  throw new Error(`HTTP ${res.status} for ${url.pathname}`);
}
const bytes = await res.arrayBuffer();
const component = new WebAssembly.Component(bytes);
const instance = new WebAssembly.ComponentInstance(component, {...webHost});

const {mount, increment, decrement, addItem, clearItems} = instance.exports;

mount();

document.querySelector('#inc').addEventListener('click', () => increment());
document.querySelector('#dec').addEventListener('click', () => decrement());
document.querySelector('#clear').addEventListener('click', () => clearItems());

const form = document.querySelector('#add-form');
const input = document.querySelector('#item-input');
form.addEventListener('submit', (e) => {
  e.preventDefault();
  const label = input.value.trim();
  if (label.length > 0) {
    addItem(label);
    input.value = '';
    input.focus();
  }
});
