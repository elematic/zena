const out = document.querySelector('#log');

if (!WebAssembly.Component) {
  out.classList.add('error');
  out.textContent =
    'WebAssembly.Component is not available. In Firefox Nightly, enable ' +
    'javascript.options.wasm_components in about:config.';
  throw new Error('No component support');
}

const url = new URL('./hello-js.wasm', import.meta.url);
const res = await fetch(url);
if (!res.ok) {
  out.classList.add('error');
  out.textContent = `Failed to load ${url.pathname} (${res.status}).`;
  throw new Error(`HTTP ${res.status} for ${url.pathname}`);
}
const bytes = await res.arrayBuffer();
const component = new WebAssembly.Component(bytes);
const instance = new WebAssembly.ComponentInstance(component, {
  log(msg) {
    out.append(msg, '\n');
  },
});
instance.exports.run();
