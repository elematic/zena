const status = document.querySelector('#status');

const showError = (msg) => {
  status.hidden = false;
  status.classList.add('error');
  status.textContent = msg;
};

if (!WebAssembly.Component) {
  showError(
    'WebAssembly.Component is not available. In Firefox Nightly, enable ' +
      'javascript.options.wasm_components in about:config.',
  );
  throw new Error('No component support');
}

const url = new URL('./hello-dom-native.wasm', import.meta.url);
const res = await fetch(url);
if (!res.ok) {
  showError(`Failed to load ${url.pathname} (${res.status}).`);
  throw new Error(`HTTP ${res.status} for ${url.pathname}`);
}
const bytes = await res.arrayBuffer();
const component = new WebAssembly.Component(bytes, {
  builtins: ['js/global'],
});
const instance = new WebAssembly.ComponentInstance(component);
instance.exports.run();
