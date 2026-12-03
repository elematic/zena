## playground

### Fixed

- Cleanly stop running virtual HTTP servers, reset `<zena-preview>` state, and switch `<zena-output>` tabs when toggling between `server`, `preview`, `zenafx`, and console-only modes dynamically.
- Emit `Cross-Origin-Embedder-Policy: credentialless` and `Cross-Origin-Resource-Policy: cross-origin` on preview Service Worker responses (`zena-sw-v4`) so preview iframes load cleanly under cross-origin-isolated (`COEP: credentialless`) host pages.
