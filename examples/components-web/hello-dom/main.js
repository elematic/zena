import * as webHost from '../web-host.js';

const status = document.querySelector('#status');

if (!WebAssembly.Component) {
  status.classList.add('error');
  status.textContent =
    'No native component support. In Firefox Nightly, enable ' +
    'javascript.options.wasm_components in about:config.';
  throw new Error('No component support');
}

const url = new URL('./hello-dom.wasm', import.meta.url);
const res = await fetch(url);
if (!res.ok) {
  status.classList.add('error');
  status.textContent = `Failed to load ${url.pathname} (${res.status}). Build hello-dom.wasm first (see README.md).`;
  throw new Error(`HTTP ${res.status} for ${url.pathname}`);
}
const bytes = await res.arrayBuffer();
const component = new WebAssembly.Component(bytes);
const instance = new WebAssembly.ComponentInstance(component, {...webHost});

instance.exports.run();
status.textContent =
  'Component ran! Check the heading appended to document.body and the browser console.';
